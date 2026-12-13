//! The running day, wrapped up as a Bevy resource.

use bevy::prelude::Resource;
use headway_sim::prelude::*;

/// When to stop simulating even if trains are still out.
pub const END_OF_DAY: Time = Time::hm(26, 0);

/// What the player can change before starting a day.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DaySettings {
    pub seed: u64,
    /// Recovery margin added to running times, in percent.
    pub margin_percent: u32,
    /// Chance that a departure has an incident, in percent.
    pub incident_percent: f64,
}

impl Default for DaySettings {
    fn default() -> DaySettings {
        DaySettings {
            seed: 1,
            margin_percent: 5,
            incident_percent: 5.0,
        }
    }
}

/// Everything about the day being played.
#[derive(Resource)]
pub struct Game {
    pub settings: DaySettings,
    pub sim: Simulation,
    /// Timetable conflicts found before the day started.
    pub conflicts: Vec<Conflict>,
}

impl Game {
    /// Builds the Valley scenario and rolls the day's incidents.
    pub fn new(settings: DaySettings) -> Game {
        let rules = OperatingRules::default();
        let scenario = scenario::valley(settings.margin_percent, &rules);
        let conflicts = find_conflicts(&scenario.network, &scenario.timetable, &rules);
        let incident_settings = IncidentSettings {
            chance_per_departure: settings.incident_percent / 100.0,
            ..IncidentSettings::default()
        };
        let incidents = roll_incidents(&scenario.timetable, &incident_settings, settings.seed);
        let sim = Simulation::new(scenario.network, scenario.timetable, rules, incidents);
        Game {
            settings,
            sim,
            conflicts,
        }
    }

    /// Runs `steps` seconds of simulation, stopping early at the end of the day.
    pub fn advance(&mut self, steps: u32) {
        for _ in 0..steps {
            if self.is_over() {
                break;
            }
            self.sim.step();
        }
    }

    pub fn is_over(&self) -> bool {
        self.sim.is_finished() || self.sim.now() >= END_OF_DAY
    }
}

impl Default for Game {
    fn default() -> Game {
        Game::new(DaySettings::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advancing_moves_the_clock() {
        let mut game = Game::default();
        let start = game.sim.now();
        game.advance(600);
        assert_eq!(game.sim.now().seconds_after(start), 600);
    }

    #[test]
    fn a_day_ends() {
        let mut game = Game::default();
        game.advance(30 * 3600);
        assert!(game.is_over());
        let before = game.sim.now();
        game.advance(100);
        assert_eq!(game.sim.now(), before, "nothing happens after the end");
    }
}
