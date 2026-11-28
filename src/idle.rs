//! The title screen while nobody plays (G-IdleUtils.p): NewMode's black box
//! at the top right with four lines from STR# 131 and a balloon, 'copter or
//! dart bobbing in it (or the things it is about), changing every 159 idle
//! passes or on Space; DoIdle's two gliders crossing the night sky above the
//! paper planes, clipped to its mask region; and the window frame cycling
//! through blue, violet and light blue.
//!
//! Two of the messages tell how to work Glider on a Mac (the Options menu,
//! the menus while paused); here they say how this game is worked instead.

use crate::assets::Assets;
use crate::draw::{self, Label};
use crate::game::{BATTRY, CANDLE, CLOCK, FLR_VNT, PAPER, RBR_BND};
use crate::gfx::{self, Canvas};
use crate::house::Rect;

const BALLOON: i32 = 1;
const COPTER: i32 = 2;
const DART: i32 = 3;
const CONTROL: i32 = 4;
const TAB: i32 = 5;
const VENT_CANDLE: i32 = 9;
const BAND_BATTERY: i32 = 10;
const PAPER_CLOCK: i32 = 11;
const LAST_DEMO: i32 = 11;

/// The box the messages are shown in.
const BOX: Rect = Rect::new(298, 20, 508, 100);

/// InitIdle's maskRgn: the night sky the idle gliders cross.
const SKY: &[(i32, i32)] = &[
    (3, 222),
    (29, 222),
    (16, 183),
    (82, 183),
    (93, 161),
    (204, 161),
    (214, 200),
    (329, 200),
    (335, 206),
    (352, 206),
    (368, 221),
    (396, 221),
    (509, 278),
    (509, 130),
    (3, 130),
];

const BLUE: [u8; 3] = [0, 0, 255];
const VIOLET: [u8; 3] = [255, 0, 255];
const LT_BLUE: [u8; 3] = [0, 255, 255];

/// The lines this game shows instead of the two about a Mac's menus.
const CONTROL_LINES: [&str; 4] = ["Fly with the arrow keys, the", "mouse, or a gamepad: Glider", "takes whichever you touch", "and keeps to it."];
const TAB_LINES: [&str; 4] = ["TAB key will PAUSE the game when", "you're playing.  You may then", "Save the Game, end it with Q,", "or press Tab to Continue."];

pub struct Idle {
    pub mode: i32,
    count: i32,
    /// The balloon, 'copter or dart: kind, phase, vertOff, where.
    kind: i32,
    phase: i32,
    vert_off: i32,
    dest: Rect,
    glider1: Rect,
    glider2: Rect,
    color_point: i32,
    loop_delay: i32,
    seed: u32,
}

impl Idle {
    pub fn new(seed: u32) -> Idle {
        let mut i = Idle {
            mode: BALLOON,
            count: 0,
            kind: 2,
            phase: 0,
            vert_off: 4,
            dest: Rect::NULL,
            glider1: Rect::NULL,
            glider2: Rect::NULL,
            color_point: 0,
            loop_delay: 0,
            seed: seed.max(1),
        };
        i.glider1 = i.new_glider(48, 20);
        i.glider2 = i.new_glider(35, 15);
        i.new_mode(true);
        i
    }

    /// The Toolbox's Random, as Game has it.
    fn randomize(&mut self, range: i32) -> i32 {
        self.seed = ((self.seed as u64 * 16807) % 0x7FFF_FFFF) as u32;
        let r = self.seed as u16 as i16;
        let r = if r == i16::MIN { 0 } else { r as i32 };
        ((r.abs() as i64 * range as i64) / 32768) as i32
    }

    fn new_glider(&mut self, w: i32, h: i32) -> Rect {
        let x = -512 + self.randomize(450);
        let y = 130 + self.randomize(70);
        Rect::new(x, y, x + w, y + h)
    }

    /// NewMode: the next message, at random or the one after (Space).
    fn new_mode(&mut self, random: bool) {
        if random {
            self.mode = self.randomize(LAST_DEMO) + 1;
        }
        log::debug!("idle mode {}", self.mode);
        let (kind, vert_off, left) = match self.mode {
            BALLOON => (2, 4, 460),
            COPTER => (1, 3, 460),
            DART => (0, 4, 435),
            _ => return,
        };
        self.kind = kind;
        self.phase = 0;
        self.vert_off = vert_off;
        self.dest = draw::animate_rct(kind, 0).at(left, 45);
    }

    /// Space: knock through the messages.
    pub fn next(&mut self) {
        self.mode = if self.mode >= LAST_DEMO { 1 } else { self.mode + 1 };
        self.count = 0;
        self.new_mode(false);
    }

    /// DoIdle: one pass, every 2 ticks.
    pub fn step(&mut self) {
        self.count += 1;
        if self.count >= 159 {
            self.count = 0;
            self.new_mode(true);
        }
        if (BALLOON..=DART).contains(&self.mode) {
            self.phase += 1;
            if self.phase > 7 {
                self.phase = 0;
                self.vert_off = -self.vert_off;
            }
            self.dest.offset(0, self.vert_off);
        }
        self.glider1.offset(4, 0);
        self.glider2.offset(3, 0);
        if self.glider1.left > 512 {
            self.glider1 = self.new_glider(48, 20);
        }
        if self.glider2.left > 512 {
            self.glider2 = self.new_glider(35, 15);
        }
        self.loop_delay += 1;
        if self.loop_delay > 5 {
            self.loop_delay = 0;
            self.color_point = (self.color_point + 1) % 3;
        }
    }

    pub fn canvas(&self, a: &Assets) -> Canvas {
        let mut c = Canvas::new();
        c.copy_bits(&a.idle, Rect::new(0, 0, 512, 342), gfx::WHOLE);
        // the gliders, only over the sky
        let mut sky = Canvas::new();
        sky.copy_from(&c, gfx::WHOLE);
        sky.sprite(a, Rect::new(0, 318, 35, 333), self.glider2);
        sky.sprite(a, draw::glide_rct(0), self.glider1);
        for y in 130..278 {
            for x in 3..509 {
                if in_sky(x, y) {
                    c.set(x, y, sky.get(x, y));
                }
            }
        }
        c.fill(BOX, gfx::BLACK);
        let icon = |c: &mut Canvas, kind: i32, x: i32, y: i32| {
            let s = draw::src_rect(kind);
            c.sprite(a, s, s.at(x, y));
        };
        match self.mode {
            BALLOON..=DART => c.sprite(a, draw::animate_rct(self.kind, self.phase), self.dest),
            VENT_CANDLE => {
                icon(&mut c, FLR_VNT, 456, 51);
                icon(&mut c, CANDLE, 466, 75);
            }
            BAND_BATTERY => {
                icon(&mut c, RBR_BND, 470, 45);
                icon(&mut c, BATTRY, 476, 75);
            }
            PAPER_CLOCK => {
                icon(&mut c, PAPER, 460, 45);
                icon(&mut c, CLOCK, 468, 69);
            }
            _ => {}
        }
        let colours = match self.color_point {
            0 => [BLUE, VIOLET, LT_BLUE],
            1 => [LT_BLUE, BLUE, VIOLET],
            _ => [VIOLET, LT_BLUE, BLUE],
        };
        for (i, col) in colours.iter().enumerate() {
            c.frame(gfx::WHOLE.inset_by(i as i32, i as i32), *col);
        }
        c
    }

    /// The message's four lines, as terminal text in the box (GetTheStrings
    /// draws them in blue at 300, 57 to 96).
    pub fn labels(&self, a: &Assets) -> Vec<Label> {
        let lines: Vec<String> = match self.mode {
            CONTROL => CONTROL_LINES.iter().map(|s| s.to_string()).collect(),
            TAB => TAB_LINES.iter().map(|s| s.to_string()).collect(),
            m => {
                let first = ((m - 1) * 4) as usize;
                (0..4).map(|i| a.demo_strings.get(first + i).cloned().unwrap_or_default()).collect()
            }
        };
        lines
            .into_iter()
            .enumerate()
            .filter(|(_, s)| !s.is_empty())
            .map(|(i, text)| Label { x: 300, y: 57 + 13 * i as i32 - 4, text, fg: [90, 140, 255], bg: Some(gfx::BLACK), centred: false })
            .collect()
    }
}

/// Inside InitIdle's mask region (even-odd, as regions are).
fn in_sky(x: i32, y: i32) -> bool {
    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
    let mut inside = false;
    let n = SKY.len();
    for i in 0..n {
        let (x1, y1) = (SKY[i].0 as f32, SKY[i].1 as f32);
        let (x2, y2) = (SKY[(i + 1) % n].0 as f32, SKY[(i + 1) % n].1 as f32);
        if (y1 > py) != (y2 > py) && px < x1 + (py - y1) * (x2 - x1) / (y2 - y1) {
            inside = !inside;
        }
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_message_has_its_lines() {
        let a = Assets::load();
        let mut i = Idle::new(3);
        for m in 1..=LAST_DEMO {
            i.mode = m;
            let l = i.labels(&a);
            assert!(l.len() >= 2, "message {m}");
            assert!(l.iter().all(|l| !l.text.contains("Menu")), "message {m}: {:?}", l[0].text);
        }
        assert!(i.labels(&a).iter().any(|l| l.text.starts_with("FOLDED PAPER")));
    }

    #[test]
    fn the_gliders_cross_the_sky_and_come_round_again() {
        let mut i = Idle::new(9);
        let start = i.glider1;
        assert!(start.left < 0 && (130..200).contains(&start.top));
        let mut wrapped = false;
        for _ in 0..400 {
            let before = i.glider1.left;
            i.step();
            wrapped |= i.glider1.left < before;
        }
        assert!(wrapped);
        assert!(in_sky(100, 140) && !in_sky(100, 250) && !in_sky(400, 100));
    }
}
