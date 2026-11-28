//! Glider 4 house files (`houseRec` in G-Globals.p), read as written by
//! THINK Pascal on a 68000: big-endian, strings as Pascal `string[n]`
//! padded to an even length, Booleans one byte.
//!
//! The houses that come with Glider are built into the game; any other
//! Glider 4 house file can be played from disk.

use crate::mac::{mac_roman, pstring};
use std::path::{Path, PathBuf};

pub const HOUSE_LEN: usize = 13830;
const HEADER: usize = 1270;
const ROOM: usize = 314;
pub const MAX_ROOMS: usize = 40;
pub const MAX_OBJECTS: usize = 16;

/// A QuickDraw rectangle, in SetRect's order.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect { left, top, right, bottom }
    }

    /// `nullRect`, far off the screen.
    pub const NULL: Rect = Rect::new(-500, -500, -500, -500);

    pub fn width(&self) -> i32 {
        self.right - self.left
    }

    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }

    pub fn offset(&mut self, dx: i32, dy: i32) {
        self.left += dx;
        self.right += dx;
        self.top += dy;
        self.bottom += dy;
    }

    pub fn offset_by(mut self, dx: i32, dy: i32) -> Rect {
        self.offset(dx, dy);
        self
    }

    pub fn inset(&mut self, dx: i32, dy: i32) {
        self.left += dx;
        self.right -= dx;
        self.top += dy;
        self.bottom -= dy;
    }

    pub fn inset_by(mut self, dx: i32, dy: i32) -> Rect {
        self.inset(dx, dy);
        self
    }

    /// The same size, moved so its top left is at (x, y).
    pub fn at(self, x: i32, y: i32) -> Rect {
        self.offset_by(x - self.left, y - self.top)
    }

    pub fn empty(&self) -> bool {
        self.right <= self.left || self.bottom <= self.top
    }

    /// SectRect's answer: do they overlap by at least a pixel?
    pub fn sect(&self, o: &Rect) -> bool {
        self.left.max(o.left) < self.right.min(o.right) && self.top.max(o.top) < self.bottom.min(o.bottom)
    }

    /// UnionRect.
    pub fn union(&self, o: &Rect) -> Rect {
        if self.empty() {
            return *o;
        }
        if o.empty() {
            return *self;
        }
        Rect::new(self.left.min(o.left), self.top.min(o.top), self.right.max(o.right), self.bottom.max(o.bottom))
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Object {
    pub kind: i32,
    pub bound: Rect,
    pub amount: i32,
    pub extra: i32,
    pub is_on: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Room {
    pub name: Vec<u8>,
    pub n_objects: i32,
    pub back_pict: i32,
    pub tile_order: [i32; 8],
    pub left_open: bool,
    pub right_open: bool,
    pub animate_kind: i32,
    pub animate_number: i32,
    pub animate_delay: i32,
    pub condition: i32,
    pub objects: [Object; MAX_OBJECTS],
}

#[derive(Clone, Debug)]
pub struct House {
    pub version: i32,
    pub n_rooms: i32,
    /// `timeStamp`: when the Room Editor last saved the house. A saved game
    /// keeps it, to tell when the house changed under it.
    pub time_stamp: i32,
    pub next_file: Vec<u8>,
    pub first_file: Vec<u8>,
    /// Rooms 1 to 40 at indexes 1 to 40; index 0 is unused, as in the Pascal.
    pub rooms: Vec<Room>,
    /// The file as read, so what this game does not use (the high scores
    /// Glider kept in it, `pictFile`) is written back unchanged.
    pub raw: Vec<u8>,
}

fn be16(d: &[u8], at: usize) -> i32 {
    i16::from_be_bytes([d[at], d[at + 1]]) as i32
}

fn be32(d: &[u8], at: usize) -> i32 {
    i32::from_be_bytes([d[at], d[at + 1], d[at + 2], d[at + 3]])
}

fn put16(d: &mut [u8], at: usize, v: i32) {
    d[at..at + 2].copy_from_slice(&(v as i16).to_be_bytes());
}

fn put32(d: &mut [u8], at: usize, v: i32) {
    d[at..at + 4].copy_from_slice(&v.to_be_bytes());
}

/// A Pascal `string[n]` in its `len` bytes (n + 1, padded to even).
fn put_pstring(d: &mut [u8], at: usize, len: usize, s: &[u8]) {
    let n = s.len().min(len - 1).min(255);
    d[at] = n as u8;
    d[at + 1..at + 1 + n].copy_from_slice(&s[..n]);
}

fn put_mac_rect(d: &mut [u8], at: usize, r: Rect) {
    put16(d, at, r.top);
    put16(d, at + 2, r.left);
    put16(d, at + 4, r.bottom);
    put16(d, at + 6, r.right);
}

/// A Mac `Rect` as stored: top, left, bottom, right.
fn mac_rect(d: &[u8], at: usize) -> Rect {
    Rect::new(be16(d, at + 2), be16(d, at), be16(d, at + 6), be16(d, at + 4))
}

impl House {
    pub fn parse(d: &[u8]) -> Option<House> {
        if d.len() < HOUSE_LEN {
            return None;
        }
        let version = be16(d, 0);
        if version != 0x0100 {
            return None;
        }
        let mut rooms = vec![Room::default()];
        for r in 0..MAX_ROOMS {
            let o = HEADER + r * ROOM;
            let mut room = Room {
                name: pstring(&d[o..o + 26]),
                n_objects: be16(d, o + 26).clamp(0, MAX_OBJECTS as i32),
                back_pict: be16(d, o + 28),
                tile_order: [0; 8],
                left_open: d[o + 46] != 0,
                right_open: d[o + 47] != 0,
                animate_kind: be16(d, o + 48),
                animate_number: be16(d, o + 50),
                animate_delay: be32(d, o + 52),
                condition: be16(d, o + 56),
                objects: [Object::default(); MAX_OBJECTS],
            };
            for (i, t) in room.tile_order.iter_mut().enumerate() {
                *t = be16(d, o + 30 + i * 2).clamp(0, 7);
            }
            for (i, ob) in room.objects.iter_mut().enumerate() {
                let q = o + 58 + i * 16;
                *ob = Object { kind: be16(d, q), bound: mac_rect(d, q + 2), amount: be16(d, q + 10), extra: be16(d, q + 12), is_on: d[q + 14] != 0 };
            }
            rooms.push(room);
        }
        Some(House {
            version,
            n_rooms: be16(d, 2).clamp(0, MAX_ROOMS as i32),
            time_stamp: be32(d, 4),
            next_file: pstring(&d[1202..1236]),
            first_file: pstring(&d[1236..1270]),
            rooms,
            raw: d[..HOUSE_LEN].to_vec(),
        })
    }

    /// The house file, as the Room Editor writes it (WriteFile: the whole
    /// `houseRec`). Only what was changed since it was read is written; the
    /// rest (the high scores Glider kept in it, `pictFile`, the bytes after
    /// a name's end) stays as it was.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut d = if self.raw.len() == HOUSE_LEN { self.raw.clone() } else { vec![0u8; HOUSE_LEN] };
        let was = House::parse(&d);
        let blank = Room::default();
        put16(&mut d, 0, 0x0100);
        if was.as_ref().is_none_or(|w| w.n_rooms != self.n_rooms) {
            put16(&mut d, 2, self.n_rooms);
        }
        put32(&mut d, 4, self.time_stamp);
        if was.as_ref().is_none_or(|w| w.next_file != self.next_file) {
            put_pstring(&mut d, 1202, 34, &self.next_file);
        }
        if was.as_ref().is_none_or(|w| w.first_file != self.first_file) {
            put_pstring(&mut d, 1236, 34, &self.first_file);
        }
        for r in 0..MAX_ROOMS {
            let o = HEADER + r * ROOM;
            let room = &self.rooms[r + 1];
            let old = was.as_ref().map_or(&blank, |w| &w.rooms[r + 1]);
            if old.name != room.name {
                put_pstring(&mut d, o, 26, &room.name);
            }
            if old.n_objects != room.n_objects {
                put16(&mut d, o + 26, room.n_objects);
            }
            if old.back_pict != room.back_pict {
                put16(&mut d, o + 28, room.back_pict);
            }
            for (i, t) in room.tile_order.iter().enumerate() {
                if old.tile_order[i] != *t {
                    put16(&mut d, o + 30 + i * 2, *t);
                }
            }
            if old.left_open != room.left_open {
                d[o + 46] = room.left_open as u8;
            }
            if old.right_open != room.right_open {
                d[o + 47] = room.right_open as u8;
            }
            if old.animate_kind != room.animate_kind {
                put16(&mut d, o + 48, room.animate_kind);
            }
            if old.animate_number != room.animate_number {
                put16(&mut d, o + 50, room.animate_number);
            }
            if old.animate_delay != room.animate_delay {
                put32(&mut d, o + 52, room.animate_delay);
            }
            if old.condition != room.condition {
                put16(&mut d, o + 56, room.condition);
            }
            for (i, ob) in room.objects.iter().enumerate() {
                let q = o + 58 + i * 16;
                let was_ob = old.objects[i];
                if was_ob.kind != ob.kind {
                    put16(&mut d, q, ob.kind);
                }
                if was_ob.bound != ob.bound {
                    put_mac_rect(&mut d, q + 2, ob.bound);
                }
                if was_ob.amount != ob.amount {
                    put16(&mut d, q + 10, ob.amount);
                }
                if was_ob.extra != ob.extra {
                    put16(&mut d, q + 12, ob.extra);
                }
                if was_ob.is_on != ob.is_on {
                    d[q + 14] = ob.is_on as u8;
                }
            }
        }
        d
    }
}

/// Does a house name point anywhere? The Pascal treats '' and 'nil' as no.
pub fn names_a_file(n: &[u8]) -> bool {
    !n.is_empty() && n != b"nil"
}

macro_rules! houses {
    ($($name:literal),* $(,)?) => {
        &[$(($name, include_bytes!(concat!("../Houses/", $name)) as &[u8])),*]
    };
}

/// The houses in the Glider 4 repository, by file name.
pub const BUILT_IN: &[(&str, &[u8])] = houses![
    "The House",
    "The House 2",
    "Combo House",
    "Combo House 2",
    "Combo House 3",
    "Combo House 4",
    "Glass House",
    "Glass House 2",
    "Hands-off House",
    "House Full of Stuff",
    "House Full of Stuff 2",
    "House Full of Stuff Next Door",
    "House Full of Stuff Next Door 2",
    "House of Doom",
    "House of the Rising Sun",
    "House of the Rising Sun 1",
    "House of the Rising Sun 2",
    "House of the Rising Sun 3",
    "Lumpy's Home",
    "Mad House",
    "Mad House 2",
    "Usher House",
];

/// A change to a built-in house so it plays well here. Glider here keeps
/// the game's own 2 ticks a frame; some houses were tuned on slower Macs,
/// where a frame took longer, and their tick-counted timers (toasters,
/// outlets, fish) no longer meet the glider where their authors meant.
/// Each patch moves one timer into the middle of the range that works,
/// found by playing the house through (`search_hands_off_patch`).
struct Patch {
    house: &'static str,
    room: usize,
    /// 1-based, as in the Room Editor.
    object: usize,
    extra: bool,
    from: i32,
    to: i32,
}

const PATCHES: &[Patch] = &[
    // Hands-off House plays itself; without these it loses gliders
    // room 7, '. . . junior birdman.': the toaster's wait between launches
    // (40 to 65 work)
    Patch { house: "Hands-off House", room: 7, object: 7, extra: true, from: 30, to: 50 },
    // room 13, 'Shockproof!': the middle outlet's pause between sparks
    // (150 and up work); Ward Hartenstein fixed this room once himself, by
    // the left outlet's delay
    Patch { house: "Hands-off House", room: 13, object: 12, extra: false, from: 65, to: 175 },
    // room 17, 'Zig-zag 3': the fish's wait between jumps (80 to 95 work)
    Patch { house: "Hands-off House", room: 17, object: 13, extra: true, from: 60, to: 88 },
];

fn patch(name: &str, h: &mut House) {
    for p in PATCHES.iter().filter(|p| p.house == name) {
        let Some(o) = h.rooms.get_mut(p.room).and_then(|r| r.objects.get_mut(p.object - 1)) else { continue };
        let field = if p.extra { &mut o.extra } else { &mut o.amount };
        // only over the value it was made for
        if *field == p.from {
            *field = p.to;
        } else {
            log::warn!("{name} room {} object {}: patch for {} found {}", p.room, p.object, p.from, field);
        }
    }
}

/// Where houses come from: the built-in ones, and a folder for others (the
/// folder of a house file opened from disk, so its next files are found
/// beside it, as on the Mac).
#[derive(Clone, Default)]
pub struct Library {
    pub dir: Option<PathBuf>,
}

impl Library {
    pub fn load(&self, name: &[u8]) -> Option<House> {
        let text = mac_roman(name);
        if let Some(dir) = &self.dir {
            let p = dir.join(&text);
            if let Ok(d) = std::fs::read(&p) {
                return House::parse(&d);
            }
        }
        if let Some((n, d)) = BUILT_IN.iter().find(|(n, _)| n.as_bytes() == name || *n == text) {
            let mut h = House::parse(d)?;
            patch(n, &mut h);
            return Some(h);
        }
        // houses built in the Room Editor here
        let p = my_houses()?.join(&text);
        House::parse(&std::fs::read(p).ok()?)
    }

    /// Where a house of this name is kept as a file, if it is not built in.
    pub fn file_of(&self, name: &[u8]) -> Option<PathBuf> {
        let text = mac_roman(name);
        if let Some(dir) = &self.dir {
            let p = dir.join(&text);
            if p.is_file() {
                return Some(p);
            }
        }
        if is_built_in(&text) {
            return None;
        }
        let p = my_houses()?.join(&text);
        p.is_file().then_some(p)
    }

    /// A house file from disk; the library then looks beside it first.
    pub fn open(path: &Path) -> Option<(Library, Vec<u8>, House)> {
        let d = std::fs::read(path).ok()?;
        let h = House::parse(&d)?;
        let name = path.file_name()?.to_string_lossy().into_owned();
        let lib = Library { dir: path.parent().map(Path::to_path_buf) };
        // file names are UTF-8 here; house names inside are MacRoman, and
        // only the ASCII ones round-trip, which is all the shipped houses use
        Some((lib, name.into_bytes(), h))
    }
}

/// The folder the Room Editor saves new houses in: `houses/` in the data
/// folder. They are played by name, as the built-in ones.
pub fn my_houses() -> Option<PathBuf> {
    Some(crate::save::dir()?.join("houses"))
}

pub fn is_built_in(name: &str) -> bool {
    BUILT_IN.iter().any(|(n, _)| *n == name)
}

/// The houses a game starts in: those that are not the second part of
/// another, built in and then the player's own (`my_houses`).
pub fn starting_houses() -> Vec<String> {
    let starts = |n: &str, h: &House| !names_a_file(&h.first_file) || h.first_file == n.as_bytes();
    let mut v: Vec<String> = BUILT_IN.iter().filter(|(n, d)| House::parse(d).is_some_and(|h| starts(n, &h))).map(|(n, _)| n.to_string()).collect();
    let mut mine: Vec<String> = my_houses()
        .and_then(|d| std::fs::read_dir(d).ok())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            let h = House::parse(&std::fs::read(e.path()).ok()?)?;
            (starts(&n, &h) && !is_built_in(&n)).then_some(n)
        })
        .collect();
    mine.sort();
    v.extend(mine);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_built_in_house_reads() {
        for (n, d) in BUILT_IN {
            let h = House::parse(d).unwrap_or_else(|| panic!("{n}"));
            assert!(h.n_rooms > 0, "{n}");
        }
    }

    #[test]
    fn every_built_in_house_writes_back_as_it_was_read() {
        for (n, d) in BUILT_IN {
            let h = House::parse(d).unwrap();
            assert_eq!(&h.to_bytes()[..], &d[..HOUSE_LEN], "{n}");
        }
    }

    #[test]
    fn the_house_starts_with_welcome() {
        let h = Library::default().load(b"The House").unwrap();
        assert_eq!(h.rooms[1].name, b"Welcome...");
        assert!(!h.rooms[1].left_open && h.rooms[1].right_open);
        assert_eq!(h.rooms[1].objects[1].bound, Rect::new(186, 223, 356, 232));
        assert_eq!(h.next_file, b"The House 2");
    }
}
