//! The panels around the map, drawn with egui.
//!
//! - Top: the clock, pause and speed, and the day's settings.
//! - Right: how the day is going, and recent trouble.
//! - Bottom: the time-distance graph for one line.
//!
//! egui is an "immediate mode" UI: `draw_panels` builds the whole interface
//! from scratch every frame, reading straight from the game state. There is
//! no widget tree to keep in sync.

use bevy::camera::visibility::RenderLayers;
use bevy::camera::{CameraOutputMode, ClearColorConfig};
use bevy::prelude::*;
use bevy::render::render_resource::BlendState;
use bevy::window::PrimaryWindow;
use bevy_egui::egui::{self, Align2, Color32, FontId, Pos2, Rect, Stroke, Ui, UiBuilder};
use bevy_egui::{EguiContexts, EguiGlobalSettings, EguiPrimaryContextPass, PrimaryEguiContext};
use headway_sim::prelude::*;
use headway_sim::report::PUNCTUAL_SECS;
// Bevy's prelude also has a `Time` and an `Event`. Naming ours explicitly
// wins over both glob imports.
use headway_sim::sim::Event;
use headway_sim::time::Time;

use crate::clock::{SPEEDS, SimClock};
use crate::game::{DaySettings, Game};
use crate::graph::{GraphAxis, GraphPoint, Path, actual_paths, conflict_marks, planned_paths};
use crate::map::MapViewport;
use crate::map_layout::Punctuality;

/// How much of the day the graph shows: an hour behind and half an hour ahead.
const GRAPH_PAST_MINS: u32 = 60;
const GRAPH_FUTURE_MINS: u32 = 30;

pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<UiState>()
            .add_systems(Startup, setup_egui_camera)
            .add_systems(EguiPrimaryContextPass, draw_panels);
    }
}

/// Choices in the UI that are not part of the game itself.
#[derive(Resource)]
pub struct UiState {
    /// Settings for the next day, edited before pressing "New day".
    pub next_day: DaySettings,
    /// Which line the graph shows.
    pub graph_line: LineId,
}

impl Default for UiState {
    fn default() -> UiState {
        UiState {
            next_day: DaySettings::default(),
            graph_line: LineId(0),
        }
    }
}

/// egui gets its own camera, drawn on top of the map camera, so the map
/// camera can be shrunk to the space between the panels.
fn setup_egui_camera(mut commands: Commands, mut egui_settings: ResMut<EguiGlobalSettings>) {
    egui_settings.auto_create_primary_context = false;
    commands.spawn((
        PrimaryEguiContext,
        Camera2d,
        RenderLayers::none(),
        Camera {
            order: 1,
            output_mode: CameraOutputMode::Write {
                blend_state: Some(BlendState::ALPHA_BLENDING),
                clear_color: ClearColorConfig::None,
            },
            clear_color: ClearColorConfig::Custom(Color::NONE),
            ..default()
        },
    ));
}

fn draw_panels(
    mut contexts: EguiContexts,
    mut game: ResMut<Game>,
    mut clock: ResMut<SimClock>,
    mut ui_state: ResMut<UiState>,
    mut map_viewport: ResMut<MapViewport>,
    window: Single<&Window, With<PrimaryWindow>>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    let mut root = Ui::new(
        ctx.clone(),
        "root".into(),
        UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );

    let top = egui::Panel::top("top_bar")
        .show(&mut root, |ui| {
            top_bar(ui, &mut game, &mut clock, &mut ui_state)
        })
        .response
        .rect
        .height();
    let right = egui::Panel::right("day_panel")
        .default_size(300.0)
        .resizable(true)
        .show(&mut root, |ui| day_panel(ui, &game))
        .response
        .rect
        .width();
    let bottom = egui::Panel::bottom("graph_panel")
        .default_size(300.0)
        .resizable(true)
        .show(&mut root, |ui| graph_panel(ui, &game, &mut ui_state))
        .response
        .rect
        .height();

    // Tell the map camera which part of the window is left for it.
    let scale = window.scale_factor();
    let position = UVec2::new(0, (top * scale) as u32);
    let used = UVec2::new((right * scale) as u32, ((top + bottom) * scale) as u32);
    let full = UVec2::new(window.physical_width(), window.physical_height());
    *map_viewport = MapViewport {
        position,
        size: full.saturating_sub(used),
        scale_factor: scale,
    };
    Ok(())
}

fn top_bar(ui: &mut Ui, game: &mut Game, clock: &mut SimClock, ui_state: &mut UiState) {
    ui.horizontal(|ui| {
        ui.heading("Headway");
        ui.separator();
        ui.label(
            egui::RichText::new(game.sim.now().to_string())
                .monospace()
                .size(20.0),
        );

        let label = if clock.paused { "Play" } else { "Pause" };
        if ui.button(label).clicked() {
            clock.paused = !clock.paused;
        }
        for (speed, name) in SPEEDS {
            ui.selectable_value(&mut clock.speed, speed, name);
        }
        if game.is_over() {
            ui.label(egui::RichText::new("Day over").strong());
        }

        ui.separator();
        let next = &mut ui_state.next_day;
        ui.label("Seed");
        ui.add(egui::DragValue::new(&mut next.seed));
        ui.label("Margin");
        ui.add(egui::Slider::new(&mut next.margin_percent, 0..=30).suffix("%"));
        ui.label("Incidents");
        ui.add(egui::Slider::new(&mut next.incident_percent, 0.0..=20.0).suffix("%"));
        if ui.button("New day").clicked() {
            *game = Game::new(*next);
        }
    });
}

fn day_panel(ui: &mut Ui, game: &Game) {
    let sim = &game.sim;
    let report = DayReport::from_simulation(sim);
    let arrived = report.completed();

    ui.heading("Today");
    egui::Grid::new("today").num_columns(2).show(ui, |ui| {
        ui.label("Runs completed");
        ui.label(format!("{arrived} of {}", report.runs.len()));
        ui.end_row();
        ui.label("Punctual (< 3 min)");
        let percent = if arrived == 0 {
            100.0
        } else {
            100.0 * report.punctual() as f64 / arrived as f64
        };
        ui.label(format!("{percent:.1}%"));
        ui.end_row();
        ui.label("Lateness at destinations");
        ui.label(format!("{:.0} min", report.total_late_minutes()));
        ui.end_row();
        ui.label("Incidents so far");
        ui.label(report.impacts.len().to_string());
        ui.end_row();
        ui.label("Timetable conflicts");
        ui.label(game.conflicts.len().to_string());
        ui.end_row();
    });
    if sim.is_gridlocked() {
        ui.colored_label(
            Color32::RED,
            "Gridlock: trains are stuck waiting for each other.",
        );
    }

    ui.separator();
    ui.heading("Recent trouble");
    egui::ScrollArea::vertical().show(ui, |ui| {
        let mut any = false;
        for line in sim
            .events()
            .iter()
            .rev()
            .filter_map(|e| trouble_line(sim, e))
            .take(40)
        {
            ui.label(line);
            any = true;
        }
        if !any {
            ui.label("All quiet.");
        }
    });
}

/// One line of text for events worth showing the player, or `None`.
fn trouble_line(sim: &Simulation, event: &Event) -> Option<String> {
    let net = sim.network();
    let run = &sim.timetable().run(event.run).name;
    let text = match &event.kind {
        EventKind::Incident { incident, station } => {
            let i = sim.incident(*incident);
            format!(
                "{run} {} at {}, +{}",
                i.kind,
                net.station(*station).name,
                i.extra
            )
        }
        EventKind::Held { reason, by_run, .. } => {
            let by = &sim.timetable().run(*by_run).name;
            match reason {
                HoldReason::SectionBusy { .. } => {
                    format!("{run} waiting for {by} to clear the track")
                }
                HoldReason::NoPlatform { station } => {
                    format!(
                        "{run} waiting for a platform at {}",
                        net.station(*station).name
                    )
                }
            }
        }
        EventKind::Arrived {
            station, late_secs, ..
        } if *late_secs >= PUNCTUAL_SECS
            && sim.timetable().run(event.run).last().station == *station =>
        {
            format!(
                "{run} reached {} {}",
                net.station(*station).name,
                format_lateness(*late_secs)
            )
        }
        EventKind::Gridlock { .. } => "Gridlock".to_string(),
        _ => return None,
    };
    Some(format!("{}  {text}", event.time))
}

fn graph_panel(ui: &mut Ui, game: &Game, ui_state: &mut UiState) {
    let sim = &game.sim;
    let net = sim.network();
    ui.horizontal(|ui| {
        ui.strong("Time-distance graph");
        for (id, line) in net.lines() {
            ui.selectable_value(&mut ui_state.graph_line, id, &line.name);
        }
        ui.label("grey = timetable, colour = actual, red cross = conflict");
    });

    let (response, painter) = ui.allocate_painter(ui.available_size(), egui::Sense::hover());
    let area = response.rect;
    painter.rect_filled(area, 4.0, Color32::from_rgb(250, 249, 246));

    let axis = GraphAxis::new(net, ui_state.graph_line);
    let now = sim.now();
    let from = now.saturating_sub(Duration::mins(GRAPH_PAST_MINS));
    let to = now + Duration::mins(GRAPH_FUTURE_MINS);
    let view = GraphView {
        area: area.shrink2(egui::vec2(40.0, 24.0)),
        from,
        to,
    };

    // Station columns and names.
    for &(station, distance) in axis.stations() {
        let x = view.x(distance);
        painter.vline(
            x,
            view.area.y_range(),
            Stroke::new(1.0, Color32::from_gray(210)),
        );
        painter.text(
            Pos2::new(x, area.top() + 4.0),
            Align2::CENTER_TOP,
            &net.station(station).code,
            FontId::proportional(12.0),
            Color32::from_gray(60),
        );
    }

    // Time grid every 10 minutes.
    let first_line = from.secs().div_ceil(600) * 600;
    for secs in (first_line..=to.secs()).step_by(600) {
        let time = Time::from_secs(secs);
        let y = view.y(time);
        painter.hline(
            view.area.x_range(),
            y,
            Stroke::new(0.5, Color32::from_gray(225)),
        );
        painter.text(
            Pos2::new(area.left() + 4.0, y),
            Align2::LEFT_CENTER,
            time.to_string(),
            FontId::monospace(10.0),
            Color32::from_gray(120),
        );
    }

    let planned = Stroke::new(1.5, Color32::from_gray(185));
    for (_, path) in planned_paths(sim.timetable(), &axis) {
        draw_path(&painter, &view, &path, planned);
    }
    for (run, path) in actual_paths(sim, &axis) {
        let late = current_lateness(sim, run);
        draw_path(
            &painter,
            &view,
            &path,
            Stroke::new(2.0, lateness_color(late)),
        );
    }
    for mark in conflict_marks(&game.conflicts, net, &axis) {
        if view.contains(mark.time) {
            let p = view.point(mark);
            let s = 5.0;
            let red = Stroke::new(2.0, Color32::RED);
            painter.line_segment([p + egui::vec2(-s, -s), p + egui::vec2(s, s)], red);
            painter.line_segment([p + egui::vec2(-s, s), p + egui::vec2(s, -s)], red);
        }
    }

    // The present moment.
    let y = view.y(now);
    painter.hline(
        view.area.x_range(),
        y,
        Stroke::new(1.0, Color32::from_rgb(40, 90, 200)),
    );
}

/// Maps graph coordinates (time, distance) to screen positions.
struct GraphView {
    area: Rect,
    from: Time,
    to: Time,
}

impl GraphView {
    fn x(&self, distance: f32) -> f32 {
        self.area.left() + distance * self.area.width()
    }

    fn y(&self, time: Time) -> f32 {
        let span =
            time.seconds_after(self.from) as f32 / self.to.seconds_after(self.from).max(1) as f32;
        self.area.top() + span * self.area.height()
    }

    fn point(&self, p: GraphPoint) -> Pos2 {
        Pos2::new(self.x(p.distance), self.y(p.time))
    }

    fn contains(&self, time: Time) -> bool {
        self.from <= time && time <= self.to
    }
}

fn draw_path(painter: &egui::Painter, view: &GraphView, path: &Path, stroke: Stroke) {
    for piece in path {
        // Skip pieces entirely outside the window.
        let (start, end) = (piece[0].time, piece[piece.len() - 1].time);
        if end < view.from || start > view.to {
            continue;
        }
        let points = piece.iter().map(|&p| view.point(p)).collect();
        painter.with_clip_rect(view.area).line(points, stroke);
    }
}

/// How late a run is now, or finished, for colouring its line.
fn current_lateness(sim: &Simulation, run: RunId) -> i64 {
    sim.events()
        .iter()
        .rev()
        .find_map(|e| match e.kind {
            EventKind::Departed { late_secs, .. } | EventKind::Arrived { late_secs, .. }
                if e.run == run =>
            {
                Some(late_secs)
            }
            _ => None,
        })
        .unwrap_or(0)
}

fn lateness_color(late_secs: i64) -> Color32 {
    match Punctuality::from_lateness(late_secs) {
        Punctuality::OnTime => Color32::from_rgb(33, 140, 84),
        Punctuality::Slightly => Color32::from_rgb(230, 153, 25),
        Punctuality::Late => Color32::from_rgb(204, 51, 51),
    }
}
