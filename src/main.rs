mod assets;
mod audio;
mod draw;
mod editor;
mod fx;
mod game;
mod gfx;
mod house;
mod idle;
mod input;
mod mac;
mod save;
mod savegame;
#[cfg(test)]
mod tests;
mod view;

use assets::Assets;
use draw::Look;
use audio::Audio;
use fx::Show;
use game::{Controls, Fx, Game, Method};
use gfx::Canvas;
use house::{House, Library, names_a_file};
use input::{Cmd, Input};
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{
    self, DisableFocusChange, DisableMouseCapture, EnableFocusChange, EnableMouseCapture, Event, KeyboardEnhancementFlags, MouseButton,
    MouseEventKind, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::supports_keyboard_enhancement;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use save::{Score, Scores, Settings};
use std::io;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// The Mac's tick.
const TICK: Duration = Duration::from_micros(16_667);
const SNAPSHOT_EVERY: Duration = Duration::from_millis(500);

const HELP: &str = "glider: Glider 4.0 (John Calhoun, 1991) in the terminal

Fly a paper glider through the rooms of a house. Floor vents lift you,
everything else is in the way.

usage: glider [options] [HOUSE]

  HOUSE           a built-in house by name (\"Mad House\") or a Glider 4
                  house file on disk; its next files are looked for beside it.
                  A Glider 4 saved game here flies on from where it was saved
  --houses        list the built-in houses
  --edit          open HOUSE (or the last house played) in the Room Editor
  --new-house     start a new house in the Room Editor
  --mute          no sound
  --watch         no controls: for houses that play themselves
                  (Hands-off House)
  --silhouette    the silhouette view (Braille shapes, box-drawn furniture)
  --original      Calhoun's art in half blocks
  --bw            Calhoun's black-and-white art, as on a Mac without colour
  --air           air is visible: the currents of vents, candles and fans
                  drawn as Glider draws them (C switches)
  --version       print the version

Keys: left and right (arrows, or , and .) fly; Up or Enter burns battery;
Space or Down fires a rubber band. Or steer with the mouse: left or right
of the room's middle, the button boosts; R switches to relative mouse
(the glider goes the way the mouse moves), as Glider's Controls menu had. Tab pauses, M sound, B music,
Q ends the game. V switches between the three views (silhouette,
Calhoun's colour art, his black and white). S on the pause screen
saves the game; G on the title screen goes on with it (a saved game does
not go on the high scores, as in Glider). E on the title screen opens the
Room Editor, for building houses (its keys are shown under the room).
Houses saved there are kept in the data folder's houses/ and are listed
with Glider's own.

Logging: RUST_LOG=debug glider 2>glider.log";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Screen {
    Title,
    Houses,
    Help(usize),
    Playing,
    Name,
    Scores,
    /// The Room Editor.
    Editor,
}

struct App {
    a: Assets,
    /// The other art (colour or black and white), kept once loaded.
    a_alt: Option<Assets>,
    audio: Audio,
    input: Input,
    settings: Settings,
    scores: Scores,
    screen: Screen,
    lib: Library,
    house_name: Vec<u8>,
    house: House,
    game: Option<Game>,
    room_pic: Canvas,
    look: Look,
    shown: Canvas,
    shows: Vec<Show>,
    paused: bool,
    watch: bool,
    ozma: usize,
    sel: usize,
    houses: Vec<String>,
    name: String,
    last_score: Option<Score>,
    placed: view::Placed,
    aspect: f32,
    quit: bool,
    seed: u32,
    ticks: u64,
    /// Where this game is saved: the file it came from, else the house's slot.
    game_file: Option<PathBuf>,
    /// A line for the status bar, until the tick given.
    note: Option<(String, u64)>,
    /// The title screen's messages and gliders.
    idle: idle::Idle,
    /// The Room Editor, while open.
    editor: Option<editor::Editor>,
    /// The game is the Room Editor's Try It: back to the editor when it ends.
    trying: bool,
}

fn seed_now() -> u32 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as u32 ^ d.subsec_nanos()).unwrap_or(1)
}

impl App {
    fn method(&self) -> Method {
        // watching, nothing is held: no thrust, as a self-playing house needs
        // (tap control would keep the glider flying where it faces)
        if self.input.exact || self.watch { Method::HoldKey } else { Method::DropKey }
    }

    fn house_label(&self) -> String {
        mac::mac_roman(&self.house_name)
    }

    fn say(&mut self, s: impl Into<String>) {
        let s = s.into();
        log::info!("note {s:?}");
        self.note = Some((s, self.ticks + 240));
    }

    /// The slot for the house on the title screen.
    fn slot(&self) -> Option<PathBuf> {
        savegame::slot(&self.house_label())
    }

    /// Save Game, from the pause screen. A game once saved no longer goes on
    /// the high scores, as in Glider.
    fn save_game(&mut self) {
        let Some(g) = &mut self.game else { return };
        if !g.playing {
            return;
        }
        let path = self.game_file.clone().or_else(|| savegame::slot(&mac::mac_roman(&g.first_house)));
        let Some(path) = path else {
            self.say("No folder to save in.");
            return;
        };
        let s = g.to_saved(self.lib.dir.clone());
        match s.write(&path) {
            Ok(()) => {
                g.refuse_high = true;
                log::info!("game saved to {} room={} score={}", path.display(), s.room_at, s.room_score + s.supp_score);
                self.game_file = Some(path);
                self.say("Game saved. (A saved game does not go on the high scores.)");
            }
            Err(e) => {
                log::warn!("save failed: {e}");
                self.say(format!("Not saved: {e}"));
            }
        }
    }

    /// Open a saved game and fly on from it.
    fn resume_game(&mut self, path: &std::path::Path) {
        let s = match savegame::SavedGame::read(path) {
            Ok(s) => s,
            Err(e) => {
                self.say(e);
                return;
            }
        };
        // the house: beside the saved game's house folder, else where the
        // current house comes from, else built in
        let lib = match &s.house_dir {
            Some(d) if d.is_dir() => Library { dir: Some(d.clone()) },
            _ => self.lib.clone(),
        };
        let mut g = Game::new(lib.clone(), &s.which_house, self.house.clone(), self.method(), seed_now());
        g.air_visible = self.settings.air;
        match g.restore(&s) {
            Ok(warn) => {
                log::info!("game restored from {} house={:?} room={}", path.display(), mac::mac_roman(&s.which_house), s.room_at);
                if let Some(first) = lib.load(&s.first_house) {
                    self.house = first;
                    self.house_name = s.first_house.clone();
                }
                self.lib = lib;
                self.ozma = 0;
                self.input.clear();
                self.paused = false;
                self.screen = Screen::Playing;
                self.game = Some(g);
                self.game_file = Some(path.to_path_buf());
                self.after_step();
                if let Some(w) = warn {
                    self.say(format!("Careful: {w}."));
                }
            }
            Err(e) => self.say(format!("Cannot restore: {e}.")),
        }
    }

    /// The Room Editor on a house (`None`: a new one).
    fn open_editor(&mut self, which: Option<(Library, Vec<u8>, House)>) {
        let e = match which {
            Some((lib, name, house)) => editor::Editor::new(lib, name, house),
            None => editor::Editor::new_house(),
        };
        self.editor = Some(e);
        self.screen = Screen::Editor;
        self.input.clear();
    }

    /// Raw keys go to the editor while it is open.
    fn editor_key(&mut self, k: ratatui::crossterm::event::KeyEvent) {
        use ratatui::crossterm::event::{KeyCode, KeyEventKind, KeyModifiers};
        if k.kind == KeyEventKind::Release {
            return;
        }
        if k.modifiers.contains(KeyModifiers::CONTROL) && matches!(k.code, KeyCode::Char('c' | 'C')) {
            self.quit = true;
            return;
        }
        let Some(e) = &mut self.editor else { return };
        e.key(k);
        self.editor_wants();
    }

    fn editor_wants(&mut self) {
        let Some(e) = &mut self.editor else { return };
        match e.want.take() {
            Some(editor::Want::Quit) => {
                log::info!("editor closed");
                let saved = e.path.clone().filter(|_| !e.dirty);
                self.editor = None;
                self.screen = Screen::Title;
                self.houses = house::starting_houses();
                // a house just saved is the one to fly
                if let Some(p) = saved
                    && let Some((lib, name, h)) = Library::open(&p)
                    && (!names_a_file(&h.first_file) || h.first_file == name)
                {
                    self.lib = lib;
                    self.house = h;
                    self.house_name = name;
                }
            }
            Some(editor::Want::Try(room)) => {
                let mut g = Game::new(e.lib.clone(), &e.name, e.house.clone(), Method::HoldKey, seed_now());
                g.method = self.method();
                g.air_visible = self.settings.air;
                g.try_room(room);
                log::info!("try room {room}");
                self.trying = true;
                self.input.clear();
                self.paused = false;
                self.screen = Screen::Playing;
                self.game = Some(g);
                self.game_file = None;
                self.after_step();
            }
            None => {}
        }
    }

    fn start_game(&mut self) {
        let mut g = Game::new(self.lib.clone(), &self.house_name, self.house.clone(), self.method(), seed_now());
        g.air_visible = self.settings.air;
        g.start(self.ozma >= 4);
        log::info!("game start house={:?} method={:?} ozma={}", self.house_label(), g.method, self.ozma >= 4);
        self.ozma = 0;
        self.input.clear();
        self.paused = false;
        self.screen = Screen::Playing;
        self.game = Some(g);
        self.game_file = None;
        self.after_step();
    }

    /// Sounds, a new room picture and transitions after the game moved.
    fn after_step(&mut self) {
        let Some(g) = &mut self.game else { return };
        for s in g.sounds.drain(..) {
            self.audio.play(s);
        }
        if g.room_dirty {
            self.room_pic = draw::room_picture(&self.a, g, self.look);
            g.room_dirty = false;
        }
        let fxs: Vec<Fx> = g.fx.drain(..).collect();
        if fxs.is_empty() {
            return;
        }
        let mut still = self.room_pic.clone();
        if self.look != Look::Silhouette {
            draw::headline(&mut still, &self.a, g);
        }
        let score = g.score();
        for f in fxs {
            log::info!("fx {f:?}");
            // a show waiting behind another starts from where that one ends
            let from = self.final_of_last().unwrap_or_else(|| self.shown.clone());
            self.shows.push(Show::new(f, &self.a, from, still.clone(), score, seed_now()));
        }
    }

    /// What the last queued show leaves on the screen.
    fn final_of_last(&self) -> Option<Canvas> {
        let s = self.shows.last()?;
        // scrolls and dissolves end on their new picture; the rest on their own
        Some(match s.kind {
            Fx::TimeBonus(_) => s.canvas.clone(),
            _ => {
                let mut c = self.room_pic.clone();
                if let Some(g) = &self.game
                    && self.look != Look::Silhouette
                {
                    draw::headline(&mut c, &self.a, g);
                }
                c
            }
        })
    }

    fn game_over(&mut self) {
        let Some(g) = self.game.take() else { return };
        if self.trying {
            log::info!("try over, back to the editor");
            self.trying = false;
            self.screen = Screen::Editor;
            self.input.clear();
            return;
        }
        let house = mac::mac_roman(&g.first_house);
        let rooms = g.rooms_passed.max(0);
        let room = mac::mac_roman(&g.room().name);
        log::info!("game over house={house:?} score={} rooms={rooms}", g.score());
        let s = Score { house: house.clone(), score: g.score(), rooms, name: self.settings.name.clone(), room };
        if !self.watch && !g.refuse_high && self.scores.qualifies(&house, s.score) {
            self.name = self.settings.name.clone();
            self.last_score = Some(s);
            self.screen = Screen::Name;
        } else {
            self.last_score = None;
            self.screen = Screen::Scores;
        }
        self.input.clear();
    }

    /// One tick of real time.
    fn tick(&mut self, now: Instant) {
        self.ticks += 1;
        if let Some(show) = self.shows.first_mut() {
            let mut sounds = Vec::new();
            let done = show.tick(&self.a, &mut sounds);
            for s in sounds {
                self.audio.play(s);
            }
            self.shown = show.canvas.clone();
            if done {
                let s = self.shows.remove(0);
                if s.kind == Fx::GameOver {
                    self.shows.clear();
                    self.game_over();
                }
            }
            return;
        }
        if self.screen == Screen::Title && self.ticks.is_multiple_of(2) {
            self.idle.step();
        }
        if self.screen != Screen::Playing || self.paused || self.ticks % 2 != 0 {
            return;
        }
        let c = if self.watch { Controls::default() } else { self.input.controls(now) };
        if let Some(g) = &mut self.game {
            g.step(c);
        }
        self.after_step();
        if let Some(g) = &self.game {
            if self.shows.is_empty() {
                self.shown = draw::scene(&self.a, g, &self.room_pic, self.look);
            }
            if !g.playing && self.shows.is_empty() {
                self.game_over();
            }
        }
    }

    fn snapshot(&self) {
        if let Some(g) = &self.game {
            let gl = &g.glider;
            log::debug!(
                "state screen={:?} paused={} room={} passed={} score={} mortals={} mode={} phase={} dest=({},{},{},{}) vel={} right={} bands={} energy={} ticks={} shows={}",
                self.screen,
                self.paused,
                g.room_at,
                g.rooms_passed,
                g.score(),
                g.mortals,
                gl.mode,
                gl.phase,
                gl.dest.left,
                gl.dest.top,
                gl.dest.right,
                gl.dest.bottom,
                gl.for_vel,
                gl.is_right,
                gl.bands,
                gl.energy,
                g.ticks,
                self.shows.len()
            );
        } else {
            log::debug!("state screen={:?}", self.screen);
        }
    }

    fn handle(&mut self, now: Instant) {
        let cmds: Vec<Cmd> = self.input.cmds.drain(..).collect();
        for c in cmds {
            if c == Cmd::Exit {
                self.quit = true;
                return;
            }
            // typing a name: letters are letters, not the toggles they are elsewhere
            if self.screen == Screen::Name && matches!(c, Cmd::Sound | Cmd::Music | Cmd::View | Cmd::Air | Cmd::MouseMode | Cmd::Help | Cmd::Houses | Cmd::Scores | Cmd::Pause | Cmd::Quit) {
                continue;
            }
            match c {
                Cmd::Sound => {
                    self.audio.sound = !self.audio.sound;
                    self.settings.sound = self.audio.sound;
                    continue;
                }
                Cmd::Music => {
                    self.audio.music = !self.audio.music;
                    self.settings.music = self.audio.music;
                    continue;
                }
                Cmd::View => {
                    self.set_look(self.look.next());
                    continue;
                }
                Cmd::MouseMode => {
                    self.settings.rel_mouse = !self.settings.rel_mouse;
                    log::info!("mouse relative {}", self.settings.rel_mouse);
                    self.say(if self.settings.rel_mouse {
                        "Relative mouse: the glider goes the way the mouse moves."
                    } else {
                        "Absolute mouse: the glider goes toward the pointer's side."
                    });
                    let m = self.mouse_method();
                    if let Some(g) = &self.game
                        && matches!(g.method, Method::AbsMouse | Method::RelMouse)
                    {
                        self.set_method(m);
                    }
                    continue;
                }
                Cmd::Air => {
                    self.settings.air = !self.settings.air;
                    log::info!("air visible {}", self.settings.air);
                    self.say(if self.settings.air { "Air is visible." } else { "Air is invisible." });
                    if let Some(g) = &mut self.game {
                        g.air_visible = self.settings.air;
                    }
                    let look = self.look;
                    self.set_look(look);
                    continue;
                }
                _ => {}
            }
            if let Some(s) = self.shows.first() {
                // the closing and game over listen for a key; the rest run on
                if s.skippable() && matches!(c, Cmd::Any | Cmd::Confirm) {
                    let s = self.shows.remove(0);
                    if s.kind == Fx::GameOver {
                        self.shows.clear();
                        self.game_over();
                    } else if let Some(n) = self.shows.first_mut() {
                        n.canvas = s.canvas;
                    }
                }
                continue;
            }
            match self.screen {
                Screen::Title => match c {
                    Cmd::Confirm => self.start_game(),
                    Cmd::Quit | Cmd::Back => self.quit = true,
                    Cmd::Houses => {
                        self.houses = house::starting_houses();
                        self.sel = self.houses.iter().position(|h| h.as_bytes() == self.house_name).unwrap_or(0);
                        self.screen = Screen::Houses;
                    }
                    Cmd::Help => self.screen = Screen::Help(1),
                    Cmd::Scores => self.screen = Screen::Scores,
                    Cmd::Char(' ') => self.idle.next(),
                    Cmd::Char('e' | 'E') => {
                        let h = self.lib.load(&self.house_name).unwrap_or_else(|| self.house.clone());
                        self.open_editor(Some((self.lib.clone(), self.house_name.clone(), h)));
                    }
                    Cmd::Char('g' | 'G') => match self.slot() {
                        Some(p) if p.is_file() => self.resume_game(&p),
                        _ => self.say("No saved game for this house."),
                    },
                    Cmd::Char(ch) => {
                        // "Ozma" on the title screen: fifty gliders, as in Glider
                        let code = ['O', 'z', 'm', 'a'];
                        self.ozma = if ch == code[self.ozma.min(3)] {
                            self.ozma + 1
                        } else if ch == 'O' {
                            1
                        } else {
                            0
                        };
                        if self.ozma == 4 {
                            log::info!("ozma");
                        }
                    }
                    _ => {}
                },
                Screen::Houses => match c {
                    Cmd::Up => self.sel = self.sel.saturating_sub(1),
                    Cmd::Down => self.sel = (self.sel + 1).min(self.houses.len().saturating_sub(1)),
                    Cmd::Confirm => {
                        let n = self.houses[self.sel].clone();
                        if let Some(h) = Library::default().load(n.as_bytes()) {
                            self.lib = Library::default();
                            self.house = h;
                            self.house_name = n.as_bytes().to_vec();
                            self.settings.house = n.to_string();
                        }
                        self.screen = Screen::Title;
                    }
                    Cmd::Back | Cmd::Quit => self.screen = Screen::Title,
                    Cmd::Char('e' | 'E') => {
                        let n = self.houses[self.sel].clone();
                        let lib = Library::default();
                        if let Some(h) = lib.load(n.as_bytes()) {
                            let lib = match lib.file_of(n.as_bytes()).and_then(|p| p.parent().map(PathBuf::from)) {
                                Some(d) => Library { dir: Some(d) },
                                None => lib,
                            };
                            self.open_editor(Some((lib, n.into_bytes(), h)));
                        }
                    }
                    Cmd::Char('n' | 'N') => self.open_editor(None),
                    _ => {}
                },
                Screen::Help(p) => match c {
                    Cmd::Confirm | Cmd::Char(' ') | Cmd::Down => self.screen = if p >= 7 { Screen::Title } else { Screen::Help(p + 1) },
                    Cmd::Up => self.screen = Screen::Help(p.saturating_sub(1).max(1)),
                    Cmd::Back | Cmd::Quit | Cmd::Help => self.screen = Screen::Title,
                    _ => {}
                },
                Screen::Playing => {
                    if self.paused {
                        match c {
                            Cmd::Pause | Cmd::Back | Cmd::Confirm => {
                                self.paused = false;
                                self.input.clear();
                            }
                            Cmd::Quit => self.end_game(),
                            Cmd::Char('s' | 'S') => self.save_game(),
                            _ => {}
                        }
                    } else {
                        match c {
                            Cmd::Pause | Cmd::Back => {
                                self.paused = true;
                                log::info!("pause");
                            }
                            Cmd::Quit => self.end_game(),
                            Cmd::Steer => self.set_method(self.method()),
                            Cmd::PadSteer => self.set_method(Method::HoldKey),
                            _ => {}
                        }
                    }
                }
                Screen::Name => match c {
                    Cmd::Confirm => {
                        if let Some(mut s) = self.last_score.take() {
                            s.name = if self.name.trim().is_empty() { "Anonymous".into() } else { self.name.trim().to_string() };
                            self.settings.name = s.name.clone();
                            self.scores.add(s.clone());
                            self.last_score = Some(s);
                        }
                        self.screen = Screen::Scores;
                    }
                    Cmd::Backspace => {
                        self.name.pop();
                    }
                    Cmd::Char(ch) if !ch.is_control() && self.name.chars().count() < save::NAME_MAX => self.name.push(ch),
                    Cmd::Back => {
                        self.last_score = None;
                        self.screen = Screen::Scores;
                    }
                    _ => {}
                },
                Screen::Editor => {}
                Screen::Scores => {
                    if matches!(c, Cmd::Any | Cmd::Confirm | Cmd::Back) {
                        self.screen = Screen::Title;
                        self.shown = self.title_picture();
                    }
                }
            }
        }
        if self.screen == Screen::Playing && !self.paused && self.input.mouse_moved && !self.watch {
            self.input.mouse_moved = false;
            self.set_method(self.mouse_method());
        }
        let _ = now;
    }

    fn mouse_method(&self) -> Method {
        if self.settings.rel_mouse { Method::RelMouse } else { Method::AbsMouse }
    }

    fn set_look(&mut self, look: Look) {
        log::info!("view {look:?}");
        // into or out of black and white: the other art
        if (look == Look::Mono) != (self.look == Look::Mono) {
            let other = self.a_alt.take().unwrap_or_else(|| if look == Look::Mono { Assets::load_bw() } else { Assets::load() });
            self.a_alt = Some(std::mem::replace(&mut self.a, other));
        }
        self.look = look;
        self.settings.view = look.name().to_string();
        if let Some(g) = &self.game {
            self.room_pic = draw::room_picture(&self.a, g, look);
            if self.shows.is_empty() {
                self.shown = draw::scene(&self.a, g, &self.room_pic, look);
            }
        }
    }

    /// Everything that moves, for keeping the edge overlay off it.
    fn movers(&self) -> Vec<house::Rect> {
        let Some(g) = &self.game else { return Vec::new() };
        let mut m = vec![g.glider.dest.inset_by(-4, -4), g.glider.dest.offset_by(-32, -32)];
        m.extend(g.animates.iter().filter(|a| !a.unseen).map(|a| a.dest));
        if g.band_borne {
            m.push(g.band.dest);
        }
        m.extend(g.cycles.iter().filter(|c| c.tied_to > 0).map(|c| g.event_rect[c.tied_to].union(&c.whole)));
        m
    }

    /// Picture to cells in the current view.
    fn present(&self, buf: &mut Buffer, c: &Canvas, placed: &view::Placed, edges: bool) {
        match self.look {
            Look::Original => view::draw(buf, c, placed),
            Look::Mono => view::draw(buf, &gfx::mono(c), placed),
            Look::Silhouette => {
                view::draw_braille(buf, c, placed);
                if edges && let Some(g) = &self.game {
                    view::draw_edges(buf, placed, &draw::edges(g), &self.movers());
                }
            }
        }
    }

    fn set_method(&mut self, m: Method) {
        if let Some(g) = &mut self.game
            && g.method != m
        {
            log::info!("control method {m:?}");
            g.method = m;
        }
    }

    /// End Game: you may still get on the high scores.
    fn end_game(&mut self) {
        self.paused = false;
        if let Some(g) = &mut self.game {
            g.playing = false;
            let score = g.score();
            self.shows.push(Show::new(Fx::GameOver, &self.a, self.shown.clone(), Canvas::new(), score, seed_now()));
        }
    }

    fn title_picture(&self) -> Canvas {
        let mut c = Canvas::new();
        c.copy_bits(&self.a.idle, house::Rect::new(0, 0, 512, 342), gfx::WHOLE);
        c
    }

    fn on_mouse(&mut self, kind: MouseEventKind, col: u16, row: u16) {
        if self.screen == Screen::Editor {
            let (Some(x), Some(y)) = (self.placed.room_x(col), self.placed.room_y(row)) else { return };
            if let Some(e) = &mut self.editor {
                match kind {
                    MouseEventKind::Down(MouseButton::Left) if self.placed.contains(col, row) => e.mouse_down(x, y),
                    MouseEventKind::Drag(MouseButton::Left) => e.mouse_drag(x, y),
                    MouseEventKind::Up(MouseButton::Left) => e.mouse_up(),
                    _ => {}
                }
            }
            return;
        }
        let x = if self.placed.contains(col, row) { self.placed.room_x(col) } else { None };
        if matches!(kind, MouseEventKind::Moved | MouseEventKind::Drag(_) | MouseEventKind::Down(_)) && self.placed.tw > 0 {
            self.input.mouse_col(col, gfx::W / self.placed.tw as i32);
        }
        match kind {
            MouseEventKind::Moved | MouseEventKind::Drag(_) => self.input.mouse_move(x),
            MouseEventKind::Down(MouseButton::Left) => {
                self.input.mouse_move(x);
                self.input.mouse_down();
            }
            MouseEventKind::Up(MouseButton::Left) => self.input.mouse_up(),
            _ => {}
        }
    }

    fn draw(&mut self, buf: &mut Buffer, area: Rect) {
        let bg = Style::default().bg(Color::Rgb(0, 0, 0)).fg(Color::Rgb(200, 200, 200));
        buf.set_style(area, bg);
        let text_rows = if area.height > 12 { 1 } else { 0 };
        let pic_area = Rect::new(area.x, area.y, area.width, area.height - text_rows);
        let placed = view::place(pic_area, self.aspect);
        self.placed = placed;
        let dim = Style::default().fg(Color::Rgb(150, 150, 150)).bg(Color::Rgb(0, 0, 0));
        let hi = Style::default().fg(Color::Rgb(255, 210, 90)).bg(Color::Rgb(0, 0, 0)).add_modifier(Modifier::BOLD);
        let status_y = placed.cells.bottom().min(area.bottom().saturating_sub(1));
        match self.screen {
            Screen::Title | Screen::Playing if !self.shows.is_empty() || self.screen == Screen::Playing => {
                self.present(buf, &self.shown, &placed, self.shows.is_empty() && self.game.is_some());
                let labels = match (self.shows.first(), &self.game) {
                    (Some(s), _) => s.label().into_iter().collect(),
                    (None, Some(g)) => draw::labels(g),
                    _ => Vec::new(),
                };
                view::draw_labels(buf, &placed, &labels);
                if text_rows > 0 {
                    let line = if self.paused {
                        "Paused.  Tab or Enter to fly on, S save the game, Q end it, V view, C air".to_string()
                    } else if let Some(g) = &self.game {
                        let gl = &g.glider;
                        let mut s = format!("{}  {}   score {}   gliders {}", mac::mac_roman(&g.room().name), g.rooms_passed.max(0), g.roll_score, (g.mortals - 1).max(0));
                        if gl.bands > 0 {
                            s += &format!("   bands {}", gl.bands);
                        }
                        if gl.energy > 0 {
                            s += &format!("   battery {}", gl.energy);
                        }
                        s += "     Tab pause  V view";
                        s
                    } else {
                        String::new()
                    };
                    put_centred(buf, area, status_y, &line, if self.paused { hi } else { dim });
                }
                if self.paused {
                    let y = placed.cells.y + placed.cells.height / 2;
                    put_centred(buf, area, y, "  P A U S E D  ", hi);
                }
            }
            Screen::Title | Screen::Playing => {
                let idle = self.idle.canvas(&self.a);
                view::draw(buf, &if self.look == Look::Mono { gfx::mono(&idle) } else { idle }, &placed);
                view::draw_labels(buf, &placed, &self.idle.labels(&self.a));
                if text_rows > 0 {
                    let saved = if self.slot().is_some_and(|p| p.is_file()) { "  G saved game" } else { "" };
                    let s = format!(
                        "{}   Enter fly{saved}  L house  E edit  T scores  ? help  V view  M sound {}  B music {}  Q quit",
                        self.house_label(),
                        on_off(self.audio.sound),
                        on_off(self.audio.music)
                    );
                    put_centred(buf, area, status_y, &s, hi);
                }
            }
            Screen::Houses => {
                put_centred(buf, area, area.y + 1, "Choose a house", hi);
                for (i, h) in self.houses.iter().enumerate() {
                    let y = area.y + 3 + i as u16;
                    if y >= area.bottom() {
                        break;
                    }
                    let rooms = Library::default().load(h.as_bytes()).map_or(0, |x| x.n_rooms);
                    let s = format!("{} {:<34} {:>2} rooms", if i == self.sel { ">" } else { " " }, h, rooms);
                    put_centred(buf, area, y, &s, if i == self.sel { hi } else { dim });
                }
                put_centred(buf, area, area.bottom().saturating_sub(1), "Up and Down to choose, Enter to take it, E edit it, N new house, Esc back", dim);
            }
            Screen::Help(p) => {
                let mut c = Canvas::new();
                c.fill(gfx::WHOLE, gfx::WHITE);
                let logo = &self.a.help[0];
                c.copy_bits(logo, house::Rect::new(0, 0, logo.w, logo.h), house::Rect::new(177, 10, 177 + logo.w, 10 + logo.h));
                let page = &self.a.help[p.min(7)];
                c.copy_bits(page, house::Rect::new(0, 0, page.w, page.h), house::Rect::new(4, 100, 4 + page.w, 100 + page.h));
                view::draw(buf, &c, &placed);
                put_centred(buf, area, status_y, &format!("Help page {p} of 7.  Space next, Up back, Esc done"), dim);
            }
            Screen::Name => {
                let score = self.last_score.as_ref().map_or(0, |s| s.score);
                let y = area.y + area.height / 2;
                put_centred(buf, area, y.saturating_sub(2), &format!("A high score for {}: {score}", self.house_label()), hi);
                put_centred(buf, area, y, &format!("Your name: {}_", self.name), hi);
                put_centred(buf, area, y + 2, "Enter to keep it", dim);
            }
            Screen::Editor => {
                let pic_area = Rect::new(area.x, area.y, area.width, area.height.saturating_sub(2));
                let placed = view::place(pic_area, self.aspect);
                self.placed = placed;
                if let Some(e) = &self.editor {
                    let c = e.picture(&self.a, self.look);
                    view::draw(buf, &if self.look == Look::Mono { gfx::mono(&c) } else { c }, &placed);
                    let (line, help) = e.status();
                    let y = placed.cells.bottom().min(area.bottom().saturating_sub(2));
                    put_centred(buf, area, y, &line, hi);
                    put_centred(buf, area, y + 1, &help, dim);
                    if let Some((lines, chosen)) = e.panel() {
                        draw_panel(buf, placed.cells, &lines, chosen);
                    }
                }
            }
            Screen::Scores => {
                let house = self.game.as_ref().map_or_else(|| self.house_label(), |g| mac::mac_roman(&g.first_house));
                put_centred(buf, area, area.y + 1, &format!("High scores: {house}"), hi);
                let t = self.scores.table(&house);
                if t.is_empty() {
                    put_centred(buf, area, area.y + 3, "No scores yet.", dim);
                }
                for (i, s) in t.iter().enumerate() {
                    let y = area.y + 3 + i as u16;
                    if y >= area.bottom().saturating_sub(1) {
                        break;
                    }
                    let mine = self.last_score.as_ref().is_some_and(|l| l == s);
                    let line = format!("{:>2}. {:<24} {:>8}  {:>3} rooms  {}", i + 1, s.name, s.score, s.rooms, s.room);
                    put_centred(buf, area, y, &line, if mine { hi } else { dim });
                }
                put_centred(buf, area, area.bottom().saturating_sub(1), "Any key", dim);
            }
        }
        if let Some((note, until)) = &self.note
            && self.ticks < *until
            && text_rows > 0
        {
            for x in area.x..area.right() {
                buf[(x, status_y)].set_char(' ').set_style(bg);
            }
            put_centred(buf, area, status_y, note, hi);
        }
    }
}

/// A box of text over the picture: its first line a title, `chosen`
/// highlighted; long lists scroll to keep it in view.
fn draw_panel(buf: &mut Buffer, over: Rect, lines: &[String], chosen: Option<usize>) {
    let w = (lines.iter().map(|l| l.chars().count()).max().unwrap_or(10) as u16 + 4).min(over.width);
    let room = over.height.saturating_sub(2).max(3) as usize;
    let body = &lines[1..];
    let at = chosen.map_or(0, |c| c.saturating_sub(1));
    let first = if body.len() + 1 > room { at.saturating_sub(room.saturating_sub(2) / 2).min(body.len() + 1 - room) } else { 0 };
    let shown: Vec<(usize, &String)> = body.iter().enumerate().skip(first).take(room - 1).collect();
    let h = shown.len() as u16 + 3;
    let x = over.x + over.width.saturating_sub(w) / 2;
    let y = over.y + over.height.saturating_sub(h) / 2;
    let frame = Style::default().fg(Color::Rgb(255, 210, 90)).bg(Color::Rgb(20, 20, 40));
    let text = Style::default().fg(Color::Rgb(220, 220, 220)).bg(Color::Rgb(20, 20, 40));
    let pick = Style::default().fg(Color::Rgb(0, 0, 0)).bg(Color::Rgb(255, 210, 90));
    for row in 0..h {
        for col in 0..w {
            if x + col < buf.area.right() && y + row < buf.area.bottom() {
                buf[(x + col, y + row)].set_char(' ').set_style(text);
            }
        }
    }
    put(buf, x + 2, y, &format!(" {} ", lines[0]), frame.add_modifier(Modifier::BOLD));
    for (k, (i, l)) in shown.iter().enumerate() {
        let st = if Some(i + 1) == chosen { pick } else { text };
        let padded = format!("{:<width$}", l, width = (w as usize).saturating_sub(4));
        put(buf, x + 2, y + 2 + k as u16, &padded, st);
    }
}

fn on_off(b: bool) -> &'static str {
    if b { "on" } else { "off" }
}

fn put(buf: &mut Buffer, x: u16, y: u16, s: &str, style: Style) {
    let area = buf.area;
    if y < area.y || y >= area.bottom() {
        return;
    }
    let mut cx = x;
    for ch in s.chars() {
        if cx >= area.right() {
            break;
        }
        if cx >= area.x {
            buf[(cx, y)].set_char(ch).set_style(style);
        }
        cx += 1;
    }
}

fn put_centred(buf: &mut Buffer, r: Rect, y: u16, s: &str, style: Style) {
    let w = s.chars().count() as u16;
    put(buf, r.x + r.width.saturating_sub(w) / 2, y, s, style);
}

fn main() -> io::Result<()> {
    env_logger::init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |f: &str| args.iter().any(|a| a == f);
    let value = |f: &str| args.iter().position(|a| a == f).and_then(|i| args.get(i + 1)).filter(|v| !v.starts_with("--")).cloned();
    if has("--help") || has("-h") {
        println!("{HELP}");
        return Ok(());
    }
    if has("--version") {
        println!("glider {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if has("--houses") {
        for h in house::starting_houses() {
            println!("{h}");
        }
        return Ok(());
    }
    let settings = Settings::load();
    // a house named on the command line: built in, or a file
    let wanted = args.iter().rev().find(|a| !a.starts_with("--") && Some(*a) != value("--shot").as_ref()).cloned();
    // or a saved game, to fly on from
    let saved_game = wanted.as_ref().filter(|w| PathBuf::from(w).is_file() && savegame::SavedGame::read(w.as_ref()).is_ok()).map(PathBuf::from);
    let wanted = if saved_game.is_some() { None } else { wanted };
    let (lib, house_name, house) = match &wanted {
        Some(w) if PathBuf::from(w).is_file() => match Library::open(w.as_ref()) {
            Some(x) => x,
            None => {
                eprintln!("glider: {w} is not a Glider 4 house");
                std::process::exit(1);
            }
        },
        Some(w) => match Library::default().load(w.as_bytes()) {
            Some(h) => (Library::default(), w.as_bytes().to_vec(), h),
            None => {
                eprintln!("glider: no house called {w:?} (glider --houses lists them)");
                std::process::exit(1);
            }
        },
        None => {
            let name = settings.house.clone();
            match Library::default().load(name.as_bytes()) {
                Some(h) => (Library::default(), name.into_bytes(), h),
                None => (Library::default(), b"The House".to_vec(), Library::default().load(b"The House").expect("The House is built in")),
            }
        }
    };

    let a = Assets::load();
    // open audio before the alternate screen, so any ALSA chatter lands above it
    let audio = Audio::new(has("--mute"), a.sounds.clone(), settings.sound, settings.music);
    let mut app = App {
        audio,
        input: Input::new(false),
        scores: Scores::load(),
        screen: Screen::Title,
        lib,
        house_name,
        house,
        game: None,
        room_pic: Canvas::new(),
        look: Look::Silhouette,
        a_alt: None,
        shown: Canvas::new(),
        shows: Vec::new(),
        paused: false,
        watch: has("--watch"),
        ozma: 0,
        sel: 0,
        houses: house::starting_houses(),
        name: String::new(),
        last_score: None,
        placed: view::Placed::default(),
        aspect: view::cell_aspect(),
        quit: false,
        seed: seed_now(),
        ticks: 0,
        game_file: None,
        note: None,
        idle: idle::Idle::new(seed_now()),
        editor: None,
        trying: false,
        settings,
        a,
    };
    app.shown = app.title_picture();
    let _ = app.seed;
    let mut look = Look::from_name(&app.settings.view);
    if has("--original") {
        look = Look::Original;
    }
    if has("--silhouette") {
        look = Look::Silhouette;
    }
    if has("--bw") {
        look = Look::Mono;
    }
    app.set_look(look);
    if has("--air") {
        app.settings.air = true;
    }

    if let Some(n) = value("--shot").and_then(|v| v.parse::<u32>().ok()) {
        shot(&mut app, n, value("--size"));
        return Ok(());
    }

    let mut terminal = ratatui::init();
    let kitty = supports_keyboard_enhancement().unwrap_or(false);
    if kitty {
        let flags = KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES | KeyboardEnhancementFlags::REPORT_EVENT_TYPES | KeyboardEnhancementFlags::REPORT_ALL_KEYS_AS_ESCAPE_CODES;
        execute!(io::stdout(), PushKeyboardEnhancementFlags(flags))?;
    }
    let _ = execute!(io::stdout(), EnableFocusChange, EnableMouseCapture);
    app.input.exact = kitty;
    app.input.open_pad();
    log::info!("start kitty_keyboard={kitty} pad={:?} audio={} house={:?}", app.input.pad_name, app.audio.available(), app.house_label());
    if app.watch {
        app.start_game();
    } else if let Some(p) = &saved_game {
        app.resume_game(p);
    } else if has("--new-house") {
        app.open_editor(None);
    } else if has("--edit") {
        let h = app.lib.load(&app.house_name).unwrap_or_else(|| app.house.clone());
        app.open_editor(Some((app.lib.clone(), app.house_name.clone(), h)));
    }
    let result = run(&mut terminal, &mut app);

    let _ = execute!(io::stdout(), DisableMouseCapture, DisableFocusChange);
    if kitty {
        let _ = execute!(io::stdout(), PopKeyboardEnhancementFlags);
    }
    ratatui::restore();
    app.settings.save();
    result
}

/// `--shot STEPS [--size WxH]`, a developer's tool: the chosen house played
/// with no controls for that many frames (transitions skipped), drawn into
/// a WxH screen of cells twice as tall as wide and printed with colour
/// escapes, no terminal needed.
fn shot(app: &mut App, steps: u32, size: Option<String>) {
    let (w, h) = size.and_then(|v| v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))).unwrap_or((128u16, 44u16));
    app.aspect = 2.0;
    app.start_game();
    if let (Some(r), Some(g)) = (std::env::args().skip_while(|a| a != "--room").nth(1).and_then(|v| v.parse().ok()), &mut app.game) {
        g.warp(r);
    }
    for _ in 0..steps {
        if let Some(g) = &mut app.game {
            if !g.playing {
                break;
            }
            g.step(Controls::default());
            g.sounds.clear();
            g.fx.clear();
            if g.room_dirty {
                app.room_pic = draw::room_picture(&app.a, g, app.look);
                g.room_dirty = false;
            }
        }
    }
    app.shows.clear();
    if let Some(g) = &app.game {
        app.room_pic = draw::room_picture(&app.a, g, app.look);
        app.shown = draw::scene(&app.a, g, &app.room_pic, app.look);
    }
    let area = Rect::new(0, 0, w, h);
    let mut buf = Buffer::empty(area);
    app.draw(&mut buf, area);
    let mut out = String::new();
    for y in 0..h {
        for x in 0..w {
            let c = &buf[(x, y)];
            for (code, col) in [(38, c.fg), (48, c.bg)] {
                if let Color::Rgb(r, g, b) = col {
                    out.push_str(&format!("\x1b[{code};2;{r};{g};{b}m"));
                }
            }
            out.push_str(c.symbol());
        }
        out.push_str("\x1b[0m\n");
    }
    print!("{out}");
}

fn run(terminal: &mut ratatui::DefaultTerminal, app: &mut App) -> io::Result<()> {
    let mut next = Instant::now();
    let mut snapshot = Instant::now();
    while !app.quit {
        loop {
            let wait = next.saturating_duration_since(Instant::now());
            if !event::poll(wait)? {
                break;
            }
            match event::read()? {
                Event::Key(k) => {
                    log::debug!("key {:?} {:?} {:?}", k.code, k.kind, k.modifiers);
                    if app.screen == Screen::Editor {
                        app.editor_key(k);
                    } else {
                        app.input.on_key(k, Instant::now());
                    }
                }
                Event::Mouse(m) => {
                    if !matches!(m.kind, MouseEventKind::Moved) {
                        log::debug!("mouse {:?} at {},{}", m.kind, m.column, m.row);
                    }
                    app.on_mouse(m.kind, m.column, m.row);
                }
                Event::FocusLost => {
                    log::debug!("focus lost");
                    app.input.release_all();
                    if app.screen == Screen::Playing && !app.watch {
                        app.paused = true;
                    }
                }
                Event::Resize(w, h) => {
                    app.aspect = view::cell_aspect();
                    log::info!("resize {w}x{h} aspect {:.3}", app.aspect);
                }
                _ => {}
            }
        }
        app.input.poll_pad();
        let now = Instant::now();
        app.handle(now);
        // catch up four ticks at most if the terminal was slow
        let mut ticks = 0;
        while now >= next && ticks < 4 {
            app.tick(now);
            next += TICK;
            ticks += 1;
        }
        if now >= next {
            next = now + TICK;
        }
        if now.duration_since(snapshot) >= SNAPSHOT_EVERY {
            snapshot = now;
            app.snapshot();
        }
        if app.ticks % 2 == 0 || ticks > 1 {
            terminal.draw(|f| {
                let area = f.area();
                app.draw(f.buffer_mut(), area);
            })?;
        }
    }
    Ok(())
}
