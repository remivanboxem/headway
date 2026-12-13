//! Runs the game's simulation side inside a real Bevy `App`, with no window
//! and no graphics card, the same way the game does each frame.

use std::time::Duration as StdDuration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use headway_app::SimulationPlugin;
use headway_app::clock::SimClock;
use headway_app::game::{DaySettings, Game};

/// An app where every `update()` is exactly a tenth of a real second, like
/// a frame of a game running at 10 frames per second. (Bevy caps a single
/// frame at a quarter of a second, so longer steps would be cut short.)
fn headless_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .add_plugins(SimulationPlugin)
        .insert_resource(TimeUpdateStrategy::ManualDuration(
            StdDuration::from_millis(100),
        ));
    // The first update only starts the clock.
    app.update();
    app
}

fn sim_seconds(app: &App) -> u32 {
    app.world().resource::<Game>().sim.now().secs()
}

#[test]
fn each_real_second_runs_speed_simulated_seconds() {
    let mut app = headless_app();
    app.world_mut().resource_mut::<SimClock>().speed = 60;

    // 100 frames of 0.1 s is 10 real seconds, so 10 simulated minutes.
    let before = sim_seconds(&app);
    for _ in 0..100 {
        app.update();
    }
    let advanced = sim_seconds(&app) - before;
    assert!((590..=600).contains(&advanced), "advanced {advanced} s");
}

#[test]
fn pausing_freezes_the_day() {
    let mut app = headless_app();
    app.world_mut().resource_mut::<SimClock>().paused = true;
    let before = sim_seconds(&app);
    for _ in 0..5 {
        app.update();
    }
    assert_eq!(sim_seconds(&app), before);
}

#[test]
fn a_whole_day_plays_out_and_stops() {
    let mut app = headless_app();
    app.world_mut().resource_mut::<SimClock>().speed = 1200;
    // 2 simulated minutes per frame; a day fits in well under 1000 frames.
    for _ in 0..1000 {
        app.update();
    }
    let game = app.world().resource::<Game>();
    assert!(game.is_over());
    assert!(!game.sim.is_gridlocked());
}

#[test]
fn starting_a_new_day_replaces_the_old_one() {
    let mut app = headless_app();
    for _ in 0..5 {
        app.update();
    }
    let settings = DaySettings {
        seed: 99,
        margin_percent: 0,
        incident_percent: 0.0,
    };
    *app.world_mut().resource_mut::<Game>() = Game::new(settings);

    let game = app.world().resource::<Game>();
    assert_eq!(game.settings, settings);
    assert!(
        game.sim.events().is_empty(),
        "the new day has not started yet"
    );
}
