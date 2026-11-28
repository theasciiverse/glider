//! The Room Editor, for building houses: Calhoun's Room Editor 1.03 (its
//! THINK Pascal source is in RoomEditor_103/) as a terminal screen. It edits
//! Glider 4 house files and keeps to the rules his editor kept: sixteen
//! objects a room, forty rooms a house, one toaster, window and mirror a room,
//! the checks of ErrorCheckObject, the defaults of DragOffPalette and
//! SetUpFields, SortObjects' order (paintings, mirrors and windows last), and
//! the house file written as WriteFile writes it.
//!
//! What a mouse and dialogs did there is done here with keys, the mouse
//! (click to select, drag to move) and forms over the room.

use crate::assets::Assets;
use crate::draw::{self, Look};
use crate::game::*;
use crate::gfx::{self, Canvas};
use crate::house::{House, Library, MAX_OBJECTS, MAX_ROOMS, Object, Rect, Room, is_built_in, my_houses, names_a_file};
use crate::mac::mac_roman;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::path::PathBuf;

const STAIR_VERT: i32 = 54;
const NUL_OBJ: i32 = 0;

/// The objects of the Room Editor's tool palette, in its order, with the
/// names this editor shows.
pub const KINDS: &[(i32, &str)] = &[
    (TABLE, "Table"),
    (SHELF, "Shelf"),
    (BOOKS, "Books"),
    (CABNET, "Cabinet"),
    (EXT_RCT, "Exit (to another room)"),
    (OBS_RCT, "Obstacle (unseen)"),
    (FLR_VNT, "Floor vent"),
    (CEL_VNT, "Ceiling vent"),
    (CEL_DCT, "Ceiling duct"),
    (CANDLE, "Candle"),
    (LFT_FAN, "Fan blowing left"),
    (RIT_FAN, "Fan blowing right"),
    (CLOCK, "Clock (points)"),
    (PAPER, "Folded paper (extra glider)"),
    (GREASE, "Grease"),
    (BNS_RCT, "Bonus (unseen points)"),
    (BATTRY, "Battery"),
    (RBR_BND, "Rubber bands"),
    (LIT_SWT, "Light switch"),
    (OUTLET, "Outlet"),
    (THERMO, "Thermostat"),
    (SHREDR, "Shredder"),
    (PWR_SWT, "Power switch"),
    (GUITAR, "Guitar"),
    (DRIP, "Drip"),
    (TOASTR, "Toaster"),
    (BALL, "Ball"),
    (FSH_BWL, "Fish bowl"),
    (TEA_KTL, "Teakettle"),
    (WINDOW, "Window"),
    (PAINTG, "Painting"),
    (MIRROR, "Mirror"),
    (BASKET, "Basket"),
    (MAC_TSH, "Macintosh"),
    (UP_STAR, "Stairs up"),
    (DN_STAR, "Stairs down"),
];

pub fn kind_name(kind: i32) -> &'static str {
    KINDS.iter().find(|(k, _)| *k == kind).map_or("?", |(_, n)| n)
}

/// What the editor asks the game to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    /// Try it: fly the glider through the house from this room.
    Try(i32),
    Quit,
}

#[derive(Clone, Debug)]
enum Val {
    Num { v: i32, min: i32, max: i32 },
    Text { s: String, max: usize },
    Choice { i: usize, opts: Vec<&'static str> },
}

#[derive(Clone, Debug)]
struct Field {
    label: &'static str,
    val: Val,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FormFor {
    Object,
    Room,
    House,
}

#[derive(Clone, Debug)]
struct Form {
    title: String,
    fields: Vec<Field>,
    at: usize,
    what: FormFor,
    /// Typing replaces a number until the field is left.
    fresh: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ask {
    /// Quit with changes unsaved: S save, D discard.
    Quit,
    DeleteRoom,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PromptFor {
    GoTo,
    SaveAs,
}

#[derive(Clone, Debug)]
enum Mode {
    Room,
    Palette(usize),
    Form(Form),
    Ask(Ask),
    Prompt(PromptFor, String),
}

pub struct Editor {
    pub lib: Library,
    /// The house's file name.
    pub name: Vec<u8>,
    pub house: House,
    /// Where Save writes; None until the house has a file of its own (a
    /// built-in house is saved under a new name, in `my_houses`).
    pub path: Option<PathBuf>,
    pub room: i32,
    /// The selected object, 0-based.
    pub sel: Option<usize>,
    clip: Option<Object>,
    pub dirty: bool,
    mode: Mode,
    pub note: Option<String>,
    /// Where an added object goes: the last place clicked, else the middle.
    spot: (i32, i32),
    drag: Option<(i32, i32)>,
    pub want: Option<Want>,
}

impl Editor {
    pub fn new(lib: Library, name: Vec<u8>, house: House) -> Editor {
        let path = lib.file_of(&name);
        log::info!("editor open {:?} file={:?}", mac_roman(&name), path);
        let mut e = Editor {
            lib,
            name,
            house,
            path,
            room: 1,
            sel: None,
            clip: None,
            dirty: false,
            mode: Mode::Room,
            note: None,
            spot: (256, 171),
            drag: None,
            want: None,
        };
        if e.house.n_rooms < 1 {
            e.house.n_rooms = 1;
            e.house.rooms[1] = flush_room(1);
        }
        e
    }

    /// A new house, as DoNewHouse: one blank room.
    pub fn new_house() -> Editor {
        let mut h = House::parse(&vec![1u8, 0].into_iter().chain(std::iter::repeat_n(0, crate::house::HOUSE_LEN - 2)).collect::<Vec<u8>>()).expect("a blank house parses");
        h.raw.clear();
        h.n_rooms = 1;
        h.rooms[1] = flush_room(1);
        let mut e = Editor::new(Library::default(), b"untitled".to_vec(), h);
        e.path = None;
        e.dirty = true;
        e
    }

    fn the_room(&self) -> &Room {
        &self.house.rooms[self.room as usize]
    }

    fn the_room_mut(&mut self) -> &mut Room {
        self.dirty = true;
        &mut self.house.rooms[self.room as usize]
    }

    fn objects(&self) -> &[Object] {
        let r = self.the_room();
        &r.objects[..r.n_objects.clamp(0, 16) as usize]
    }

    fn say(&mut self, s: impl Into<String>) {
        let s = s.into();
        log::info!("editor note {s:?}");
        self.note = Some(s);
    }

    // -----------------------------------------------------------------
    // pictures

    /// The room as Glider draws it (with its air shown), the selected object
    /// framed, and the rectangles Glider never draws (exits, obstacles,
    /// bonuses) outlined.
    pub fn picture(&self, a: &Assets, look: Look) -> Canvas {
        let mut g = Game::new(self.lib.clone(), &self.name, self.house.clone(), Method::HoldKey, 1);
        g.air_visible = true;
        g.warp(self.room);
        // the editor shows a dark room's things too
        g.lights_out = false;
        let look = if look == Look::Silhouette { Look::Original } else { look };
        let mut c = draw::room_picture(a, &g, look);
        for (i, o) in self.objects().iter().enumerate() {
            if matches!(o.kind, EXT_RCT | OBS_RCT | BNS_RCT) {
                dotted(&mut c, o.bound, if o.kind == BNS_RCT { gfx::YELLOW } else { gfx::LT_BLUE });
            }
            if Some(i) == self.sel {
                let r = o.bound.inset_by(-2, -2);
                c.invert(Rect::new(r.left, r.top, r.right, r.top + 2));
                c.invert(Rect::new(r.left, r.bottom - 2, r.right, r.bottom));
                c.invert(Rect::new(r.left, r.top + 2, r.left + 2, r.bottom - 2));
                c.invert(Rect::new(r.right - 2, r.top + 2, r.right, r.bottom - 2));
                // the handle's end: an air column, a fan's reach, a spill
                if let Some((x, y)) = handle_point(o) {
                    c.fill(Rect::new(x - 3, y - 3, x + 3, y + 3), gfx::RED);
                }
            }
        }
        c
    }

    /// The two lines under the room.
    pub fn status(&self) -> (String, String) {
        let r = self.the_room();
        let mut line = format!("Room {} of {}: {}   {} objects", self.room, self.house.n_rooms, mac_roman(&r.name), r.n_objects);
        if let Some(i) = self.sel
            && let Some(o) = self.objects().get(i)
        {
            let d = describe(o);
            let d = if d.is_empty() { String::new() } else { format!(", {d}") };
            line += &format!("   [{} {} at {},{} {}x{}{d}]", i + 1, kind_name(o.kind), o.bound.left, o.bound.top, o.bound.width(), o.bound.height());
        }
        if self.dirty {
            line += "   (changed)";
        }
        let help = match &self.mode {
            Mode::Room if self.sel.is_some() => "Arrows move  [ ] { } size  Enter info  Del cut  C copy  V paste  Tab next  Esc done",
            Mode::Room => "A add  Tab select  PgUp/PgDn room  N new room  D delete room  R room  H house  G go to  T try  S save  Q quit",
            Mode::Palette(_) => "Up/Down choose an object, Enter add it, Esc back",
            Mode::Form(_) => "Up/Down field  Left/Right change  type a value  Enter keep  Esc cancel",
            Mode::Ask(Ask::Quit) => "Changes not saved: S save, D discard them, Esc stay",
            Mode::Ask(Ask::DeleteRoom) => "Delete this room? Y yes, any other key no",
            Mode::Prompt(PromptFor::GoTo, _) => "Room number, Enter to go, Esc back",
            Mode::Prompt(PromptFor::SaveAs, _) => "The new house's name, Enter to save, Esc back",
        };
        let help = self.note.clone().unwrap_or_else(|| help.to_string());
        (line, help)
    }

    /// A box drawn over the room: the palette, a form or a prompt, as lines
    /// (the first is its title) and which line is chosen.
    pub fn panel(&self) -> Option<(Vec<String>, Option<usize>)> {
        match &self.mode {
            Mode::Palette(at) => {
                let mut v = vec!["Add an object".to_string()];
                v.extend(KINDS.iter().map(|(_, n)| n.to_string()));
                Some((v, Some(at + 1)))
            }
            Mode::Form(f) => {
                let mut v = vec![f.title.clone()];
                for fl in &f.fields {
                    let val = match &fl.val {
                        Val::Num { v, .. } => v.to_string(),
                        Val::Text { s, .. } => format!("{s}_"),
                        Val::Choice { i, opts } => format!("< {} >", opts[*i]),
                    };
                    v.push(format!("{:<24} {val}", fl.label));
                }
                Some((v, Some(f.at + 1)))
            }
            Mode::Prompt(p, s) => {
                let t = if *p == PromptFor::GoTo { "Go to room" } else { "Save the house as" };
                Some((vec![t.to_string(), format!("{s}_")], Some(1)))
            }
            _ => None,
        }
    }

    // -----------------------------------------------------------------
    // keys

    pub fn key(&mut self, k: KeyEvent) {
        self.note = None;
        let shift = k.modifiers.contains(KeyModifiers::SHIFT);
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        match self.mode.clone() {
            Mode::Room => self.room_key(k.code, shift, ctrl),
            Mode::Palette(at) => match k.code {
                KeyCode::Up => self.mode = Mode::Palette(at.saturating_sub(1)),
                KeyCode::Down => self.mode = Mode::Palette((at + 1).min(KINDS.len() - 1)),
                KeyCode::PageUp => self.mode = Mode::Palette(at.saturating_sub(10)),
                KeyCode::PageDown => self.mode = Mode::Palette((at + 10).min(KINDS.len() - 1)),
                KeyCode::Enter => {
                    self.mode = Mode::Room;
                    self.add(KINDS[at].0);
                }
                KeyCode::Esc | KeyCode::Char('q') => self.mode = Mode::Room,
                _ => {}
            },
            Mode::Form(f) => self.form_key(f, k.code),
            Mode::Ask(Ask::Quit) => match k.code {
                KeyCode::Char('s' | 'S') => {
                    self.mode = Mode::Room;
                    if self.save() {
                        self.want = Some(Want::Quit);
                    }
                }
                KeyCode::Char('d' | 'D') => {
                    log::info!("editor quit, changes discarded");
                    self.want = Some(Want::Quit);
                }
                _ => self.mode = Mode::Room,
            },
            Mode::Ask(Ask::DeleteRoom) => {
                self.mode = Mode::Room;
                if matches!(k.code, KeyCode::Char('y' | 'Y')) {
                    self.delete_room();
                }
            }
            Mode::Prompt(p, mut s) => match k.code {
                KeyCode::Esc => self.mode = Mode::Room,
                KeyCode::Backspace => {
                    s.pop();
                    self.mode = Mode::Prompt(p, s);
                }
                KeyCode::Enter => {
                    self.mode = Mode::Room;
                    match p {
                        PromptFor::GoTo => match s.trim().parse::<i32>() {
                            Ok(n) if (1..=self.house.n_rooms).contains(&n) => self.go(n),
                            _ => self.say(format!("There is no room {}.", s.trim())),
                        },
                        PromptFor::SaveAs => {
                            self.save_as(s.trim());
                        }
                    }
                }
                KeyCode::Char(c) if !c.is_control() => {
                    let max = if p == PromptFor::GoTo { 2 } else { 31 };
                    if s.chars().count() < max && (p != PromptFor::GoTo || c.is_ascii_digit()) && !matches!(c, '/' | '\\' | ':') {
                        s.push(c);
                    }
                    self.mode = Mode::Prompt(p, s);
                }
                _ => {}
            },
        }
    }

    fn room_key(&mut self, code: KeyCode, shift: bool, ctrl: bool) {
        let step = if shift { 8 } else { 1 };
        match code {
            KeyCode::Left if self.sel.is_some() => self.bump(-step, 0),
            KeyCode::Right if self.sel.is_some() => self.bump(step, 0),
            KeyCode::Up if self.sel.is_some() => self.bump(0, -step),
            KeyCode::Down if self.sel.is_some() => self.bump(0, step),
            KeyCode::Char('[') => self.stretch(-4, 0),
            KeyCode::Char(']') => self.stretch(4, 0),
            KeyCode::Char('{') => self.stretch(0, -4),
            KeyCode::Char('}') => self.stretch(0, 4),
            KeyCode::Tab => self.select_step(1),
            KeyCode::BackTab => self.select_step(-1),
            KeyCode::Enter | KeyCode::Char('e' | 'E') if self.sel.is_some() => self.object_form(),
            KeyCode::Delete | KeyCode::Backspace | KeyCode::Char('x' | 'X') if self.sel.is_some() => self.cut(true),
            KeyCode::Char('c' | 'C') if self.sel.is_some() => self.cut(false),
            KeyCode::Char('v' | 'V') => self.paste(),
            KeyCode::Char('a' | 'A') | KeyCode::Insert => self.mode = Mode::Palette(0),
            KeyCode::Esc if self.sel.is_some() => self.sel = None,
            KeyCode::PageUp | KeyCode::Char('<' | ',') => self.go(self.room - 1),
            KeyCode::PageDown | KeyCode::Char('>' | '.') => self.go(self.room + 1),
            KeyCode::Char('n' | 'N') => self.new_room(),
            KeyCode::Char('d' | 'D') => self.mode = Mode::Ask(Ask::DeleteRoom),
            KeyCode::Char('r' | 'R') => self.room_form(),
            KeyCode::Char('h' | 'H') => self.house_form(),
            KeyCode::Char('g' | 'G') => self.mode = Mode::Prompt(PromptFor::GoTo, String::new()),
            KeyCode::Char('t' | 'T') | KeyCode::F(5) => self.want = Some(Want::Try(self.room)),
            KeyCode::Char('s') if ctrl => {
                self.save();
            }
            KeyCode::Char('s') => {
                self.save();
            }
            KeyCode::Char('S') => self.mode = Mode::Prompt(PromptFor::SaveAs, self.default_name()),
            KeyCode::Char('q' | 'Q') | KeyCode::Esc => {
                if self.dirty {
                    self.mode = Mode::Ask(Ask::Quit);
                } else {
                    self.want = Some(Want::Quit);
                }
            }
            _ => {}
        }
    }

    // -----------------------------------------------------------------
    // the mouse, in Mac pixels of the room

    pub fn mouse_down(&mut self, x: i32, y: i32) {
        if !matches!(self.mode, Mode::Room) {
            return;
        }
        self.spot = (x, y);
        // the topmost (last drawn) object under the pointer; a terminal cell
        // is several Mac pixels, so a thin shelf or table counts from a
        // little way off
        let under = |slack_x: i32, slack_y: i32| {
            self.objects().iter().rposition(|o| {
                let b = o.bound.inset_by(-slack_x, -slack_y);
                x >= b.left && x < b.right && y >= b.top && y < b.bottom
            })
        };
        let hit = under(0, 0).or_else(|| under(3, 6));
        self.sel = hit;
        self.drag = hit.map(|_| (x, y));
        log::debug!("editor click {x},{y} selects {hit:?}");
    }

    pub fn mouse_drag(&mut self, x: i32, y: i32) {
        if let Some((px, py)) = self.drag
            && (x, y) != (px, py)
        {
            self.bump(x - px, y - py);
            self.drag = Some((x, y));
        }
    }

    pub fn mouse_up(&mut self) {
        self.drag = None;
    }

    // -----------------------------------------------------------------
    // rooms

    fn go(&mut self, room: i32) {
        if !(1..=self.house.n_rooms).contains(&room) {
            return;
        }
        self.room = room;
        self.sel = None;
        log::info!("editor room {room}");
    }

    /// InsertNewRoom: a blank room after this one.
    fn new_room(&mut self) {
        if self.house.n_rooms >= MAX_ROOMS as i32 {
            self.say("A house has 40 rooms at most.");
            return;
        }
        let n = self.house.n_rooms as usize;
        let at = self.room as usize + 1;
        for i in (at..=n).rev() {
            self.house.rooms[i + 1] = self.house.rooms[i].clone();
        }
        self.house.rooms[at] = flush_room(at as i32);
        self.house.n_rooms += 1;
        self.dirty = true;
        self.go(at as i32);
        log::info!("editor new room {at}");
    }

    /// DeleteRoom: the rooms after it move down; one room always stays.
    fn delete_room(&mut self) {
        let n = self.house.n_rooms as usize;
        if n <= 1 {
            self.house.rooms[1] = flush_room(1);
        } else {
            for i in self.room as usize..n {
                self.house.rooms[i] = self.house.rooms[i + 1].clone();
            }
            self.house.rooms[n] = Room::default();
            self.house.n_rooms -= 1;
        }
        self.dirty = true;
        log::info!("editor delete room {}", self.room);
        let r = self.room.min(self.house.n_rooms).max(1);
        self.room = 0;
        self.go(r);
    }

    // -----------------------------------------------------------------
    // objects

    fn select_step(&mut self, d: i32) {
        let n = self.objects().len() as i32;
        if n == 0 {
            self.sel = None;
            return;
        }
        let i = match self.sel {
            None if d > 0 => 0,
            None => n - 1,
            Some(i) => (i as i32 + d).rem_euclid(n),
        };
        self.sel = Some(i as usize);
    }

    /// DragOffPalette, then SetUpFields: the object at the spot last
    /// clicked, sized and set as the Room Editor does.
    fn add(&mut self, kind: i32) {
        let room = self.room;
        if self.objects().len() >= MAX_OBJECTS {
            self.say("A room has 16 objects at most.");
            return;
        }
        if matches!(kind, TOASTR | WINDOW | MIRROR) && self.objects().iter().any(|o| o.kind == kind) {
            self.say(format!("A room has one {} at most.", kind_name(kind).to_lowercase()));
            return;
        }
        let (h, v) = self.spot;
        let at = |r: Rect, x: i32, y: i32| r.at(x, y);
        let src = src_size(kind);
        let bound = match kind {
            TABLE => Rect::new(h - 50, v - 5, h + 50, v + 4),
            SHELF => Rect::new(h - 50, v - 4, h + 50, v + 3),
            CABNET => Rect::new(h - 50, v - 30, h + 50, v + 30),
            EXT_RCT | OBS_RCT | BNS_RCT => Rect::new(h - 32, v - 16, h + 32, v + 16),
            MIRROR => Rect::new(h - 32, v - 64, h + 32, v + 64),
            WINDOW => Rect::new(h - 50, v - 60, h + 50, v + 60),
            FLR_VNT => at(src, h - src.width() / 2, K_FLOOR_VERT),
            CEL_VNT | CEL_DCT => at(src, h - src.width() / 2, K_CEILING_VERT),
            UP_STAR | DN_STAR => at(src, h - src.width() / 2, STAIR_VERT),
            _ => at(src, h - src.width() / 2, v - src.height() / 2),
        };
        let mut o = Object { kind, bound, amount: 0, extra: 0, is_on: false };
        set_up_fields(&mut o, room);
        error_check(&mut o, room);
        let r = self.the_room_mut();
        let n = r.n_objects.clamp(0, 15) as usize;
        r.objects[n] = o;
        r.n_objects = n as i32 + 1;
        self.sel = Some(n);
        self.sort();
        log::info!("editor add {} at {},{}", kind_name(kind), bound.left, bound.top);
    }

    /// Cut (or Clear) and Copy.
    fn cut(&mut self, remove: bool) {
        let Some(i) = self.sel else { return };
        let Some(o) = self.objects().get(i).copied() else { return };
        self.clip = Some(o);
        if remove {
            let r = self.the_room_mut();
            r.objects[i].kind = NUL_OBJ;
            self.sel = None;
            self.sort();
            log::info!("editor cut {}", kind_name(o.kind));
        } else {
            self.say(format!("{} copied.", kind_name(o.kind)));
        }
    }

    fn paste(&mut self) {
        let Some(mut o) = self.clip else {
            self.say("Nothing to paste.");
            return;
        };
        if self.objects().len() >= MAX_OBJECTS {
            self.say("A room has 16 objects at most.");
            return;
        }
        if matches!(o.kind, TOASTR | WINDOW | MIRROR) && self.objects().iter().any(|x| x.kind == o.kind) {
            self.say(format!("A room has one {} at most.", kind_name(o.kind).to_lowercase()));
            return;
        }
        // into the same room, a little apart from the original
        if self.objects().iter().any(|x| x.bound == o.bound) {
            let (dx, dy) = if is_pinned(o.kind) { (16, 0) } else { (16, 16) };
            o.bound.offset(dx, dy);
            shift_amount(&mut o, dx, dy);
        }
        let room = self.room;
        error_check(&mut o, room);
        let r = self.the_room_mut();
        let n = r.n_objects.clamp(0, 15) as usize;
        r.objects[n] = o;
        r.n_objects = n as i32 + 1;
        self.sel = Some(n);
        self.sort();
        log::info!("editor paste {}", kind_name(o.kind));
    }

    /// BumpAPixel: move the selected object; vents keep to the floor or
    /// ceiling, stairs to their line, and an air column, a fan's reach or a
    /// spill moves with what makes it.
    fn bump(&mut self, dx: i32, dy: i32) {
        let Some(i) = self.sel else { return };
        let room = self.room;
        let mut o = self.objects()[i];
        let dy = if is_pinned(o.kind) { 0 } else { dy };
        o.bound.offset(dx, dy);
        shift_amount(&mut o, dx, dy);
        if error_check(&mut o, room) {
            log::debug!("editor bump kept in bounds");
        }
        self.the_room_mut().objects[i] = o;
    }

    /// DragHandle by keys: a table or shelf wider, a box wider or taller, an
    /// air column, a fan's reach, a travel or a spill longer.
    fn stretch(&mut self, dx: i32, dy: i32) {
        let Some(i) = self.sel else { return };
        let room = self.room;
        let mut o = self.objects()[i];
        match o.kind {
            TABLE | SHELF => o.bound.right = (o.bound.right + dx).clamp(o.bound.left + 64, 512),
            CABNET | EXT_RCT | OBS_RCT | BNS_RCT | WINDOW | MIRROR => {
                o.bound.right = (o.bound.right + dx).clamp(o.bound.left + 32, 512);
                o.bound.bottom = (o.bound.bottom + dy).clamp(o.bound.top + 32, 342);
            }
            // longer upward: the column's top higher
            FLR_VNT | CANDLE | TOASTR | BALL | FSH_BWL => o.amount = (o.amount - dy - dx).clamp(K_CEILING_VERT + 20, o.bound.top - 20),
            CEL_VNT | CEL_DCT | DRIP => o.amount = (o.amount + dy + dx).clamp(o.bound.bottom + 20, K_FLOOR_VERT),
            LFT_FAN => o.amount = (o.amount - dx - dy).clamp(0, o.bound.left - 20),
            RIT_FAN | GREASE => o.amount = (o.amount + dx + dy).clamp(o.bound.right + 20, 512),
            _ => return,
        }
        error_check(&mut o, room);
        self.the_room_mut().objects[i] = o;
    }

    /// SortObjects: paintings, mirrors and windows after the rest (the game
    /// skips what follows them), empty slots cleared. The selection follows
    /// its object.
    fn sort(&mut self) {
        let sel = self.sel;
        let r = &mut self.house.rooms[self.room as usize];
        let all: Vec<(usize, Object)> = r.objects.iter().copied().enumerate().filter(|(_, o)| o.kind != NUL_OBJ).collect();
        let late = |k: i32| matches!(k, PAINTG | MIRROR | WINDOW);
        let order: Vec<(usize, Object)> = all.iter().filter(|(_, o)| !late(o.kind)).chain(all.iter().filter(|(_, o)| late(o.kind))).copied().collect();
        let mut new_sel = None;
        for (slot, (was, o)) in order.iter().enumerate() {
            r.objects[slot] = *o;
            if Some(*was) == sel {
                new_sel = Some(slot);
            }
        }
        for slot in order.len()..MAX_OBJECTS {
            r.objects[slot] = Object { kind: NUL_OBJ, bound: Rect::NULL, amount: 0, extra: 0, is_on: false };
        }
        r.n_objects = order.len() as i32;
        self.sel = new_sel;
        self.dirty = true;
    }

    // -----------------------------------------------------------------
    // forms

    /// DoObjectInfo's fields for the selected object.
    fn object_form(&mut self) {
        let Some(i) = self.sel else { return };
        let o = self.objects()[i];
        let b = o.bound;
        let num = |label, v, min, max| Field { label, val: Val::Num { v, min, max } };
        let mut f = vec![num("Left", b.left, -100, 512)];
        if !is_pinned(o.kind) {
            f.push(num("Top", b.top, -100, 342));
        }
        match o.kind {
            TABLE | SHELF => f.push(num("Width", b.width(), 64, 512)),
            CABNET | EXT_RCT | OBS_RCT | BNS_RCT | WINDOW | MIRROR => {
                f.push(num("Width", b.width(), 32, 512));
                f.push(num("Height", b.height(), 32, 342));
            }
            CEL_DCT => f.push(num("Room # link", o.extra, 1, 80)),
            DRIP | TOASTR | FSH_BWL => f.push(num("Delay (1/60 s)", o.extra, 0, 600)),
            _ => {}
        }
        match o.kind {
            EXT_RCT | UP_STAR | DN_STAR => f.push(num("Room # connected to", o.amount, 1, 80)),
            FLR_VNT | CANDLE => f.push(num("Length of air column", b.top - o.amount, 0, 342)),
            CEL_VNT | CEL_DCT => f.push(num("Length of air column", o.amount - b.bottom, 0, 342)),
            LFT_FAN => f.push(num("Length of air column", b.left - o.amount, 0, 512)),
            RIT_FAN => f.push(num("Length of air column", o.amount - b.right, 0, 512)),
            TOASTR | BALL | FSH_BWL => f.push(num("Length of travel", b.top - o.amount, 0, 342)),
            DRIP => f.push(num("Length of travel", o.amount - b.bottom, 0, 342)),
            OUTLET | TEA_KTL => f.push(num("Delay (1/60 s)", o.amount, 0, 600)),
            CLOCK | PAPER | BNS_RCT => f.push(num("Points awarded", o.amount, 0, 10000)),
            RBR_BND | BATTRY => f.push(num("Quantity", o.amount, 0, 100)),
            PWR_SWT => f.push(num("Object # linked to", o.amount, 0, 16)),
            GREASE => f.push(num("Length of spill", o.amount - b.right, 0, 512)),
            _ => {}
        }
        let on_off = match o.kind {
            LFT_FAN | RIT_FAN | SHREDR => Some(vec!["Off", "On"]),
            CEL_DCT => Some(vec!["Suction", "Blower"]),
            GREASE => Some(vec!["Spilled", "Up"]),
            WINDOW => Some(vec!["Window Closed", "Window Open"]),
            _ => None,
        };
        if let Some(opts) = on_off {
            f.push(Field { label: "State", val: Val::Choice { i: o.is_on as usize, opts } });
        }
        let title = format!("Object {}: {}", i + 1, kind_name(o.kind));
        self.mode = Mode::Form(Form { title, fields: f, at: 0, what: FormFor::Object, fresh: true });
    }

    /// DoRoomBackInfo and DoRoomCondInfo in one form.
    fn room_form(&mut self) {
        let r = self.the_room().clone();
        let num = |label, v, min, max| Field { label, val: Val::Num { v, min, max } };
        let yes_no = |label, b: bool| Field { label, val: Val::Choice { i: b as usize, opts: vec!["No", "Yes"] } };
        let tiles: String = r.tile_order.iter().map(|t| char::from(b'0' + *t as u8)).collect();
        let enemies = if r.animate_number > 0 { 3 - r.animate_kind.clamp(0, 2) as usize } else { 0 };
        let fields = vec![
            Field { label: "Name", val: Val::Text { s: mac_roman(&r.name), max: 24 } },
            num("Background (200 to 209)", r.back_pict, 200, 209),
            Field { label: "Wall panels (8 of 0-7)", val: Val::Text { s: tiles, max: 8 } },
            yes_no("Open on the left", r.left_open),
            yes_no("Open on the right", r.right_open),
            Field { label: "Condition", val: Val::Choice { i: r.condition.clamp(0, 2) as usize, opts: vec!["Normal", "Air is off", "Lights are out"] } },
            Field { label: "Enemies", val: Val::Choice { i: enemies, opts: vec!["None", "Balloons", "'Copters", "Darts"] } },
            num("How many", r.animate_number, 0, 16),
            num("Delay (1/60 s)", r.animate_delay, 0, 32767),
        ];
        self.mode = Mode::Form(Form { title: format!("Room {}", self.room), fields, at: 0, what: FormFor::Room, fresh: true });
    }

    /// DoHouseInfo: the next and first house of a sequence.
    fn house_form(&mut self) {
        let fields = vec![
            Field { label: "Next house (file name)", val: Val::Text { s: shown_name(&self.house.next_file), max: 31 } },
            Field { label: "First house (file name)", val: Val::Text { s: shown_name(&self.house.first_file), max: 31 } },
        ];
        let title = format!("House {}, {} rooms", mac_roman(&self.name), self.house.n_rooms);
        self.mode = Mode::Form(Form { title, fields, at: 0, what: FormFor::House, fresh: true });
    }

    fn form_key(&mut self, mut f: Form, code: KeyCode) {
        let n = f.fields.len();
        match code {
            KeyCode::Esc => {
                self.mode = Mode::Room;
                return;
            }
            KeyCode::Enter => {
                self.mode = Mode::Room;
                self.apply(&f);
                return;
            }
            KeyCode::Up | KeyCode::BackTab => {
                f.at = (f.at + n - 1) % n;
                f.fresh = true;
            }
            KeyCode::Down | KeyCode::Tab => {
                f.at = (f.at + 1) % n;
                f.fresh = true;
            }
            KeyCode::Left | KeyCode::Right => {
                let d = if code == KeyCode::Left { -1 } else { 1 };
                match &mut f.fields[f.at].val {
                    Val::Num { v, min, max } => *v = (*v + d).clamp(*min, *max),
                    Val::Choice { i, opts } => *i = (*i as i32 + d).rem_euclid(opts.len() as i32) as usize,
                    Val::Text { .. } => {}
                }
                f.fresh = false;
            }
            KeyCode::Backspace => {
                match &mut f.fields[f.at].val {
                    Val::Num { v, .. } => *v /= 10,
                    Val::Text { s, .. } => {
                        s.pop();
                    }
                    Val::Choice { .. } => {}
                }
                f.fresh = false;
            }
            KeyCode::Char(c) => {
                match &mut f.fields[f.at].val {
                    Val::Num { v, max, .. } => {
                        if let Some(d) = c.to_digit(10) {
                            let base = if f.fresh { 0 } else { *v };
                            *v = (base.saturating_mul(10) + d as i32).min(*max);
                        } else if c == '-' {
                            *v = -*v;
                        }
                    }
                    Val::Text { s, max } => {
                        if !c.is_control() && s.chars().count() < *max {
                            s.push(c);
                        }
                    }
                    Val::Choice { i, opts } => {
                        if c == ' ' {
                            *i = (*i + 1) % opts.len();
                        }
                    }
                }
                f.fresh = false;
            }
            _ => {}
        }
        self.mode = Mode::Form(f);
    }

    fn apply(&mut self, f: &Form) {
        let get = |label: &str| f.fields.iter().find(|x| x.label == label).map(|x| x.val.clone());
        let num = |label: &str| match get(label) {
            Some(Val::Num { v, .. }) => Some(v),
            _ => None,
        };
        let text = |label: &str| match get(label) {
            Some(Val::Text { s, .. }) => Some(s),
            _ => None,
        };
        let choice = |label: &str| match get(label) {
            Some(Val::Choice { i, .. }) => Some(i),
            _ => None,
        };
        match f.what {
            FormFor::Object => {
                let Some(i) = self.sel else { return };
                let room = self.room;
                let mut o = self.objects()[i];
                let (w, h) = (o.bound.width(), o.bound.height());
                if let Some(l) = num("Left") {
                    let d = l - o.bound.left;
                    o.bound.offset(d, 0);
                }
                if let Some(t) = num("Top") {
                    let d = t - o.bound.top;
                    o.bound.offset(0, d);
                }
                if let Some(w2) = num("Width") {
                    o.bound.right = o.bound.left + w2;
                } else {
                    o.bound.right = o.bound.left + w;
                }
                if let Some(h2) = num("Height") {
                    o.bound.bottom = o.bound.top + h2;
                } else {
                    o.bound.bottom = o.bound.top + h;
                }
                if let Some(v) = num("Room # link").or(num("Delay (1/60 s)").filter(|_| matches!(o.kind, DRIP | TOASTR | FSH_BWL))) {
                    o.extra = v;
                }
                let b = o.bound;
                if let Some(v) = num("Room # connected to").or(num("Points awarded")).or(num("Quantity")).or(num("Object # linked to")) {
                    o.amount = v;
                }
                if matches!(o.kind, OUTLET | TEA_KTL)
                    && let Some(v) = num("Delay (1/60 s)")
                {
                    o.amount = v;
                }
                if let Some(len) = num("Length of air column").or(num("Length of travel")).or(num("Length of spill")) {
                    o.amount = match o.kind {
                        FLR_VNT | CANDLE | TOASTR | BALL | FSH_BWL => b.top - len,
                        CEL_VNT | CEL_DCT | DRIP => b.bottom + len,
                        LFT_FAN => b.left - len,
                        _ => b.right + len,
                    };
                }
                if let Some(c) = choice("State") {
                    o.is_on = c == 1;
                }
                if error_check(&mut o, room) {
                    self.say("Some values were out of range and were set back, as the Room Editor does.");
                }
                self.the_room_mut().objects[i] = o;
                log::info!("editor object {} set {:?}", i + 1, o);
            }
            FormFor::Room => {
                let r = self.the_room_mut();
                if let Some(s) = text("Name") {
                    r.name = to_mac(&s, 24);
                }
                if let Some(v) = num("Background (200 to 209)") {
                    r.back_pict = v;
                }
                if let Some(s) = text("Wall panels (8 of 0-7)") {
                    for (i, ch) in s.chars().take(8).enumerate() {
                        if let Some(d) = ch.to_digit(8) {
                            r.tile_order[i] = d as i32;
                        }
                    }
                }
                r.left_open = choice("Open on the left") == Some(1);
                r.right_open = choice("Open on the right") == Some(1);
                r.condition = choice("Condition").unwrap_or(0) as i32;
                let enemies = choice("Enemies").unwrap_or(0);
                if enemies == 0 {
                    r.animate_number = 0;
                } else {
                    r.animate_kind = 3 - enemies as i32;
                    r.animate_number = num("How many").unwrap_or(0).clamp(1, 16);
                }
                r.animate_delay = num("Delay (1/60 s)").unwrap_or(0).max(0);
                log::info!("editor room {} set", self.room);
            }
            FormFor::House => {
                self.dirty = true;
                self.house.next_file = to_mac(&text("Next house (file name)").unwrap_or_default(), 32);
                self.house.first_file = to_mac(&text("First house (file name)").unwrap_or_default(), 32);
                log::info!("editor house set next={:?} first={:?}", mac_roman(&self.house.next_file), mac_roman(&self.house.first_file));
            }
        }
    }

    // -----------------------------------------------------------------
    // files

    fn default_name(&self) -> String {
        let n = mac_roman(&self.name);
        if self.path.is_none() { format!("My {n}") } else { n }
    }

    /// DoSave: into the house's own file, or ask for a name first.
    pub fn save(&mut self) -> bool {
        match self.path.clone() {
            Some(p) => self.write(p),
            None => {
                self.mode = Mode::Prompt(PromptFor::SaveAs, self.default_name());
                false
            }
        }
    }

    /// DoSaveAs: a new file in the houses folder, named for the house.
    fn save_as(&mut self, name: &str) -> bool {
        if name.is_empty() {
            self.say("A house needs a name.");
            return false;
        }
        if is_built_in(name) {
            self.say(format!("{name} is one of Glider's own houses; choose another name."));
            return false;
        }
        let dir = match &self.path {
            Some(p) => p.parent().map(PathBuf::from),
            None => my_houses(),
        };
        let Some(dir) = dir else {
            self.say("No folder to save houses in.");
            return false;
        };
        let old = self.name.clone();
        self.name = to_mac(name, 31);
        // a house that began its own sequence keeps doing so
        if !names_a_file(&self.house.first_file) || self.house.first_file == old {
            self.house.first_file = self.name.clone();
        }
        self.lib = Library { dir: Some(dir.clone()) };
        self.write(dir.join(name))
    }

    fn write(&mut self, path: PathBuf) -> bool {
        if !names_a_file(&self.house.first_file) {
            self.house.first_file = self.name.clone();
        }
        // GetDateTime, negated as an unlocked house's is
        self.house.time_stamp = mac_now().wrapping_neg();
        let bytes = self.house.to_bytes();
        let tmp = path.with_extension("tmp");
        let r = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| std::fs::write(&tmp, &bytes)).and_then(|_| std::fs::rename(&tmp, &path));
        match r {
            Ok(()) => {
                log::info!("editor saved {} ({} rooms)", path.display(), self.house.n_rooms);
                self.house.raw = bytes;
                self.path = Some(path);
                self.dirty = false;
                self.say(format!("Saved {}.", mac_roman(&self.name)));
                true
            }
            Err(e) => {
                log::warn!("editor save failed: {e}");
                self.say(format!("Not saved: {e}"));
                false
            }
        }
    }
}

/// FlushRoom: a blank room, "Room # n", on background 200.
fn flush_room(n: i32) -> Room {
    let mut r = Room { name: format!("Room # {n}").into_bytes(), back_pict: 200, ..Room::default() };
    for o in &mut r.objects {
        *o = Object { kind: NUL_OBJ, bound: Rect::NULL, amount: 0, extra: 0, is_on: false };
    }
    r
}

/// Vents and ducts keep to the floor or ceiling, stairs to their line.
fn is_pinned(kind: i32) -> bool {
    matches!(kind, FLR_VNT | CEL_VNT | CEL_DCT | UP_STAR | DN_STAR)
}

/// What BumpAPixel moves with an object: its air column, reach or travel.
fn shift_amount(o: &mut Object, dx: i32, dy: i32) {
    match o.kind {
        CANDLE | TOASTR | BALL | FSH_BWL | TEA_KTL => {
            if o.kind != TEA_KTL {
                o.amount = (o.amount + dy).max(K_CEILING_VERT + 20);
            }
        }
        LFT_FAN => o.amount = (o.amount + dx).max(0),
        RIT_FAN | GREASE => o.amount = (o.amount + dx).min(512),
        _ => {}
    }
}

/// Where the handle of an object with a reach sits.
fn handle_point(o: &Object) -> Option<(i32, i32)> {
    let b = o.bound;
    let mid_x = (b.left + b.right) / 2;
    let mid_y = (b.top + b.bottom) / 2;
    match o.kind {
        FLR_VNT | CANDLE | TOASTR | BALL | FSH_BWL | CEL_VNT | CEL_DCT | DRIP => Some((mid_x, o.amount)),
        LFT_FAN | RIT_FAN | GREASE => Some((o.amount, mid_y)),
        _ => None,
    }
}

/// An object's values in words, for the status line.
fn describe(o: &Object) -> String {
    let b = o.bound;
    let state = |on: &str, off: &str| if o.is_on { on.to_string() } else { off.to_string() };
    match o.kind {
        EXT_RCT | UP_STAR | DN_STAR => format!("to room {}", o.amount),
        FLR_VNT | CANDLE => format!("air {}", b.top - o.amount),
        CEL_VNT => format!("air {}", o.amount - b.bottom),
        CEL_DCT => format!("air {}, {} to room {}", o.amount - b.bottom, state("blower", "suction"), o.extra),
        LFT_FAN => format!("air {}, {}", b.left - o.amount, state("on", "off")),
        RIT_FAN => format!("air {}, {}", o.amount - b.right, state("on", "off")),
        TOASTR | BALL | FSH_BWL => format!("travel {}, delay {}", b.top - o.amount, o.extra),
        DRIP => format!("travel {}, delay {}", o.amount - b.bottom, o.extra),
        OUTLET | TEA_KTL => format!("delay {}", o.amount),
        CLOCK | PAPER | BNS_RCT => format!("{} points", o.amount),
        RBR_BND | BATTRY => format!("{} of them", o.amount),
        PWR_SWT => format!("switches object {}", o.amount),
        GREASE => format!("spill {}, {}", o.amount - b.right, state("up", "spilled")),
        SHREDR => state("on", "off"),
        WINDOW => state("open", "closed"),
        _ => String::new(),
    }
}

/// An object's size as its art (or the stairs' pictures) gives it.
fn src_size(kind: i32) -> Rect {
    match kind {
        UP_STAR | DN_STAR => Rect::new(0, 0, 161, 254),
        _ => {
            let s = draw::src_rect(kind);
            if s.empty() { Rect::new(0, 0, 32, 32) } else { s.at(0, 0) }
        }
    }
}

/// SetUpFields: a new object's amount, extra and state.
fn set_up_fields(o: &mut Object, room: i32) {
    let b = o.bound;
    o.amount = match o.kind {
        FLR_VNT | BALL | TOASTR | FSH_BWL => K_CEILING_VERT + 20,
        EXT_RCT | UP_STAR | DN_STAR => room,
        CEL_VNT | CEL_DCT | DRIP => K_FLOOR_VERT - 20,
        CANDLE => (b.top - 100).max(K_CEILING_VERT + 50),
        LFT_FAN => (b.left - 100).max(0),
        RIT_FAN | GREASE => (b.right + 100).min(512),
        CLOCK | PAPER | BNS_RCT => 1000,
        RBR_BND => 10,
        BATTRY => 40,
        OUTLET | TEA_KTL => 120,
        _ => 0,
    };
    o.is_on = matches!(o.kind, CEL_DCT | LFT_FAN | RIT_FAN | GREASE | SHREDR);
    o.extra = match o.kind {
        CEL_DCT => room,
        DRIP | TOASTR | FSH_BWL => 120,
        _ => 0,
    };
}

/// ErrorCheckObject: an object kept inside the room and its values inside
/// their ranges. True when something had to be set back.
pub fn error_check(o: &mut Object, room: i32) -> bool {
    let mut bad = false;
    // tables and shelves keep their width when pushed back in; the boxes
    // are cut; everything else keeps its size
    let fixed = matches!(o.kind, CABNET | EXT_RCT | OBS_RCT | BNS_RCT | WINDOW | MIRROR);
    let table = matches!(o.kind, TABLE | SHELF);
    let shift = |is: &mut i32, other: &mut i32, should: i32, up_down: bool| {
        if table {
            if up_down {
                *other += should - *is;
            }
        } else if !fixed {
            *other += should - *is;
        }
        *is = should;
    };
    let b = &mut o.bound;
    if b.left < 0 {
        shift(&mut b.left, &mut b.right, 0, false);
        bad = true;
    }
    if b.left > 512 - 16 {
        shift(&mut b.left, &mut b.right, 512 - 16, false);
        bad = true;
    }
    if b.right > 512 {
        shift(&mut b.right, &mut b.left, 512, false);
        bad = true;
    }
    if b.right < 16 {
        shift(&mut b.right, &mut b.left, 16, false);
        bad = true;
    }
    if b.top < 0 {
        shift(&mut b.top, &mut b.bottom, 0, true);
        bad = true;
    }
    if b.top > 342 - 16 {
        shift(&mut b.top, &mut b.bottom, 342 - 16, true);
        bad = true;
    }
    if b.bottom > 342 {
        shift(&mut b.bottom, &mut b.top, 342, true);
        bad = true;
    }
    if b.bottom < 16 {
        shift(&mut b.bottom, &mut b.top, 16, true);
        bad = true;
    }
    let b = o.bound;
    let mut set = |v: &mut i32, ok: bool, to: i32| {
        if !ok {
            *v = to;
            bad = true;
        }
    };
    let a = o.amount;
    match o.kind {
        EXT_RCT | UP_STAR | DN_STAR => set(&mut o.amount, (1..=80).contains(&a), room),
        PWR_SWT => set(&mut o.amount, (0..=16).contains(&a), 0),
        FLR_VNT | CANDLE | TOASTR | BALL | FSH_BWL => set(&mut o.amount, a >= K_CEILING_VERT + 10 && a <= b.top, K_CEILING_VERT + 10),
        CEL_VNT | CEL_DCT | DRIP => set(&mut o.amount, a >= b.bottom && a <= K_FLOOR_VERT, K_FLOOR_VERT),
        LFT_FAN => set(&mut o.amount, a >= 0 && a <= b.left, 0),
        RIT_FAN | GREASE => set(&mut o.amount, a >= b.right && a <= 512, 512),
        CLOCK | PAPER | BNS_RCT => set(&mut o.amount, (0..=10000).contains(&a), 1000),
        BATTRY | RBR_BND => set(&mut o.amount, (0..=100).contains(&a), 20),
        OUTLET | TEA_KTL => set(&mut o.amount, (0..=600).contains(&a), 30),
        _ => {}
    }
    let x = o.extra;
    match o.kind {
        CEL_DCT => set(&mut o.extra, (1..=80).contains(&x), room),
        DRIP | FSH_BWL => set(&mut o.extra, (0..=600).contains(&x), 30),
        _ => {}
    }
    bad
}

fn dotted(c: &mut Canvas, r: Rect, col: [u8; 3]) {
    for x in r.left..r.right {
        if (x / 3) % 2 == 0 {
            c.set(x, r.top, col);
            c.set(x, r.bottom - 1, col);
        }
    }
    for y in r.top..r.bottom {
        if (y / 3) % 2 == 0 {
            c.set(r.left, y, col);
            c.set(r.right - 1, y, col);
        }
    }
}

/// A house name for showing: '' and 'nil' are none.
fn shown_name(n: &[u8]) -> String {
    if names_a_file(n) { mac_roman(n) } else { String::new() }
}

/// UTF-8 to MacRoman, as far as names go (ASCII; anything else a '?').
fn to_mac(s: &str, max: usize) -> Vec<u8> {
    s.chars().take(max).map(|c| if c.is_ascii() && !c.is_ascii_control() { c as u8 } else { b'?' }).collect()
}

/// GetDateTime: seconds since 1904, as a Mac's LongInt.
fn mac_now() -> i32 {
    let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    (unix + 2_082_844_800) as u32 as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(e: &mut Editor, c: KeyCode) {
        e.key(KeyEvent::new(c, KeyModifiers::NONE));
    }

    fn the_house() -> Editor {
        let lib = Library::default();
        let h = lib.load(b"The House").unwrap();
        Editor::new(lib, b"The House".to_vec(), h)
    }

    #[test]
    fn objects_are_added_with_the_room_editors_defaults() {
        let mut e = the_house();
        let n = e.objects().len();
        e.spot = (300, 200);
        e.add(FLR_VNT);
        assert_eq!(e.objects().len(), n + 1);
        let o = e.objects()[e.sel.unwrap()];
        assert_eq!(o.kind, FLR_VNT);
        assert_eq!(o.bound.top, K_FLOOR_VERT);
        assert_eq!(o.amount, K_CEILING_VERT + 20);
        // windows, paintings and mirrors stay at the end
        let kinds: Vec<i32> = e.objects().iter().map(|o| o.kind).collect();
        let first_late = kinds.iter().position(|k| matches!(*k, PAINTG | MIRROR | WINDOW)).unwrap_or(kinds.len());
        assert!(kinds[first_late..].iter().all(|k| matches!(*k, PAINTG | MIRROR | WINDOW)), "{kinds:?}");
    }

    #[test]
    fn a_room_holds_sixteen_and_one_toaster() {
        let mut e = the_house();
        e.add(TOASTR);
        let n = e.objects().len();
        e.add(TOASTR);
        assert_eq!(e.objects().len(), n);
        while e.objects().len() < 16 {
            e.add(BOOKS);
        }
        e.add(BOOKS);
        assert_eq!(e.objects().len(), 16);
    }

    #[test]
    fn moving_a_vent_keeps_it_on_the_floor_and_a_candle_takes_its_flame_along() {
        let mut e = the_house();
        e.spot = (200, 200);
        e.add(FLR_VNT);
        let top = e.objects()[e.sel.unwrap()].bound.top;
        key(&mut e, KeyCode::Up);
        key(&mut e, KeyCode::Right);
        let o = e.objects()[e.sel.unwrap()];
        assert_eq!(o.bound.top, top);
        e.add(CANDLE);
        let before = e.objects()[e.sel.unwrap()];
        e.bump(0, 10);
        let after = e.objects()[e.sel.unwrap()];
        assert_eq!(after.bound.top, before.bound.top + 10);
        assert_eq!(after.amount, before.amount + 10);
    }

    #[test]
    fn the_checks_set_back_what_the_room_editor_would() {
        let mut o = Object { kind: CLOCK, bound: Rect::new(-40, 10, -8, 39), amount: 20000, extra: 0, is_on: false };
        assert!(error_check(&mut o, 3));
        assert_eq!((o.bound.left, o.bound.width()), (0, 32));
        assert_eq!(o.amount, 1000);
        let mut o = Object { kind: EXT_RCT, bound: Rect::new(10, 10, 50, 50), amount: 0, extra: 0, is_on: false };
        assert!(error_check(&mut o, 7));
        assert_eq!(o.amount, 7);
    }

    #[test]
    fn forms_change_objects_and_rooms() {
        let mut e = the_house();
        e.spot = (250, 150);
        e.add(BATTRY);
        key(&mut e, KeyCode::Enter);
        // Left, Top, Quantity: to Quantity and type 55
        key(&mut e, KeyCode::Down);
        key(&mut e, KeyCode::Down);
        key(&mut e, KeyCode::Char('5'));
        key(&mut e, KeyCode::Char('5'));
        key(&mut e, KeyCode::Enter);
        assert_eq!(e.objects()[e.sel.unwrap()].amount, 55);
        e.sel = None;
        key(&mut e, KeyCode::Char('r'));
        for _ in 0..5 {
            key(&mut e, KeyCode::Down);
        }
        key(&mut e, KeyCode::Right); // Condition: Air is off
        key(&mut e, KeyCode::Down);
        key(&mut e, KeyCode::Right); // Enemies: Balloons
        key(&mut e, KeyCode::Enter);
        let r = e.the_room();
        assert_eq!(r.condition, 1);
        assert_eq!(r.animate_kind, 2);
        assert!(r.animate_number >= 1);
    }

    #[test]
    fn rooms_are_inserted_and_deleted() {
        let mut e = the_house();
        e.house.n_rooms = 10;
        e.add(BOOKS);
        assert_eq!(e.room, 1);
        e.new_room();
        e.delete_room();
        e.go(1);
        let n = e.house.n_rooms;
        let second = e.house.rooms[2].name.clone();
        e.new_room();
        assert_eq!(e.house.n_rooms, n + 1);
        assert_eq!(e.room, 2);
        assert_eq!(e.house.rooms[2].name, b"Room # 2");
        assert_eq!(e.house.rooms[3].name, second);
        e.delete_room();
        assert_eq!(e.house.n_rooms, n);
        assert_eq!(e.house.rooms[2].name, second);
    }

    #[test]
    fn a_saved_house_reads_back_and_plays() {
        let dir = std::env::temp_dir().join(format!("glider-editor-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut e = Editor::new_house();
        e.path = None;
        e.spot = (100, 200);
        e.add(FLR_VNT);
        e.add(CLOCK);
        e.house.rooms[1].right_open = true;
        e.new_room();
        e.add(TABLE);
        e.lib = Library { dir: Some(dir.clone()) };
        e.path = Some(dir.join("Test House"));
        e.name = b"Test House".to_vec();
        assert!(e.save());
        let back = std::fs::read(dir.join("Test House")).unwrap();
        let h = House::parse(&back).unwrap();
        assert_eq!(h.n_rooms, 2);
        assert_eq!(h.rooms[1].n_objects, 2);
        assert_eq!(h.rooms[2].objects[0].kind, TABLE);
        assert_eq!(h.first_file, b"Test House");
        assert!(h.time_stamp > 0, "an unlocked house's stamp");
        let (lib, name, house) = Library::open(&dir.join("Test House")).unwrap();
        let mut g = Game::new(lib, &name, house, Method::HoldKey, 1);
        g.start(false);
        for _ in 0..300 {
            g.step(Controls::default());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
