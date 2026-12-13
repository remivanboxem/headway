//! The geometry of the time-distance graph, without any drawing.
//!
//! Distance runs across (stations spaced by running time), time runs down.
//! Each run becomes a polyline of `GraphPoint`s. `ui.rs` turns these into
//! egui shapes; keeping the maths here means it can be unit tested.

use headway_sim::prelude::*;

/// A point on the graph: a moment, and how far along the line (0.0 to 1.0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GraphPoint {
    pub time: Time,
    pub distance: f32,
}

/// A run's path on the graph. A run that leaves the line (a branch train
/// past the junction) can have several separate pieces.
pub type Path = Vec<Vec<GraphPoint>>;

/// The distance axis: where each station of a line sits, from 0.0 to 1.0.
#[derive(Clone, Debug, PartialEq)]
pub struct GraphAxis {
    pub line: LineId,
    stations: Vec<(StationId, f32)>,
}

impl GraphAxis {
    pub fn new(network: &Network, line: LineId) -> GraphAxis {
        let offsets = network.line_offsets(line);
        let total = offsets.last().map_or(1, |(_, d)| d.as_secs().max(1)) as f32;
        let stations = offsets
            .into_iter()
            .map(|(station, d)| (station, d.as_secs() as f32 / total))
            .collect();
        GraphAxis { line, stations }
    }

    pub fn stations(&self) -> &[(StationId, f32)] {
        &self.stations
    }

    /// Where `station` sits on the axis, or `None` if it is not on this line.
    pub fn distance_of(&self, station: StationId) -> Option<f32> {
        self.stations
            .iter()
            .find(|(s, _)| *s == station)
            .map(|&(_, d)| d)
    }
}

/// Collects points into pieces, starting a new piece whenever the run
/// leaves the line.
#[derive(Default)]
struct PathBuilder {
    pieces: Path,
    current: Vec<GraphPoint>,
}

impl PathBuilder {
    fn push(&mut self, point: Option<GraphPoint>) {
        match point {
            Some(p) => self.current.push(p),
            None => self.break_piece(),
        }
    }

    fn break_piece(&mut self) {
        let piece = std::mem::take(&mut self.current);
        if piece.len() >= 2 {
            self.pieces.push(piece);
        }
    }

    fn finish(mut self) -> Path {
        self.break_piece();
        self.pieces
    }
}

/// Where every run is planned to be, as drawn from the timetable.
pub fn planned_paths(timetable: &Timetable, axis: &GraphAxis) -> Vec<(RunId, Path)> {
    timetable
        .runs()
        .filter_map(|(id, run)| {
            let mut path = PathBuilder::default();
            for stop in &run.stops {
                let distance = axis.distance_of(stop.station);
                path.push(distance.map(|distance| GraphPoint {
                    time: stop.arrive,
                    distance,
                }));
                if stop.depart != stop.arrive {
                    path.push(distance.map(|distance| GraphPoint {
                        time: stop.depart,
                        distance,
                    }));
                }
            }
            let path = path.finish();
            (!path.is_empty()).then_some((id, path))
        })
        .collect()
}

/// Where every run has actually been so far, from the event log, plus a
/// last point for where it is right now.
pub fn actual_paths(sim: &Simulation, axis: &GraphAxis) -> Vec<(RunId, Path)> {
    let mut builders: Vec<PathBuilder> = (0..sim.timetable().run_count())
        .map(|_| PathBuilder::default())
        .collect();

    for event in sim.events() {
        let station = match event.kind {
            EventKind::Departed { station, .. } | EventKind::Arrived { station, .. } => station,
            _ => continue,
        };
        let point = axis.distance_of(station).map(|distance| GraphPoint {
            time: event.time,
            distance,
        });
        builders[event.run.0].push(point);
    }

    // Extend each train's line to where it is now.
    for view in sim.positions() {
        let distance = match view.location {
            Location::Station(s) => axis.distance_of(s),
            Location::Section { from, to, progress } => {
                match (axis.distance_of(from), axis.distance_of(to)) {
                    (Some(a), Some(b)) => Some(a + (b - a) * progress),
                    _ => None,
                }
            }
            Location::Depot => None,
        };
        if let Some(distance) = distance {
            builders[view.run.0].push(Some(GraphPoint {
                time: sim.now(),
                distance,
            }));
        }
    }

    builders
        .into_iter()
        .enumerate()
        .map(|(i, b)| (RunId(i), b.finish()))
        .filter(|(_, path)| !path.is_empty())
        .collect()
}

/// Where to put a warning marker for each conflict that touches this line.
pub fn conflict_marks(
    conflicts: &[Conflict],
    network: &Network,
    axis: &GraphAxis,
) -> Vec<GraphPoint> {
    conflicts
        .iter()
        .filter_map(|conflict| match conflict {
            Conflict::Section { section, at, .. } => {
                let s = network.section(*section);
                let (a, b) = (axis.distance_of(s.a)?, axis.distance_of(s.b)?);
                Some(GraphPoint {
                    time: *at,
                    distance: (a + b) / 2.0,
                })
            }
            Conflict::Platforms { station, at, .. } => Some(GraphPoint {
                time: *at,
                distance: axis.distance_of(*station)?,
            }),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valley() -> scenario::Scenario {
        scenario::valley(5, &OperatingRules::default())
    }

    #[test]
    fn axis_runs_from_zero_to_one_in_line_order() {
        let s = valley();
        let coast = s.network.line_by_name("coast").unwrap();
        let axis = GraphAxis::new(&s.network, coast);
        let distances: Vec<f32> = axis.stations().iter().map(|&(_, d)| d).collect();
        assert_eq!(distances.first(), Some(&0.0));
        assert_eq!(distances.last(), Some(&1.0));
        assert!(distances.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn branch_trains_only_show_on_the_shared_part() {
        let s = valley();
        let coast = s.network.line_by_name("coast").unwrap();
        let axis = GraphAxis::new(&s.network, coast);
        let paths = planned_paths(&s.timetable, &axis);

        let b301 = s.timetable.run_by_name("B301").unwrap();
        let (_, path) = paths.iter().find(|(r, _)| *r == b301).unwrap();
        assert_eq!(path.len(), 1, "one piece, up to the junction");
        let furthest = path[0].iter().map(|p| p.distance).fold(0.0, f32::max);
        let junction = axis.distance_of(s.network.line(coast).stations[2]).unwrap();
        assert_eq!(furthest, junction);
    }

    #[test]
    fn planned_paths_go_down_the_page() {
        let s = valley();
        let coast = s.network.line_by_name("coast").unwrap();
        let axis = GraphAxis::new(&s.network, coast);
        for (_, path) in planned_paths(&s.timetable, &axis) {
            for piece in path {
                assert!(piece.windows(2).all(|w| w[0].time <= w[1].time));
            }
        }
    }

    #[test]
    fn actual_paths_follow_the_plan_on_a_quiet_day() {
        let s = valley();
        let coast = s.network.line_by_name("coast").unwrap();
        let axis = GraphAxis::new(&s.network, coast);
        let planned = planned_paths(&s.timetable, &axis);

        let mut sim = Simulation::new(
            s.network,
            s.timetable,
            OperatingRules::default(),
            Vec::new(),
        );
        sim.run_until(Time::hm(8, 0));
        let actual = actual_paths(&sim, &axis);

        let c101 = sim.timetable().run_by_name("C101").unwrap();
        let (_, done) = actual.iter().find(|(r, _)| *r == c101).unwrap();
        let (_, plan) = planned.iter().find(|(r, _)| *r == c101).unwrap();
        let end = |path: &Path| *path.last().unwrap().last().unwrap();
        assert_eq!(end(done), end(plan), "on time at the terminus");
    }

    #[test]
    fn conflicts_are_marked_on_the_graph() {
        let mut net = Network::new();
        let x = net.add_station("X", "X", 2);
        let y = net.add_station("Y", "Y", 2);
        let xy = net.add_section(x, y, Track::Single, Duration::mins(10));
        let line = net.add_line("XY", &[x, y]).unwrap();
        let axis = GraphAxis::new(&net, line);

        let conflict = Conflict::Section {
            section: xy,
            first: RunId(0),
            second: RunId(1),
            at: Time::hm(7, 5),
        };
        let marks = conflict_marks(&[conflict], &net, &axis);
        assert_eq!(
            marks,
            vec![GraphPoint {
                time: Time::hm(7, 5),
                distance: 0.5
            }]
        );
    }
}
