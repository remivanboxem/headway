//! Turning real time into simulation steps.
//!
//! The simulation moves in whole one-second steps. The screen runs at
//! whatever frame rate it gets. `SimClock` sits in between: it turns
//! "0.016 real seconds passed at 60x speed" into "run 1 step, carry 0.96
//! of a step to the next frame".

use bevy::prelude::Resource;

/// The speeds offered in the top bar, in simulated seconds per real second.
pub const SPEEDS: [(u32, &str); 5] = [
    (1, "1x"),
    (10, "10x"),
    (60, "1 min/s"),
    (300, "5 min/s"),
    (1200, "20 min/s"),
];

/// The most steps run in one frame, so a slow frame cannot freeze the game.
pub const MAX_STEPS_PER_FRAME: u32 = 1200;

#[derive(Resource, Clone, Debug, PartialEq)]
pub struct SimClock {
    /// Simulated seconds per real second.
    pub speed: u32,
    pub paused: bool,
    /// Part of a step left over from earlier frames.
    carry: f32,
}

impl Default for SimClock {
    fn default() -> SimClock {
        SimClock {
            speed: 60,
            paused: false,
            carry: 0.0,
        }
    }
}

impl SimClock {
    /// How many one-second steps to run for a frame that took `real_secs`.
    pub fn steps_for(&mut self, real_secs: f32) -> u32 {
        if self.paused {
            return 0;
        }
        let wanted = self.carry + real_secs * self.speed as f32;
        let steps = wanted.floor();
        self.carry = wanted - steps;
        let steps = steps as u32;
        if steps > MAX_STEPS_PER_FRAME {
            // Running behind: drop the backlog instead of trying to catch up.
            self.carry = 0.0;
            MAX_STEPS_PER_FRAME
        } else {
            steps
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carries_fractions_of_a_step_between_frames() {
        let mut clock = SimClock {
            speed: 1,
            ..SimClock::default()
        };
        // Ten frames of a tenth of a second add up to one step.
        let total: u32 = (0..10).map(|_| clock.steps_for(0.1)).sum();
        assert!((0..=1).contains(&total));
        let total: u32 = total + (0..10).map(|_| clock.steps_for(0.1)).sum::<u32>();
        assert!((1..=2).contains(&total));
    }

    #[test]
    fn runs_speed_steps_per_second() {
        let mut clock = SimClock {
            speed: 60,
            ..SimClock::default()
        };
        let total: u32 = (0..60).map(|_| clock.steps_for(1.0 / 60.0)).sum();
        assert!((59..=60).contains(&total), "got {total}");
    }

    #[test]
    fn pausing_stops_time() {
        let mut clock = SimClock {
            paused: true,
            ..SimClock::default()
        };
        assert_eq!(clock.steps_for(1.0), 0);
    }

    #[test]
    fn a_very_slow_frame_is_capped() {
        let mut clock = SimClock {
            speed: 1200,
            ..SimClock::default()
        };
        assert_eq!(clock.steps_for(10.0), MAX_STEPS_PER_FRAME);
    }
}
