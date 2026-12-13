//! Small things that go wrong: the "primary" delays.
//!
//! Incidents are rolled for the whole day before the simulation starts. The
//! simulation then only applies them. That split keeps the simulation itself
//! fully deterministic, and lets tests hand it an exact list of incidents.

use std::fmt;

use crate::rng::Rng;
use crate::time::Duration;
use crate::timetable::{RunId, Timetable};

/// Index of an incident in the list given to the simulation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IncidentId(pub usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IncidentKind {
    /// The crew is late; the train cannot leave its first station on time.
    LateCrew,
    /// A door will not close; the train stands longer at a station.
    DoorFault,
    /// Lots of passengers, or one with a lot of luggage; a longer stop.
    BusyPlatform,
    /// A signal problem; the train runs slowly through the next section.
    SignalFault,
}

impl IncidentKind {
    /// Whether the incident lengthens the next journey rather than the stop.
    pub fn slows_running(self) -> bool {
        self == IncidentKind::SignalFault
    }
}

impl fmt::Display for IncidentKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            IncidentKind::LateCrew => "late crew",
            IncidentKind::DoorFault => "door fault",
            IncidentKind::BusyPlatform => "busy platform",
            IncidentKind::SignalFault => "signal fault",
        };
        f.write_str(text)
    }
}

/// One incident: at stop number `stop` of `run`, something costs `extra` time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Incident {
    pub run: RunId,
    /// Index into the run's stops. The incident happens when the train
    /// tries to leave that stop.
    pub stop: usize,
    pub kind: IncidentKind,
    pub extra: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IncidentSettings {
    /// Probability that any given departure has an incident.
    pub chance_per_departure: f64,
    pub shortest: Duration,
    pub longest: Duration,
}

impl Default for IncidentSettings {
    fn default() -> IncidentSettings {
        IncidentSettings {
            chance_per_departure: 0.03,
            shortest: Duration::mins(1),
            longest: Duration::mins(6),
        }
    }
}

/// Rolls the day's incidents from a seed.
pub fn roll_incidents(
    timetable: &Timetable,
    settings: &IncidentSettings,
    seed: u64,
) -> Vec<Incident> {
    let mut rng = Rng::new(seed);
    let mut incidents = Vec::new();

    for (run_id, run) in timetable.runs() {
        // Every stop except the last is a departure.
        for stop in 0..run.stops.len() - 1 {
            if !rng.chance(settings.chance_per_departure) {
                continue;
            }
            let kind = if stop == 0 {
                *rng.pick(&[IncidentKind::LateCrew, IncidentKind::SignalFault])
            } else {
                *rng.pick(&[
                    IncidentKind::DoorFault,
                    IncidentKind::BusyPlatform,
                    IncidentKind::SignalFault,
                ])
            };
            // Pick a length in whole half-minutes.
            let halves = rng.between(
                settings.shortest.as_secs() / 30,
                settings.longest.as_secs() / 30,
            );
            incidents.push(Incident {
                run: run_id,
                stop,
                kind,
                extra: Duration::secs(halves * 30),
            });
        }
    }
    // Number incidents in the order they are due to happen.
    incidents.sort_by_key(|i| (timetable.run(i.run).stops[i.stop].depart, i.run));
    incidents
}
