//! Checks a timetable for conflicts before anything runs.
//!
//! This is the logic behind the conflict markers on the time-distance graph.
//! A conflict-free timetable runs perfectly on a day with no incidents; the
//! tests in `tests/` check exactly that.
//!
//! Each run occupies resources for a stretch of time:
//!
//! - a **section** from departure at one end to arrival at the other;
//! - a **platform** from arrival to departure at each stop, from coming out
//!   of the depot until its first departure, and through each turnaround.
//!
//! Intervals are half-open, `[start, end)`: a train leaving at 07:10 and
//! another arriving at 07:10 do not clash.

use crate::network::{Direction, Network, SectionId, StationId, Track};
use crate::rules::OperatingRules;
use crate::time::Time;
use crate::timetable::{RunId, Timetable};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Conflict {
    /// Two runs are planned inside the same section at once, in opposite
    /// directions on single track or in the same direction on any track.
    Section {
        section: SectionId,
        first: RunId,
        second: RunId,
        at: Time,
    },
    /// More runs are planned at a station than it has platforms.
    Platforms {
        station: StationId,
        at: Time,
        runs: Vec<RunId>,
    },
}

impl Conflict {
    /// A one-line explanation for players.
    pub fn describe(&self, network: &Network, timetable: &Timetable) -> String {
        match self {
            Conflict::Section {
                section,
                first,
                second,
                at,
            } => {
                let s = network.section(*section);
                format!(
                    "{at} {} and {} are both planned on the {} track between {} and {}",
                    timetable.run(*first).name,
                    timetable.run(*second).name,
                    match s.track {
                        Track::Single => "single",
                        Track::Double => "double",
                    },
                    network.station(s.a).name,
                    network.station(s.b).name,
                )
            }
            Conflict::Platforms { station, at, runs } => {
                let names: Vec<&str> = runs
                    .iter()
                    .map(|r| timetable.run(*r).name.as_str())
                    .collect();
                let st = network.station(*station);
                format!(
                    "{at} {} needs {} platforms but has {} ({})",
                    st.name,
                    runs.len(),
                    st.platforms,
                    names.join(", ")
                )
            }
        }
    }
}

/// A run holding a resource from `start` (inclusive) to `end` (exclusive).
#[derive(Clone, Copy, Debug)]
struct Occupation {
    run: RunId,
    start: Time,
    end: Time,
}

impl Occupation {
    fn overlaps(&self, other: &Occupation) -> bool {
        self.start < other.end && other.start < self.end
    }
}

/// Returns every conflict in the timetable, sorted by time.
pub fn find_conflicts(
    network: &Network,
    timetable: &Timetable,
    rules: &OperatingRules,
) -> Vec<Conflict> {
    let mut conflicts = section_conflicts(network, timetable);
    conflicts.extend(platform_conflicts(network, timetable, rules));
    conflicts.sort_by_key(|c| match c {
        Conflict::Section { at, .. } | Conflict::Platforms { at, .. } => *at,
    });
    conflicts
}

fn section_conflicts(network: &Network, timetable: &Timetable) -> Vec<Conflict> {
    // For every section, the runs that use it, with their direction.
    let mut uses: Vec<Vec<(Occupation, Direction)>> = vec![Vec::new(); network.section_count()];
    for (run_id, run) in timetable.runs() {
        for pair in run.stops.windows(2) {
            let section = network
                .section_between(pair[0].station, pair[1].station)
                .expect("runs only use existing track");
            let direction = network.section(section).direction_from(pair[0].station);
            let occupation = Occupation {
                run: run_id,
                start: pair[0].depart,
                end: pair[1].arrive,
            };
            uses[section.0].push((occupation, direction));
        }
    }

    let mut conflicts = Vec::new();
    for (index, list) in uses.iter().enumerate() {
        let section = SectionId(index);
        let single = network.section(section).track == Track::Single;
        for (i, (a, dir_a)) in list.iter().enumerate() {
            for (b, dir_b) in &list[i + 1..] {
                let clash = a.overlaps(b) && (single || dir_a == dir_b);
                if clash {
                    conflicts.push(Conflict::Section {
                        section,
                        first: a.run,
                        second: b.run,
                        at: a.start.max(b.start),
                    });
                }
            }
        }
    }
    conflicts
}

fn platform_conflicts(
    network: &Network,
    timetable: &Timetable,
    rules: &OperatingRules,
) -> Vec<Conflict> {
    let mut uses: Vec<Vec<Occupation>> = vec![Vec::new(); network.station_count()];
    let mut add = |station: StationId, run: RunId, start: Time, end: Time| {
        if start < end {
            uses[station.0].push(Occupation { run, start, end });
        }
    };

    for unit in timetable.units() {
        // Coming out of the depot before the first departure.
        let first = timetable.run(unit[0]).first();
        add(
            first.station,
            unit[0],
            first.depart.saturating_sub(rules.origin_prep),
            first.depart,
        );

        for &run_id in &unit {
            let run = timetable.run(run_id);
            // Intermediate stops.
            for stop in &run.stops[1..run.stops.len() - 1] {
                add(stop.station, run_id, stop.arrive, stop.depart);
            }
            // Waiting at the terminus for the next run. A unit with no next
            // run goes straight to the depot and frees the platform.
            if let Some(next) = run.next {
                add(
                    run.last().station,
                    run_id,
                    run.last().arrive,
                    timetable.run(next).first().depart,
                );
            }
        }
    }

    let mut conflicts = Vec::new();
    for (index, list) in uses.iter().enumerate() {
        let station = StationId(index);
        let platforms = usize::from(network.station(station).platforms);

        // Sweep through time. At equal times, process departures first so a
        // platform freed at 07:10 can be reused at 07:10.
        let mut changes: Vec<(Time, bool, RunId)> = Vec::new();
        for o in list {
            changes.push((o.start, true, o.run));
            changes.push((o.end, false, o.run));
        }
        changes.sort_by_key(|&(time, is_start, run)| (time, is_start, run));

        let mut present: Vec<RunId> = Vec::new();
        for (time, is_start, run) in changes {
            if is_start {
                present.push(run);
                if present.len() > platforms {
                    conflicts.push(Conflict::Platforms {
                        station,
                        at: time,
                        runs: present.clone(),
                    });
                }
            } else {
                present.retain(|&r| r != run);
            }
        }
    }
    conflicts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::Duration;
    use crate::timetable::Stop;

    fn stop(station: StationId, arrive: Time, depart: Time) -> Stop {
        Stop {
            station,
            arrive,
            depart,
        }
    }

    #[test]
    fn flags_head_on_trains_on_single_track() {
        let mut net = Network::new();
        let x = net.add_station("X", "X", 2);
        let y = net.add_station("Y", "Y", 2);
        net.add_section(x, y, Track::Single, Duration::mins(10));
        let line = net.add_line("XY", &[x, y]).unwrap();

        let mut tt = Timetable::new();
        let t = Time::hm;
        tt.add_run(
            "D1",
            line,
            vec![stop(x, t(7, 0), t(7, 0)), stop(y, t(7, 10), t(7, 10))],
        );
        tt.add_run(
            "U1",
            line,
            vec![stop(y, t(7, 5), t(7, 5)), stop(x, t(7, 15), t(7, 15))],
        );

        let conflicts = find_conflicts(&net, &tt, &OperatingRules::default());
        assert!(matches!(conflicts.as_slice(), [Conflict::Section { at, .. }] if *at == t(7, 5)));
    }

    #[test]
    fn allows_trains_that_just_clear_each_other() {
        let mut net = Network::new();
        let x = net.add_station("X", "X", 2);
        let y = net.add_station("Y", "Y", 2);
        net.add_section(x, y, Track::Single, Duration::mins(10));
        let line = net.add_line("XY", &[x, y]).unwrap();

        let mut tt = Timetable::new();
        let t = Time::hm;
        tt.add_run(
            "D1",
            line,
            vec![stop(x, t(7, 0), t(7, 0)), stop(y, t(7, 10), t(7, 10))],
        );
        tt.add_run(
            "U1",
            line,
            vec![stop(y, t(7, 10), t(7, 10)), stop(x, t(7, 20), t(7, 20))],
        );

        assert!(find_conflicts(&net, &tt, &OperatingRules::default()).is_empty());
    }

    #[test]
    fn flags_too_few_platforms() {
        let mut net = Network::new();
        let x = net.add_station("X", "X", 2);
        let m = net.add_station("M", "M", 1);
        let y = net.add_station("Y", "Y", 2);
        net.add_section(x, m, Track::Double, Duration::mins(5));
        net.add_section(m, y, Track::Double, Duration::mins(5));
        let line = net.add_line("XMY", &[x, m, y]).unwrap();

        let mut tt = Timetable::new();
        let t = Time::hm;
        // Two trains in opposite directions both stand at M from 07:05 to 07:07.
        tt.add_run(
            "D1",
            line,
            vec![
                stop(x, t(7, 0), t(7, 0)),
                stop(m, t(7, 5), t(7, 7)),
                stop(y, t(7, 12), t(7, 12)),
            ],
        );
        tt.add_run(
            "U1",
            line,
            vec![
                stop(y, t(7, 0), t(7, 0)),
                stop(m, t(7, 5), t(7, 7)),
                stop(x, t(7, 12), t(7, 12)),
            ],
        );

        let conflicts = find_conflicts(&net, &tt, &OperatingRules::default());
        assert!(
            matches!(conflicts.as_slice(), [Conflict::Platforms { station, .. }] if *station == m)
        );
    }
}
