//! The physical railway: stations, the track between them, and lines.
//!
//! A [`Network`] is a graph. Stations are the nodes and [`Section`]s of track
//! are the edges. A [`Line`] is a named route through that graph that trains
//! follow, for example "Coast line: Port Ellis to Kestrel Bay".
//!
//! Everything is referred to by small id types (`StationId`, `SectionId`,
//! `LineId`) instead of references. That keeps the borrow checker happy and
//! makes the data easy to save, send over a network, or hand to Bevy later.

use crate::time::Duration;

/// Index of a station in [`Network::stations`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StationId(pub usize);

/// Index of a section in [`Network::sections`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SectionId(pub usize);

/// Index of a line in [`Network::lines`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LineId(pub usize);

/// A place on the map, in kilometres. `x` grows east, `y` grows north.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Point {
        Point { x, y }
    }

    /// The point a fraction `t` of the way from `self` to `other`.
    pub fn lerp(self, other: Point, t: f32) -> Point {
        Point {
            x: self.x + (other.x - self.x) * t,
            y: self.y + (other.y - self.y) * t,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Station {
    pub name: String,
    /// A short code for tight displays, such as the terminal time-distance graph.
    pub code: String,
    /// How many trains can stand here at once.
    pub platforms: u8,
    /// Where the station is on the map.
    pub position: Point,
}

/// How many tracks a section has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Track {
    /// One track shared by both directions. Only one train at a time.
    Single,
    /// One track per direction. One train per direction at a time.
    Double,
}

/// Which way a train travels along a section, relative to how it was built.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Direction {
    /// From `Section::a` to `Section::b`.
    AtoB,
    /// From `Section::b` to `Section::a`.
    BtoA,
}

/// A stretch of track between two neighbouring stations.
///
/// The prototype uses simple "fixed block" signalling: the whole section is
/// one block, so a train may only enter when no other train could collide
/// with it inside.
#[derive(Clone, Debug)]
pub struct Section {
    pub a: StationId,
    pub b: StationId,
    pub track: Track,
    /// The fastest a train can get from one end to the other.
    pub run_time: Duration,
}

impl Section {
    /// The direction of travel for a train that starts at `from`.
    pub fn direction_from(&self, from: StationId) -> Direction {
        if from == self.a {
            Direction::AtoB
        } else {
            Direction::BtoA
        }
    }

    /// The station at the other end from `from`.
    pub fn other_end(&self, from: StationId) -> StationId {
        if from == self.a { self.b } else { self.a }
    }
}

/// A named route through the network.
#[derive(Clone, Debug)]
pub struct Line {
    pub name: String,
    /// The stations in order. Each neighbouring pair is joined by a section.
    pub stations: Vec<StationId>,
}

/// Things that can go wrong while building a network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetworkError {
    /// A line tried to go between two stations with no track between them.
    NoSection { from: String, to: String },
    /// A line needs at least two stations.
    LineTooShort(String),
}

impl std::fmt::Display for NetworkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NetworkError::NoSection { from, to } => {
                write!(f, "there is no track between {from} and {to}")
            }
            NetworkError::LineTooShort(name) => write!(f, "line {name} needs at least 2 stations"),
        }
    }
}

impl std::error::Error for NetworkError {}

#[derive(Clone, Debug, Default)]
pub struct Network {
    stations: Vec<Station>,
    sections: Vec<Section>,
    lines: Vec<Line>,
}

impl Network {
    pub fn new() -> Network {
        Network::default()
    }

    /// Adds a station at the map origin. Handy for tests where the map
    /// does not matter.
    pub fn add_station(&mut self, name: &str, code: &str, platforms: u8) -> StationId {
        self.add_station_at(name, code, platforms, Point::default())
    }

    /// Adds a station at a position on the map.
    pub fn add_station_at(
        &mut self,
        name: &str,
        code: &str,
        platforms: u8,
        position: Point,
    ) -> StationId {
        self.stations.push(Station {
            name: name.to_string(),
            code: code.to_string(),
            platforms,
            position,
        });
        StationId(self.stations.len() - 1)
    }

    pub fn add_section(
        &mut self,
        a: StationId,
        b: StationId,
        track: Track,
        run_time: Duration,
    ) -> SectionId {
        self.sections.push(Section {
            a,
            b,
            track,
            run_time,
        });
        SectionId(self.sections.len() - 1)
    }

    /// Adds a line, checking that track exists between every pair of stations.
    pub fn add_line(&mut self, name: &str, stations: &[StationId]) -> Result<LineId, NetworkError> {
        if stations.len() < 2 {
            return Err(NetworkError::LineTooShort(name.to_string()));
        }
        for pair in stations.windows(2) {
            if self.section_between(pair[0], pair[1]).is_none() {
                return Err(NetworkError::NoSection {
                    from: self.station(pair[0]).name.clone(),
                    to: self.station(pair[1]).name.clone(),
                });
            }
        }
        self.lines.push(Line {
            name: name.to_string(),
            stations: stations.to_vec(),
        });
        Ok(LineId(self.lines.len() - 1))
    }

    pub fn station(&self, id: StationId) -> &Station {
        &self.stations[id.0]
    }

    pub fn section(&self, id: SectionId) -> &Section {
        &self.sections[id.0]
    }

    pub fn line(&self, id: LineId) -> &Line {
        &self.lines[id.0]
    }

    pub fn stations(&self) -> impl Iterator<Item = (StationId, &Station)> {
        self.stations
            .iter()
            .enumerate()
            .map(|(i, s)| (StationId(i), s))
    }

    pub fn sections(&self) -> impl Iterator<Item = (SectionId, &Section)> {
        self.sections
            .iter()
            .enumerate()
            .map(|(i, s)| (SectionId(i), s))
    }

    pub fn lines(&self) -> impl Iterator<Item = (LineId, &Line)> {
        self.lines.iter().enumerate().map(|(i, l)| (LineId(i), l))
    }

    pub fn station_count(&self) -> usize {
        self.stations.len()
    }

    pub fn section_count(&self) -> usize {
        self.sections.len()
    }

    /// Finds the section joining two stations, in either direction.
    pub fn section_between(&self, x: StationId, y: StationId) -> Option<SectionId> {
        self.sections()
            .find(|(_, s)| (s.a == x && s.b == y) || (s.a == y && s.b == x))
            .map(|(id, _)| id)
    }

    /// How far along `line` each of its stations is, measured in fastest
    /// running time from the first station. Time-distance graphs use this
    /// as their distance axis.
    pub fn line_offsets(&self, line: LineId) -> Vec<(StationId, Duration)> {
        let stations = &self.line(line).stations;
        let mut offsets = vec![(stations[0], Duration::ZERO)];
        for pair in stations.windows(2) {
            let section = self
                .section_between(pair[0], pair[1])
                .expect("lines have track");
            let so_far = offsets.last().expect("starts with one entry").1;
            offsets.push((pair[1], so_far + self.section(section).run_time));
        }
        offsets
    }

    pub fn line_by_name(&self, name: &str) -> Option<LineId> {
        self.lines()
            .find(|(_, l)| l.name.eq_ignore_ascii_case(name))
            .map(|(id, _)| id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_sections_in_both_directions() {
        let mut net = Network::new();
        let x = net.add_station("X", "X", 1);
        let y = net.add_station("Y", "Y", 1);
        let z = net.add_station("Z", "Z", 1);
        let xy = net.add_section(x, y, Track::Single, Duration::mins(5));
        assert_eq!(net.section_between(x, y), Some(xy));
        assert_eq!(net.section_between(y, x), Some(xy));
        assert_eq!(net.section_between(x, z), None);
        assert_eq!(net.section(xy).direction_from(y), Direction::BtoA);
    }

    #[test]
    fn rejects_lines_without_track() {
        let mut net = Network::new();
        let x = net.add_station("X", "X", 1);
        let y = net.add_station("Y", "Y", 1);
        let err = net.add_line("Broken", &[x, y]).unwrap_err();
        assert_eq!(
            err,
            NetworkError::NoSection {
                from: "X".into(),
                to: "Y".into()
            }
        );
    }
}
