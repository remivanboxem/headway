//! The map, drawn by Bevy: stations, track, and a dot per train.
//!
//! The style follows the design doc: a clean schematic on soft colours.
//! Track is redrawn every frame with gizmos (cheap for a few lines). Stations
//! and trains are entities, so they can later be clicked or animated.

use std::collections::HashMap;

use bevy::camera::Viewport;
use bevy::prelude::*;
use headway_sim::prelude::*;

use crate::game::Game;
use crate::map_layout::{MapFrame, Punctuality, platform_slots, train_position};

pub struct MapPlugin;

impl Plugin for MapPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(colors::BACKGROUND))
            .init_resource::<MapViewport>()
            .add_systems(Startup, (setup_cameras, spawn_stations))
            .add_systems(Update, (draw_track, sync_trains, fit_camera));
    }
}

/// Colours of the map, in one place so they are easy to tune.
pub mod colors {
    use bevy::color::Color;

    pub const BACKGROUND: Color = Color::srgb(0.93, 0.92, 0.88);
    pub const TRACK: Color = Color::srgb(0.30, 0.32, 0.36);
    pub const STATION_FILL: Color = Color::srgb(1.0, 1.0, 1.0);
    pub const STATION_RING: Color = Color::srgb(0.15, 0.16, 0.18);
    pub const LABEL: Color = Color::srgb(0.15, 0.16, 0.18);
    pub const ON_TIME: Color = Color::srgb(0.13, 0.55, 0.33);
    pub const SLIGHTLY_LATE: Color = Color::srgb(0.90, 0.60, 0.10);
    pub const LATE: Color = Color::srgb(0.80, 0.20, 0.20);
}

/// The world camera that draws the map (the egui camera is separate).
#[derive(Component)]
pub struct MapCamera;

/// A train dot. Its label is a child entity.
#[derive(Component)]
pub struct TrainMarker(pub TrainId);

/// The label above a train dot, showing its current run.
#[derive(Component)]
pub struct TrainLabel;

/// The part of the window not covered by panels, in physical pixels.
/// The UI writes it; the map camera reads it.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq)]
pub struct MapViewport {
    pub position: UVec2,
    pub size: UVec2,
    pub scale_factor: f32,
}

/// Shared meshes and materials for train dots.
#[derive(Resource)]
struct TrainStyle {
    mesh: Handle<Mesh>,
    on_time: Handle<ColorMaterial>,
    slightly_late: Handle<ColorMaterial>,
    late: Handle<ColorMaterial>,
}

impl TrainStyle {
    fn material(&self, punctuality: Punctuality) -> Handle<ColorMaterial> {
        match punctuality {
            Punctuality::OnTime => self.on_time.clone(),
            Punctuality::Slightly => self.slightly_late.clone(),
            Punctuality::Late => self.late.clone(),
        }
    }
}

fn setup_cameras(mut commands: Commands) {
    commands.spawn((Camera2d, MapCamera));
}

fn spawn_stations(
    mut commands: Commands,
    game: Res<Game>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    let network = game.sim.network();
    let frame = MapFrame::fit(network);
    let ring = meshes.add(Circle::new(9.0));
    let fill = meshes.add(Circle::new(6.5));
    let ring_material = materials.add(colors::STATION_RING);
    let fill_material = materials.add(colors::STATION_FILL);

    for (_, station) in network.stations() {
        let at = frame.to_world(station.position);
        commands.spawn((
            Mesh2d(ring.clone()),
            MeshMaterial2d(ring_material.clone()),
            Transform::from_translation(at.extend(1.0)),
            children![
                (
                    Mesh2d(fill.clone()),
                    MeshMaterial2d(fill_material.clone()),
                    Transform::from_xyz(0.0, 0.0, 0.1),
                ),
                (
                    Text2d::new(station.name.clone()),
                    TextFont::from_font_size(14.0),
                    TextColor(colors::LABEL),
                    Transform::from_xyz(0.0, 24.0, 0.2),
                ),
            ],
        ));
    }

    commands.insert_resource(TrainStyle {
        mesh: meshes.add(Circle::new(7.5)),
        on_time: materials.add(colors::ON_TIME),
        slightly_late: materials.add(colors::SLIGHTLY_LATE),
        late: materials.add(colors::LATE),
    });
}

/// Single track is one line; double track is two side by side.
fn draw_track(game: Res<Game>, mut gizmos: Gizmos) {
    let network = game.sim.network();
    let frame = MapFrame::fit(network);
    for (_, section) in network.sections() {
        let a = frame.to_world(network.station(section.a).position);
        let b = frame.to_world(network.station(section.b).position);
        match section.track {
            Track::Single => gizmos.line_2d(a, b, colors::TRACK),
            Track::Double => {
                let side = (b - a).perp().normalize_or_zero() * 2.5;
                gizmos.line_2d(a + side, b + side, colors::TRACK);
                gizmos.line_2d(a - side, b - side, colors::TRACK);
            }
        }
    }
}

/// Makes the train entities match the simulation: spawn new ones, move and
/// recolour existing ones, remove trains that went to the depot.
fn sync_trains(
    mut commands: Commands,
    game: Res<Game>,
    style: Res<TrainStyle>,
    mut markers: Query<(
        Entity,
        &TrainMarker,
        &mut Transform,
        &mut MeshMaterial2d<ColorMaterial>,
        &Children,
    )>,
    mut labels: Query<&mut Text2d, With<TrainLabel>>,
) {
    let network = game.sim.network();
    let frame = MapFrame::fit(network);
    let views = game.sim.positions();
    let slots = platform_slots(&views);

    // Where each train should be, keyed by train.
    let mut wanted: HashMap<TrainId, (Vec2, Punctuality, String)> = HashMap::new();
    for (view, slot) in views.iter().zip(slots) {
        if let Some(position) = train_position(network, &frame, view.location, slot) {
            let name = game.sim.timetable().run(view.run).name.clone();
            wanted.insert(
                view.train,
                (position, Punctuality::from_lateness(view.late_secs), name),
            );
        }
    }

    for (entity, marker, mut transform, mut material, children) in &mut markers {
        match wanted.remove(&marker.0) {
            Some((position, punctuality, name)) => {
                transform.translation = position.extend(2.0);
                material.0 = style.material(punctuality);
                for child in children.iter() {
                    if let Ok(mut label) = labels.get_mut(child)
                        && label.0 != name
                    {
                        label.0 = name.clone();
                    }
                }
            }
            None => commands.entity(entity).despawn(),
        }
    }

    // Whatever is left in `wanted` has no entity yet.
    for (train, (position, punctuality, name)) in wanted {
        commands.spawn((
            TrainMarker(train),
            Mesh2d(style.mesh.clone()),
            MeshMaterial2d(style.material(punctuality)),
            Transform::from_translation(position.extend(2.0)),
            children![(
                TrainLabel,
                Text2d::new(name),
                TextFont::from_font_size(13.0),
                TextColor(colors::LABEL),
                Transform::from_xyz(26.0, 0.0, 0.1),
            )],
        ));
    }
}

/// Points the map camera at the free part of the window and zooms so the
/// whole network fits.
fn fit_camera(
    game: Res<Game>,
    viewport: Res<MapViewport>,
    mut camera: Single<(&mut Camera, &mut Projection), With<MapCamera>>,
) {
    if viewport.size.x == 0 || viewport.size.y == 0 {
        return;
    }
    let (camera, projection) = &mut *camera;
    camera.viewport = Some(Viewport {
        physical_position: viewport.position,
        physical_size: viewport.size,
        ..default()
    });

    let logical = viewport.size.as_vec2() / viewport.scale_factor.max(0.1);
    let zoom = MapFrame::fit(game.sim.network()).zoom_to_fit(logical, 70.0);
    if let Projection::Orthographic(ortho) = &mut **projection {
        ortho.scale = zoom;
    }
}
