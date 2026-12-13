//! # headway-sim
//!
//! The simulation core of Headway, a game where you run a railway: plan the
//! network, write the timetable, and keep it running when things go wrong.
//!
//! This crate has no graphics and no game engine inside. It is plain Rust
//! data and logic, so it can be driven by a terminal program, by Bevy, by
//! tests, or compiled to WebAssembly, all without changes.
//!
//! ## A tour, in the order the data flows
//!
//! 1. [`network`]: stations, track sections and lines.
//! 2. [`timetable`]: runs, repeating patterns, and units turning around.
//! 3. [`conflicts`]: checks a timetable before it runs.
//! 4. [`incidents`]: rolls the day's small mishaps from a seed.
//! 5. [`sim`]: runs the day second by second and records events.
//! 6. [`report`]: punctuality and the delay replay, built from those events.
//!
//! [`scenario::valley`] builds a small sample network to try it all on.
//!
//! ```
//! use headway_sim::prelude::*;
//!
//! let rules = OperatingRules::default();
//! let scenario = scenario::valley(10, &rules);
//! assert!(find_conflicts(&scenario.network, &scenario.timetable, &rules).is_empty());
//!
//! let incidents = roll_incidents(&scenario.timetable, &IncidentSettings::default(), 42);
//! let mut sim = Simulation::new(scenario.network, scenario.timetable, rules, incidents);
//! sim.run_to_end(Time::hm(26, 0));
//!
//! let report = DayReport::from_simulation(&sim);
//! println!("{:.0}% punctual", report.punctuality_percent());
//! ```

pub mod conflicts;
pub mod incidents;
pub mod network;
pub mod report;
pub mod rng;
pub mod rules;
pub mod scenario;
pub mod sim;
pub mod time;
pub mod timetable;

/// The names most programs need, in one `use`.
pub mod prelude {
    pub use crate::conflicts::{Conflict, find_conflicts};
    pub use crate::incidents::{
        Incident, IncidentId, IncidentKind, IncidentSettings, roll_incidents,
    };
    pub use crate::network::{
        Line, LineId, Network, Point, Section, SectionId, Station, StationId, Track,
    };
    pub use crate::report::DayReport;
    pub use crate::rules::OperatingRules;
    pub use crate::scenario;
    pub use crate::sim::{
        Cause, Event, EventKind, HoldReason, Location, Simulation, TrainId, TrainView,
    };
    pub use crate::time::{Duration, Time, format_lateness};
    pub use crate::timetable::{Pattern, Run, RunId, Stop, Timetable};
}
