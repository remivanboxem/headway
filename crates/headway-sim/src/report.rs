//! The end-of-day report and the delay replay.
//!
//! Everything here is worked out from the simulation's event log, so the
//! report can never disagree with what actually happened.

use std::collections::BTreeMap;

use crate::incidents::IncidentId;
use crate::network::StationId;
use crate::sim::{Cause, EventKind, Simulation, TrainId};
use crate::time::Time;
use crate::timetable::RunId;

/// A run counts as punctual if it reaches its destination less than this
/// many seconds late.
pub const PUNCTUAL_SECS: i64 = 3 * 60;

#[derive(Clone, Debug, PartialEq)]
pub struct RunResult {
    pub run: RunId,
    /// Lateness at the final destination, or `None` if it never got there.
    pub final_late_secs: Option<i64>,
    /// The worst lateness at any stop along the way.
    pub worst_late_secs: i64,
}

/// How one incident spread through the network.
#[derive(Clone, Debug, PartialEq)]
pub struct IncidentImpact {
    pub incident: IncidentId,
    /// When and where it happened, if the train got that far.
    pub happened: Option<(Time, StationId)>,
    /// Every run that arrived somewhere late because of it, with its worst
    /// lateness, in the order they were hit. The incident's own run is first.
    pub affected: Vec<(RunId, i64)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DayReport {
    pub runs: Vec<RunResult>,
    pub impacts: Vec<IncidentImpact>,
    /// Runs made late by a train that had no incident of its own, which
    /// points at a timetable conflict.
    pub congestion: Vec<(RunId, i64)>,
    pub gridlock: Option<Vec<TrainId>>,
}

impl DayReport {
    pub fn from_simulation(sim: &Simulation) -> DayReport {
        let mut final_late: BTreeMap<RunId, i64> = BTreeMap::new();
        let mut worst_late: BTreeMap<RunId, i64> = BTreeMap::new();
        let mut by_cause: BTreeMap<IncidentId, Vec<(RunId, i64)>> = BTreeMap::new();
        let mut happened: BTreeMap<IncidentId, (Time, StationId)> = BTreeMap::new();
        let mut congestion: Vec<(RunId, i64)> = Vec::new();
        let mut gridlock = None;

        for event in sim.events() {
            match &event.kind {
                EventKind::Arrived {
                    station,
                    late_secs,
                    cause,
                } => {
                    let worst = worst_late.entry(event.run).or_insert(0);
                    *worst = (*worst).max(*late_secs);
                    let run = sim.timetable().run(event.run);
                    if run.last().station == *station {
                        final_late.insert(event.run, *late_secs);
                    }
                    match cause {
                        Some(Cause::Incident(id)) => {
                            add_worst(by_cause.entry(*id).or_default(), event.run, *late_secs)
                        }
                        Some(Cause::Congestion) => {
                            add_worst(&mut congestion, event.run, *late_secs)
                        }
                        None => {}
                    }
                }
                EventKind::Incident { incident, station } => {
                    happened.insert(*incident, (event.time, *station));
                }
                EventKind::Gridlock { trains } => gridlock = Some(trains.clone()),
                _ => {}
            }
        }

        let runs = sim
            .timetable()
            .runs()
            .map(|(run, _)| RunResult {
                run,
                final_late_secs: final_late.get(&run).copied(),
                worst_late_secs: worst_late.get(&run).copied().unwrap_or(0),
            })
            .collect();

        let mut impacts: Vec<IncidentImpact> = (0..sim.incidents().len())
            .map(IncidentId)
            .filter(|id| happened.contains_key(id))
            .map(|id| {
                let mut affected = by_cause.remove(&id).unwrap_or_default();
                // Put the incident's own run first.
                let own = sim.incident(id).run;
                affected.sort_by_key(|&(run, _)| run != own);
                IncidentImpact {
                    incident: id,
                    happened: happened.get(&id).copied(),
                    affected,
                }
            })
            .collect();
        impacts.sort_by_key(|i| i.happened.map(|(t, _)| t));

        DayReport {
            runs,
            impacts,
            congestion,
            gridlock,
        }
    }

    /// Runs that reached their destination.
    pub fn completed(&self) -> usize {
        self.runs
            .iter()
            .filter(|r| r.final_late_secs.is_some())
            .count()
    }

    /// Runs that reached their destination less than 3 minutes late.
    pub fn punctual(&self) -> usize {
        self.runs
            .iter()
            .filter(|r| matches!(r.final_late_secs, Some(late) if late < PUNCTUAL_SECS))
            .count()
    }

    /// Share of all planned runs that were punctual, from 0 to 100.
    pub fn punctuality_percent(&self) -> f64 {
        if self.runs.is_empty() {
            return 100.0;
        }
        100.0 * self.punctual() as f64 / self.runs.len() as f64
    }

    /// Sum of lateness at destinations, in minutes. Early arrivals count as zero.
    pub fn total_late_minutes(&self) -> f64 {
        let secs: i64 = self
            .runs
            .iter()
            .filter_map(|r| r.final_late_secs)
            .map(|s| s.max(0))
            .sum();
        secs as f64 / 60.0
    }

    /// Late runs, worst first.
    pub fn worst_runs(&self, how_many: usize) -> Vec<&RunResult> {
        let mut late: Vec<&RunResult> = self
            .runs
            .iter()
            .filter(|r| r.worst_late_secs >= 60)
            .collect();
        late.sort_by_key(|r| std::cmp::Reverse(r.worst_late_secs));
        late.truncate(how_many);
        late
    }
}

/// Records `late` for `run`, keeping the worst value if the run is already there.
fn add_worst(list: &mut Vec<(RunId, i64)>, run: RunId, late: i64) {
    match list.iter_mut().find(|(r, _)| *r == run) {
        Some((_, worst)) => *worst = (*worst).max(late),
        None => list.push((run, late)),
    }
}
