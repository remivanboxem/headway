//! `headway-game`: open the game window.
//!
//! Optional: `--screenshot <file.png>` runs a couple of simulated hours,
//! saves a picture of the window and quits. Handy for checking the look
//! without sitting through it.

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use headway_app::HeadwayPlugins;
use headway_app::clock::SimClock;
use headway_app::game::Game;
use headway_sim::time::Time;

fn main() {
    let screenshot = screenshot_path();

    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "Headway".into(),
            resolution: (1400, 900).into(),
            ..default()
        }),
        ..default()
    }))
    .add_plugins(HeadwayPlugins);

    if let Some(path) = screenshot {
        app.insert_resource(ScreenshotRequest {
            path,
            frames: 0,
            taken: false,
        })
        .add_systems(Update, take_screenshot_and_quit);
    }
    app.run();
}

fn screenshot_path() -> Option<String> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--screenshot" {
            return args.next();
        }
    }
    None
}

#[derive(Resource)]
struct ScreenshotRequest {
    path: String,
    frames: u32,
    taken: bool,
}

/// Jumps to 09:30, waits for a few frames to render, saves the window to
/// `path` and exits shortly after.
fn take_screenshot_and_quit(
    mut commands: Commands,
    mut request: ResMut<ScreenshotRequest>,
    mut game: ResMut<Game>,
    mut clock: ResMut<SimClock>,
    mut exit: MessageWriter<AppExit>,
) {
    request.frames += 1;
    if request.frames == 1 {
        clock.paused = true;
        let target = Time::hm(9, 30);
        let steps = target.seconds_after(game.sim.now()).max(0) as u32;
        game.advance(steps);
    }
    if request.frames == 30 && !request.taken {
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(request.path.clone()));
        request.taken = true;
    }
    if request.frames == 60 {
        exit.write(AppExit::Success);
    }
}
