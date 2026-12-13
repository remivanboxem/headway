//! The plan: which trains run, when, and which physical train works them.
//!
//! Vocabulary used here (and by real railways):
//!
//! - A **run** is one journey from one end of a line to the other, such as
//!   "C105, 07:00 Port Ellis to Kestrel Bay". It is a list of [`Stop`]s.
//! - A **pattern** is the player's shorthand for many runs: "every 30 minutes
//!   from 06:00 to 21:30". [`Timetable::add_pattern`] expands it into runs.
//! - A **unit** is a physical train. When a run ends, the unit usually waits
//!   at the terminus and then works another run back. Those links are set by
//!   [`Timetable::link_turnarounds`]. A late arrival therefore makes the next
//!   run late too, which is one of the main ways delays spread.

use crate::network::{LineId, Network, StationId};
use crate::rules::OperatingRules;
use crate::time::{Duration, Time};

/// Index of a run in [`Timetable::runs`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RunId(pub usize);

/// A timetabled call at a station.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stop {
    pub station: StationId,
    /// Equal to `depart` at the first stop of a run.
    pub arrive: Time,
    /// Equal to `arrive` at the last stop of a run.
    pub depart: Time,
}

#[derive(Clone, Debug)]
pub struct Run {
    /// The public train number, such as "C105".
    pub name: String,
    pub line: LineId,
    pub stops: Vec<Stop>,
    /// The run the same unit works after this one, if any.
    pub next: Option<RunId>,
}

impl Run {
    pub fn first(&self) -> &Stop {
        &self.stops[0]
    }

    pub fn last(&self) -> &Stop {
        self.stops.last().expect("a run has at least two stops")
    }
}

/// A repeating service, the way a player would describe it.
#[derive(Clone, Debug)]
pub struct Pattern {
    pub line: LineId,
    /// `false` runs the line in its listed order, `true` runs it backwards.
    pub reverse: bool,
    /// Departure time of the first run from its first station.
    pub first: Time,
    /// No run departs after this time.
    pub last: Time,
    /// Time between two runs, the "headway".
    pub every: Duration,
    /// Planned stop length at intermediate stations.
    pub dwell: Duration,
    /// Extra running time on top of the fastest possible, in percent.
    /// More margin absorbs delays but makes journeys slower.
    pub margin_percent: u32,
    /// Train numbers start here and count up, e.g. prefix "C" and 101 give C101, C102...
    pub prefix: String,
    pub first_number: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Timetable {
    runs: Vec<Run>,
}

impl Timetable {
    pub fn new() -> Timetable {
        Timetable::default()
    }

    pub fn run(&self, id: RunId) -> &Run {
        &self.runs[id.0]
    }

    pub fn runs(&self) -> impl Iterator<Item = (RunId, &Run)> {
        self.runs.iter().enumerate().map(|(i, r)| (RunId(i), r))
    }

    pub fn run_count(&self) -> usize {
        self.runs.len()
    }

    pub fn run_by_name(&self, name: &str) -> Option<RunId> {
        self.runs().find(|(_, r)| r.name == name).map(|(id, _)| id)
    }

    /// Adds a single run as given. Useful for tests and hand-made timetables.
    pub fn add_run(&mut self, name: &str, line: LineId, stops: Vec<Stop>) -> RunId {
        assert!(stops.len() >= 2, "a run needs at least two stops");
        self.runs.push(Run {
            name: name.to_string(),
            line,
            stops,
            next: None,
        });
        RunId(self.runs.len() - 1)
    }

    /// Expands a pattern into runs and returns their ids.
    pub fn add_pattern(&mut self, network: &Network, pattern: &Pattern) -> Vec<RunId> {
        let mut stations = network.line(pattern.line).stations.clone();
        if pattern.reverse {
            stations.reverse();
        }

        let mut ids = Vec::new();
        let mut departure = pattern.first;
        let mut number = pattern.first_number;
        while departure <= pattern.last {
            let stops = plan_stops(network, &stations, departure, pattern);
            let name = format!("{}{}", pattern.prefix, number);
            ids.push(self.add_run(&name, pattern.line, stops));
            departure += pattern.every;
            number += 1;
        }
        ids
    }

    /// Chains runs into units: each arriving unit takes the earliest run that
    /// leaves the same station at least `rules.min_turnaround` later.
    ///
    /// This is a simple greedy rule, good enough for the prototype. A real
    /// planner (or the player) could choose the links by hand.
    pub fn link_turnarounds(&mut self, rules: &OperatingRules) {
        let mut by_arrival: Vec<RunId> = self.runs().map(|(id, _)| id).collect();
        by_arrival.sort_by_key(|&id| self.run(id).last().arrive);

        let mut has_predecessor = vec![false; self.runs.len()];
        for run in &self.runs {
            if let Some(next) = run.next {
                has_predecessor[next.0] = true;
            }
        }

        for id in by_arrival {
            if self.run(id).next.is_some() {
                continue;
            }
            let end = *self.run(id).last();
            let ready = end.arrive + rules.min_turnaround;
            let follow_on = self
                .runs()
                .filter(|(other, r)| {
                    !has_predecessor[other.0]
                        && r.first().station == end.station
                        && r.first().depart >= ready
                })
                .min_by_key(|(_, r)| r.first().depart)
                .map(|(other, _)| other);

            if let Some(next) = follow_on {
                self.runs[id.0].next = Some(next);
                has_predecessor[next.0] = true;
            }
        }
    }

    /// Groups runs into units: each inner list is the runs one physical train
    /// works during the day, in order.
    pub fn units(&self) -> Vec<Vec<RunId>> {
        let mut has_predecessor = vec![false; self.runs.len()];
        for run in &self.runs {
            if let Some(next) = run.next {
                has_predecessor[next.0] = true;
            }
        }

        let mut units: Vec<Vec<RunId>> = self
            .runs()
            .filter(|(id, _)| !has_predecessor[id.0])
            .map(|(id, _)| {
                let mut chain = vec![id];
                while let Some(next) = self.run(*chain.last().unwrap()).next {
                    chain.push(next);
                }
                chain
            })
            .collect();
        units.sort_by_key(|chain| self.run(chain[0]).first().depart);
        units
    }
}

/// Works out arrival and departure times along a list of stations.
fn plan_stops(network: &Network, stations: &[StationId], start: Time, p: &Pattern) -> Vec<Stop> {
    let mut stops = vec![Stop {
        station: stations[0],
        arrive: start,
        depart: start,
    }];
    for (i, pair) in stations.windows(2).enumerate() {
        let section = network
            .section_between(pair[0], pair[1])
            .expect("lines are checked for track when they are added");
        let running = network
            .section(section)
            .run_time
            .padded_to_minute(p.margin_percent);
        let arrive = stops[i].depart + running;
        let is_last = i + 2 == stations.len();
        let depart = if is_last { arrive } else { arrive + p.dwell };
        stops.push(Stop {
            station: pair[1],
            arrive,
            depart,
        });
    }
    stops
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::Track;

    fn two_station_line() -> (Network, LineId) {
        let mut net = Network::new();
        let x = net.add_station("X", "X", 2);
        let y = net.add_station("Y", "Y", 2);
        net.add_section(x, y, Track::Double, Duration::min_sec(9, 10));
        let line = net.add_line("XY", &[x, y]).unwrap();
        (net, line)
    }

    fn pattern(line: LineId, reverse: bool, first: Time) -> Pattern {
        Pattern {
            line,
            reverse,
            first,
            last: Time::hm(9, 0),
            every: Duration::mins(30),
            dwell: Duration::mins(1),
            margin_percent: 0,
            prefix: if reverse { "U".into() } else { "D".into() },
            first_number: 1,
        }
    }

    #[test]
    fn expands_a_pattern_into_runs() {
        let (net, line) = two_station_line();
        let mut tt = Timetable::new();
        let ids = tt.add_pattern(&net, &pattern(line, false, Time::hm(7, 0)));
        // 07:00, 07:30, 08:00, 08:30, 09:00
        assert_eq!(ids.len(), 5);
        let first = tt.run(ids[0]);
        assert_eq!(first.name, "D1");
        // 9 min 10 s rounds up to a 10 minute timetabled run.
        assert_eq!(first.last().arrive, Time::hm(7, 10));
    }

    #[test]
    fn links_turnarounds_into_units() {
        let (net, line) = two_station_line();
        let mut tt = Timetable::new();
        tt.add_pattern(&net, &pattern(line, false, Time::hm(7, 0)));
        tt.add_pattern(&net, &pattern(line, true, Time::hm(7, 15)));
        tt.link_turnarounds(&OperatingRules::default());

        // D1 arrives at Y 07:10, and the first run back after 5 minutes of
        // turnaround is U1 at 07:15.
        let d1 = tt.run_by_name("D1").unwrap();
        assert_eq!(tt.run(d1).next, tt.run_by_name("U1"));

        // Every run belongs to exactly one unit.
        let units = tt.units();
        let total: usize = units.iter().map(Vec::len).sum();
        assert_eq!(total, tt.run_count());
    }
}
