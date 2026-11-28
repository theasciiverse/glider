//! Saved games, in Glider 4's own file format: `gameRec` from
//! G-FileInNOut.p (ReadGame and WriteGame), as THINK Pascal lays it out on a
//! 68000, the same packing the house files use: big-endian, Booleans one
//! byte (two in a row share a word), `string[32]` padded to 34 bytes,
//! records padded to an even length.
//!
//! ```text
//!    0  version            Integer   $0100
//!    2  houseStamp         LongInt   the house's timeStamp
//!    6  roomIs, roomsHas   Integer x2
//!   10  nMortals, nBands, nEnergy    Integer x3
//!   16  isRightFace, hasEnteredLeft  Boolean x2
//!   18  theRoomScore, theSuppScore, workingGameNumberIs  LongInt x3
//!   30  whichHouse         string[32]
//!   64  firstHouse         string[32]
//!   98  prefs              Integer   0
//!  100  roomWasFlags       array[1..40] of Boolean
//!  140  stateOfRooms       array[1..40] of (stateCode, 16 x (amount, extra, isOn))
//! 4060  end
//! ```
//!
//! The layout follows the Pascal record and the packing measured on the house
//! files; no saved game from a real Mac was at hand to check it against.
//!
//! After the record a file written here may carry the folder its house came
//! from (`AVDIR`, a length and the path in UTF-8), for houses played from
//! disk. Glider on a Mac reads only the record's own bytes, so the extra
//! does not stand in its way.

use crate::house::{House, MAX_OBJECTS, MAX_ROOMS};
use std::path::{Path, PathBuf};

pub const GAME_LEN: usize = 4060;
const ROOM_STATE: usize = 2 + MAX_OBJECTS * 6;
const VERSION: i32 = 0x0100;
const DIR_TAG: &[u8] = b"AVDIR";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MiniObject {
    pub amount: i32,
    pub extra: i32,
    pub is_on: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RoomState {
    pub condition: i32,
    pub objects: [MiniObject; MAX_OBJECTS],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedGame {
    pub house_stamp: i32,
    pub room_at: i32,
    pub rooms_passed: i32,
    pub mortals: i32,
    pub bands: i32,
    pub energy: i32,
    pub is_right: bool,
    pub entered_left: bool,
    pub room_score: i64,
    pub supp_score: i64,
    pub game_number: i32,
    /// The house the glider is in, and the first of its sequence (whose
    /// high scores the game is for). MacRoman.
    pub which_house: Vec<u8>,
    pub first_house: Vec<u8>,
    /// Rooms 1 to 40 at indexes 1 to 40, as in the Pascal.
    pub visits: [bool; MAX_ROOMS + 1],
    pub rooms: Vec<RoomState>,
    /// Where the house file was, for a house from disk.
    pub house_dir: Option<PathBuf>,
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

fn put32(d: &mut [u8], at: usize, v: i64) {
    d[at..at + 4].copy_from_slice(&(v as i32).to_be_bytes());
}

fn put_pstring(d: &mut [u8], at: usize, s: &[u8]) {
    let n = s.len().min(32);
    d[at] = n as u8;
    d[at + 1..at + 1 + n].copy_from_slice(&s[..n]);
}

impl SavedGame {
    /// The states of a house's rooms, as they stand.
    pub fn rooms_of(house: &House) -> Vec<RoomState> {
        let mut v = vec![RoomState::default()];
        for r in 1..=MAX_ROOMS {
            let room = &house.rooms[r];
            let mut s = RoomState { condition: room.condition, ..RoomState::default() };
            for (m, o) in s.objects.iter_mut().zip(room.objects.iter()) {
                *m = MiniObject { amount: o.amount, extra: o.extra, is_on: o.is_on };
            }
            v.push(s);
        }
        v
    }

    /// Put the saved room states back into a house.
    pub fn apply_rooms(&self, house: &mut House) {
        for r in 1..=MAX_ROOMS {
            let (Some(s), Some(room)) = (self.rooms.get(r), house.rooms.get_mut(r)) else { continue };
            room.condition = s.condition;
            for (o, m) in room.objects.iter_mut().zip(s.objects.iter()) {
                o.amount = m.amount;
                o.extra = m.extra;
                o.is_on = m.is_on;
            }
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut d = vec![0u8; GAME_LEN];
        put16(&mut d, 0, VERSION);
        put32(&mut d, 2, self.house_stamp as i64);
        put16(&mut d, 6, self.room_at);
        put16(&mut d, 8, self.rooms_passed);
        put16(&mut d, 10, self.mortals);
        put16(&mut d, 12, self.bands);
        put16(&mut d, 14, self.energy);
        d[16] = self.is_right as u8;
        d[17] = self.entered_left as u8;
        put32(&mut d, 18, self.room_score);
        put32(&mut d, 22, self.supp_score);
        put32(&mut d, 26, self.game_number as i64);
        put_pstring(&mut d, 30, &self.which_house);
        put_pstring(&mut d, 64, &self.first_house);
        put16(&mut d, 98, 0);
        for r in 1..=MAX_ROOMS {
            d[100 + r - 1] = self.visits[r] as u8;
            let at = 140 + (r - 1) * ROOM_STATE;
            let s = self.rooms.get(r).copied().unwrap_or_default();
            put16(&mut d, at, s.condition);
            for (i, m) in s.objects.iter().enumerate() {
                let q = at + 2 + i * 6;
                put16(&mut d, q, m.amount);
                put16(&mut d, q + 2, m.extra);
                d[q + 4] = m.is_on as u8;
            }
        }
        if let Some(dir) = &self.house_dir {
            let p = dir.to_string_lossy();
            d.extend_from_slice(DIR_TAG);
            d.extend_from_slice(&(p.len() as u16).to_be_bytes());
            d.extend_from_slice(p.as_bytes());
        }
        d
    }

    /// A saved game, or why not. Version $0200 and later is refused, as
    /// ReadGame does ("from a newer version of Glider").
    pub fn parse(d: &[u8]) -> Result<SavedGame, String> {
        if d.len() < GAME_LEN {
            return Err("not a Glider saved game (too short)".into());
        }
        let version = be16(d, 0);
        if version >= 0x0200 {
            return Err("saved by a newer version of Glider".into());
        }
        if version != VERSION {
            return Err("not a Glider saved game".into());
        }
        let pstr = |at: usize| {
            let n = (d[at] as usize).min(32);
            d[at + 1..at + 1 + n].to_vec()
        };
        let mut visits = [false; MAX_ROOMS + 1];
        let mut rooms = vec![RoomState::default()];
        for r in 1..=MAX_ROOMS {
            visits[r] = d[100 + r - 1] != 0;
            let at = 140 + (r - 1) * ROOM_STATE;
            let mut s = RoomState { condition: be16(d, at), ..RoomState::default() };
            for (i, m) in s.objects.iter_mut().enumerate() {
                let q = at + 2 + i * 6;
                *m = MiniObject { amount: be16(d, q), extra: be16(d, q + 2), is_on: d[q + 4] != 0 };
            }
            rooms.push(s);
        }
        let rest = &d[GAME_LEN..];
        let house_dir = (rest.len() > DIR_TAG.len() + 2 && rest.starts_with(DIR_TAG))
            .then(|| {
                let n = u16::from_be_bytes([rest[5], rest[6]]) as usize;
                rest.get(7..7 + n).map(|p| PathBuf::from(String::from_utf8_lossy(p).into_owned()))
            })
            .flatten();
        let g = SavedGame {
            house_stamp: be32(d, 2),
            room_at: be16(d, 6),
            rooms_passed: be16(d, 8),
            mortals: be16(d, 10),
            bands: be16(d, 12),
            energy: be16(d, 14),
            is_right: d[16] != 0,
            entered_left: d[17] != 0,
            room_score: be32(d, 18) as i64,
            supp_score: be32(d, 22) as i64,
            game_number: be32(d, 26),
            which_house: pstr(30),
            first_house: pstr(64),
            visits,
            rooms,
            house_dir,
        };
        if !(1..=MAX_ROOMS as i32).contains(&g.room_at) || g.mortals < 1 || g.which_house.is_empty() {
            return Err("the saved game makes no sense".into());
        }
        Ok(g)
    }

    pub fn read(path: &Path) -> Result<SavedGame, String> {
        let d = std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        SavedGame::parse(&d)
    }

    pub fn write(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        // whole or not at all: a half-written save would lose the old one
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, self.to_bytes()).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, path).map_err(|e| format!("cannot write {}: {e}", path.display()))
    }
}

/// Where the saved game for a house goes: one per starting house, in the
/// data folder's `saved/`, named after the house.
pub fn slot(first_house: &str) -> Option<PathBuf> {
    let name: String = first_house.chars().map(|c| if c == '/' || c == '\\' || c.is_control() { '_' } else { c }).collect();
    Some(crate::save::dir()?.join("saved").join(format!("{name}.glg")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::house::Library;

    #[test]
    fn a_game_survives_the_round_trip() {
        let h = Library::default().load(b"The House").unwrap();
        let mut visits = [false; MAX_ROOMS + 1];
        visits[1] = true;
        visits[2] = true;
        let mut rooms = SavedGame::rooms_of(&h);
        rooms[3].objects[2].amount = 0;
        rooms[3].condition = 0;
        let g = SavedGame {
            house_stamp: h.time_stamp,
            room_at: 3,
            rooms_passed: 3,
            mortals: 4,
            bands: 7,
            energy: 120,
            is_right: false,
            entered_left: true,
            room_score: 1000,
            supp_score: 4321,
            game_number: 12345,
            which_house: b"The House".to_vec(),
            first_house: b"The House".to_vec(),
            visits,
            rooms,
            house_dir: Some(PathBuf::from("/some/where")),
        };
        let b = g.to_bytes();
        assert_eq!(&b[..2], &[1, 0]);
        assert_eq!(b[30], 9);
        assert_eq!(&b[31..40], b"The House");
        assert_eq!(SavedGame::parse(&b).unwrap(), g);
        // the record alone, as a Mac would have written it
        let mut plain = g.clone();
        plain.house_dir = None;
        assert_eq!(SavedGame::parse(&b[..GAME_LEN]).unwrap(), plain);
    }

    #[test]
    fn a_newer_version_is_refused() {
        let mut d = vec![0u8; GAME_LEN];
        d[0] = 2;
        assert!(SavedGame::parse(&d).unwrap_err().contains("newer"));
        assert!(SavedGame::parse(&d[..100]).is_err());
    }
}
