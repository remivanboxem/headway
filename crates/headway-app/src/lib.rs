//! # headway-app
//!
//! The game window. Bevy draws the map; egui draws the panels and the
//! time-distance graph. All the railway logic lives in `headway-sim`; this
//! crate only shows it and passes the player's choices back.
//!
//! The app is split into three plugins so that tests can run the parts that
//! need no window or graphics card:
//!
//! - [`SimulationPlugin`]: owns the day and advances it each frame.
//! - [`map::MapPlugin`]: the Bevy map.
//! - [`ui::UiPlugin`]: the egui panels.
//!
//! The modules [`clock`], [`graph`] and [`map_layout`] hold the maths behind
//! the screen, written as plain functions so they are easy to test.

pub mod clock;
pub mod game;
pub mod graph;
pub mod map;
pub mod map_layout;
pub mod ui;

use bevy::prelude::*;

use crate::clock::SimClock;
use crate::game::Game;

/// Owns the day and moves it forward. Needs no window, so it runs in tests.
pub struct SimulationPlugin;

impl Plugin for SimulationPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Game>()
            .init_resource::<SimClock>()
            .add_systems(Update, advance_simulation);
    }
}

/// Runs as many simulation steps as the real time since the last frame
/// calls for at the current speed.
fn advance_simulation(time: Res<Time>, mut clock: ResMut<SimClock>, mut game: ResMut<Game>) {
    let steps = clock.steps_for(time.delta_secs());
    game.advance(steps);
}

/// Everything the game window needs, on top of Bevy's `DefaultPlugins`.
pub struct HeadwayPlugins;

impl Plugin for HeadwayPlugins {
    fn build(&self, app: &mut App) {
        app.add_plugins(bevy_egui::EguiPlugin::default())
            .add_plugins((SimulationPlugin, map::MapPlugin, ui::UiPlugin));
    }
}
