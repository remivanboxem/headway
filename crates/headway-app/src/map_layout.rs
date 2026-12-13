//! Where things go on the map, without any drawing.
//!
//! The network is laid out in kilometres. The map turns that into Bevy
//! world units, centred on the network, and decides where each train dot
//! sits and what colour it gets.

use bevy::math::Vec2;
use headway_sim::prelude::*;

/// World units per kilometre.
pub const UNITS_PER_KM: f32 = 40.0;

/// Spacing between trains standing at the same station, in world units.
pub const PLATFORM_SPACING: f32 = 14.0;

/// How punctual a train is, for colouring it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Punctuality {
    /// Less than a minute late.
    OnTime,
    /// One to three minutes late.
    Slightly,
    /// Three minutes or more.
    Late,
}

impl Punctuality {
    pub fn from_lateness(late_secs: i64) -> Punctuality {
        match late_secs {
            s if s < 60 => Punctuality::OnTime,
            s if s < 180 => Punctuality::Slightly,
            _ => Punctuality::Late,
        }
    }
}

/// Maps kilometres to world units, with the network centred on the origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapFrame {
    center: Point,
    /// Width and height of the network, in world units.
    pub size: Vec2,
}

impl MapFrame {
    pub fn fit(network: &Network) -> MapFrame {
        let points: Vec<Point> = network.stations().map(|(_, s)| s.position).collect();
        let min_x = points.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
        let max_x = points.iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max);
        let min_y = points.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
        let max_y = points.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max);
        MapFrame {
            center: Point::new((min_x + max_x) / 2.0, (min_y + max_y) / 2.0),
            size: Vec2::new(max_x - min_x, max_y - min_y) * UNITS_PER_KM,
        }
    }

    pub fn to_world(&self, p: Point) -> Vec2 {
        Vec2::new(p.x - self.center.x, p.y - self.center.y) * UNITS_PER_KM
    }

    /// The camera zoom (world units per screen pixel) that fits the whole
    /// network in a viewport of `viewport` pixels, with `margin` pixels spare
    /// on every side.
    pub fn zoom_to_fit(&self, viewport: Vec2, margin: f32) -> f32 {
        let room = (viewport - Vec2::splat(2.0 * margin)).max(Vec2::splat(1.0));
        (self.size.x / room.x).max(self.size.y / room.y).max(0.01)
    }
}

/// Where a train dot goes. Trains standing at the same station are
/// stacked using `slot` (0 for the first, 1 for the second...).
pub fn train_position(
    network: &Network,
    frame: &MapFrame,
    location: Location,
    slot: usize,
) -> Option<Vec2> {
    match location {
        Location::Depot => None,
        Location::Station(s) => {
            let base = frame.to_world(network.station(s).position);
            Some(base + Vec2::new(0.0, -PLATFORM_SPACING * (slot as f32 + 1.0)))
        }
        Location::Section { from, to, progress } => {
            let a = network.station(from).position;
            let b = network.station(to).position;
            Some(frame.to_world(a.lerp(b, progress)))
        }
    }
}

/// Gives each train in `views` its slot at its station.
pub fn platform_slots(views: &[TrainView]) -> Vec<usize> {
    views
        .iter()
        .enumerate()
        .map(|(i, view)| match view.location {
            Location::Station(s) => views[..i]
                .iter()
                .filter(|other| other.location == Location::Station(s))
                .count(),
            _ => 0,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valley() -> scenario::Scenario {
        scenario::valley(5, &OperatingRules::default())
    }

    #[test]
    fn colours_follow_lateness() {
        assert_eq!(Punctuality::from_lateness(0), Punctuality::OnTime);
        assert_eq!(Punctuality::from_lateness(59), Punctuality::OnTime);
        assert_eq!(Punctuality::from_lateness(60), Punctuality::Slightly);
        assert_eq!(Punctuality::from_lateness(180), Punctuality::Late);
    }

    #[test]
    fn the_map_is_centred() {
        let s = valley();
        let frame = MapFrame::fit(&s.network);
        let world: Vec<Vec2> = s
            .network
            .stations()
            .map(|(_, st)| frame.to_world(st.position))
            .collect();
        let min = world.iter().fold(Vec2::INFINITY, |a, &b| a.min(b));
        let max = world.iter().fold(Vec2::NEG_INFINITY, |a, &b| a.max(b));
        assert!((min + max).length() < 0.001, "centre at the origin");
        assert_eq!(max - min, frame.size);
    }

    #[test]
    fn zoom_fits_the_wider_side() {
        let s = valley();
        let frame = MapFrame::fit(&s.network);
        let zoom = frame.zoom_to_fit(Vec2::new(1000.0, 1000.0), 0.0);
        assert!((frame.size.x / zoom - 1000.0).abs() < 0.01);
        assert!(frame.size.y / zoom <= 1000.0);
    }

    #[test]
    fn trains_between_stations_sit_on_the_track() {
        let s = valley();
        let frame = MapFrame::fit(&s.network);
        let (a, b) = (StationId(0), StationId(1));
        let halfway = Location::Section {
            from: a,
            to: b,
            progress: 0.5,
        };
        let pos = train_position(&s.network, &frame, halfway, 0).unwrap();
        let expected = (frame.to_world(s.network.station(a).position)
            + frame.to_world(s.network.station(b).position))
            / 2.0;
        assert!((pos - expected).length() < 0.001);
    }

    #[test]
    fn trains_at_the_same_station_get_different_slots() {
        let at = |s| TrainView {
            train: TrainId(0),
            run: RunId(0),
            location: Location::Station(StationId(s)),
            late_secs: 0,
        };
        assert_eq!(
            platform_slots(&[at(0), at(1), at(0), at(0)]),
            vec![0, 0, 1, 2]
        );
    }
}
