//! Operating rules shared by the conflict checker and the simulation.
//!
//! Keeping them in one place means the checker and the simulation always
//! agree on what a valid timetable is.

use crate::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OperatingRules {
    /// The shortest possible stop at a station, even when running late.
    pub min_dwell: Duration,
    /// How long before its first departure a unit comes out of the depot
    /// and takes a platform.
    pub origin_prep: Duration,
    /// The shortest time between arriving at a terminus and leaving again.
    pub min_turnaround: Duration,
}

impl Default for OperatingRules {
    fn default() -> OperatingRules {
        OperatingRules {
            min_dwell: Duration::secs(30),
            origin_prep: Duration::mins(3),
            min_turnaround: Duration::mins(5),
        }
    }
}
