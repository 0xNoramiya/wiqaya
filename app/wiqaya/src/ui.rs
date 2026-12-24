//! Controls. Each frame draws them and records where they are, so clicks and keys can find them.

use crate::gfx::{self, Face, Gfx, Palette, Rect, Style, Word};
use wiqaya_core::prayer::Prayer;
use wiqaya_core::settings::{Breaks, Chime, Length, Place, TextSize, Theme, Volume};
use windows::Win32::Graphics::DirectWrite::IDWriteTextLayout;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Home,
    Journal,
    Settings,
    /// What to read, and how.
    Reading,
    /// When to finish the Quran.
    Plan,
    Alarms,
    Alarm(usize),
    Prayers,
    City,
    Sounds,
    Look,
    Pick(Picking),
    Read,
    /// Memorising an ayah.
    Learn,
    Tafsir,
    Reflect,
    Done,
}

impl Page {
    /// Reading pages stay open until the reader is finished. The others close when the pointer leaves.
    pub fn stays(self) -> bool {
        matches!(self, Page::Read | Page::Learn | Page::Tafsir | Page::Reflect)
    }

    /// These have a field to type in, which finds something in a long list.
    pub fn searches(self) -> bool {
        matches!(self, Page::City | Page::Pick(Picking::Surah | Picking::Learn))
    }

    pub fn width(self) -> f32 {
        if self.stays() || self == Page::Done { 620.0 } else { 460.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picking {
    Surah,
    /// Where to start memorising.
    Learn,
    Translation,
    Reciter,
    /// Whose prayer schedule to follow.
    Method,
}

/// A day to finish by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goal {
    Days(i64),
    Fitr,
    Adha,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Go(Page),
    ReadNow,
    Pause,
    PutOff,
    Skip,
    Retry,
    Listen,
    Save,
    Finish,
    Close,
    Timer,
    /// Moves the timer's minutes by this many steps.
    Every(i32),
    AddAlarm,
    AlarmOn(usize),
    /// Moves the time of the alarm on the page.
    Shift(i32),
    Day(usize),
    DropAlarm,
    /// Ring beside a prayer, or at a set time.
    AlarmBy(Option<Prayer>),
    /// Moves the alarm on the page nearer to its prayer or further away.
    Beside(i32),
    /// Lives in this one of the cities found.
    Settle(usize),
    LateAsr(bool),
    Breaks(Breaks),
    /// Moves the last day of the plan.
    Until(i32),
    FinishBy(Goal),
    /// The word under the pointer.
    Word,
    /// Whether an ayah was recited from memory.
    Knew(bool),
    Take(Length),
    Translate,
    Recite,
    Chime(Chime),
    Volume(Volume),
    TimerSounds,
    Theme(Theme),
    TextSize(TextSize),
    Place(Place),
    Shortcut,
    Choose(Picking, u32),
    StartWithWindows,
    SignIn,
    CancelSignIn,
    SignOut,
    Copy(u64),
    AskDelete(u64),
    Delete(u64),
    Site,
    Quit,
    Write,
}

impl Action {
    /// Steps go on for as long as they are held down.
    pub fn repeats(self) -> bool {
        self.turned(true).is_some()
    }

    /// The same step up or down, for the mouse wheel.
    pub fn turned(self, up: bool) -> Option<Action> {
        let by = |n: i32| if up { n.abs() } else { -n.abs() };
        match self {
            Action::Every(n) => Some(Action::Every(by(n))),
            Action::Shift(n) => Some(Action::Shift(by(n))),
            Action::Beside(n) => Some(Action::Beside(by(n))),
            Action::Until(n) => Some(Action::Until(by(n))),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
pub enum Kind {
    Primary,
    Quiet,
    Text,
}

#[derive(Clone, Copy)]
pub enum Icon {
    Play,
    Pause,
}

pub struct Hit {
    pub rect: Rect,
    pub action: Action,
}

/// Where the text being written is, for the mouse, the arrow keys and input methods.
pub struct Writing {
    pub layout: IDWriteTextLayout,
    pub x: f32,
    pub y: f32,
}

/// Ayat on the page, to find the word under the pointer.
pub struct Shown {
    pub layout: IDWriteTextLayout,
    pub x: f32,
    pub y: f32,
    pub style: Style,
    /// The ayah counts from the start of the passage.
    pub words: Vec<Word>,
}

pub const PAD: f32 = 28.0;
pub const BUTTON_H: f32 = 36.0;

pub const TITLE: Style = Style::new(Face::SansMedium, 18.0, 26.0);
pub const HEADING: Style = Style::new(Face::Serif, 25.0, 32.0);
pub const BODY: Style = Style::new(Face::Serif, 18.0, 27.0);
pub const LABEL: Style = Style::new(Face::Sans, 16.0, 22.0);
pub const SMALL: Style = Style::new(Face::Sans, 14.5, 20.0);
const BUTTON: Style = Style::new(Face::SansMedium, 16.0, 22.0);

pub struct Ui<'a> {
    pub g: &'a mut Gfx,
    pub ink: &'static Palette,
    pub hits: Vec<Hit>,
    pub mouse: Option<(f32, f32)>,
    pub down: Option<Action>,
    /// The control the Tab key is on.
    pub ring: Option<usize>,
    pub clip: Rect,
    pub scroll: f32,
    pub scroll_max: f32,
    pub caret_on: bool,
    pub writing_scroll: f32,
    pub writing: Option<Writing>,
    pub ayat: Vec<Shown>,
    /// The top and bottom of the line being recited, and what it has to stay inside.
    pub lit: Option<(f32, f32, Rect)>,
}

impl Ui<'_> {
    pub fn text(&mut self, style: Style, text: &str, x: f32, y: f32, w: f32, color: gfx::Color) -> f32 {
        let layout = self.g.text(style, text, w);
        self.g.draw(&layout, x, y, color);
        gfx::size(&layout).1
    }

    pub fn width(&mut self, style: Style, text: &str) -> f32 {
        let layout = self.g.text(style, text, 4000.0);
        gfx::size(&layout).0.ceil()
    }

    pub fn centered(&mut self, style: Style, text: &str, cx: f32, y: f32, color: gfx::Color) {
        let w = self.width(style, text);
        self.text(style, text, cx - w / 2.0, y, w + 1.0, color);
    }

    /// Records a control. Returns whether the pointer is on it and whether it is pressed.
    pub fn hit(&mut self, rect: Rect, radius: f32, action: Action) -> (bool, bool) {
        let Some(seen) = rect.within(&self.clip) else { return (false, false) };
        if self.ring == Some(self.hits.len()) {
            self.g.outline(rect.grow(3.0), radius + 3.0, 2.0, self.ink.text);
        }
        self.hits.push(Hit { rect: seen, action });
        let over = self.mouse.is_some_and(|m| seen.has(m));
        (over, over && self.down == Some(action))
    }

    fn button_width(&mut self, label: &str, icon: Option<Icon>, kind: Kind) -> f32 {
        let pad = if matches!(kind, Kind::Text) { 10.0 } else { 18.0 };
        self.width(BUTTON, label) + 2.0 * pad + icon.map_or(0.0, |_| 20.0)
    }

    /// Draws a button with its left edge at `x`. Returns its width.
    pub fn button(&mut self, x: f32, y: f32, label: &str, icon: Option<Icon>, kind: Kind, action: Action) -> f32 {
        let w = self.button_width(label, icon, kind);
        let r = Rect::new(x, y, w, BUTTON_H);
        let (over, pressed) = self.hit(r, 10.0, action);
        let (fill, color) = match kind {
            Kind::Primary if pressed => (self.ink.accent.mix(self.ink.page, 0.2), self.ink.on_accent),
            Kind::Primary if over => (self.ink.accent.mix(self.ink.text, 0.35), self.ink.on_accent),
            Kind::Primary => (self.ink.accent, self.ink.on_accent),
            Kind::Quiet if pressed => (self.ink.lift.mix(self.ink.page, 0.4), self.ink.text),
            Kind::Quiet if over => (self.ink.lift_more, self.ink.text),
            Kind::Quiet => (self.ink.lift, self.ink.text),
            Kind::Text if over => (self.ink.lift, self.ink.text),
            Kind::Text => (self.ink.lift.alpha(0.0), self.ink.soft),
        };
        self.g.fill(r, 10.0, fill);
        let mut tx = x + if matches!(kind, Kind::Text) { 10.0 } else { 18.0 };
        if let Some(icon) = icon {
            let cy = y + BUTTON_H / 2.0;
            match icon {
                Icon::Play => self.g.polygon(&[(tx, cy - 6.0), (tx + 10.0, cy), (tx, cy + 6.0)], color),
                Icon::Pause => {
                    self.g.fill(Rect::new(tx, cy - 6.0, 3.5, 12.0), 1.0, color);
                    self.g.fill(Rect::new(tx + 6.5, cy - 6.0, 3.5, 12.0), 1.0, color);
                }
            }
            tx += 20.0;
        }
        self.text(BUTTON, label, tx, y + 7.0, w, color);
        w
    }

    /// Draws a button with its right edge at `right`. Returns its left edge.
    pub fn button_left_of(&mut self, right: f32, y: f32, label: &str, kind: Kind, action: Action) -> f32 {
        let w = self.button_width(label, None, kind);
        self.button(right - w, y, label, None, kind, action);
        right - w
    }

    /// A minus and a plus with their right edge at `right`.
    pub fn stepper(&mut self, right: f32, y: f32, less: Action, more: Action) {
        for (x, action) in [(right - 84.0, less), (right - 40.0, more)] {
            let r = Rect::new(x, y, 40.0, 32.0);
            let (over, pressed) = self.hit(r, 8.0, action);
            self.g.fill(r, 8.0, if over && !pressed { self.ink.lift_more } else { self.ink.lift });
            self.g.plus(x + 20.0, y + 16.0, action == more, self.ink.text);
        }
    }

    /// Choices that fill the width between them.
    pub fn chips<T: Copy + PartialEq>(&mut self, at: Rect, all: &[(&str, T)], now: T, action: fn(T) -> Action) {
        let w = (at.w - 8.0 * (all.len() - 1) as f32) / all.len() as f32;
        for (i, (label, value)) in all.iter().enumerate() {
            self.chip(Rect::new(at.x + i as f32 * (w + 8.0), at.y, w, at.h), label, *value == now, action(*value));
        }
    }

    /// One of a few choices, side by side.
    pub fn chip(&mut self, r: Rect, label: &str, chosen: bool, action: Action) {
        let (over, _) = self.hit(r, 8.0, action);
        let fill = match (chosen, over) {
            (true, _) => self.ink.text,
            (_, true) => self.ink.lift_more,
            _ => self.ink.lift,
        };
        self.g.fill(r, 8.0, fill);
        let color = if chosen { self.ink.page } else { self.ink.text };
        self.centered(BUTTON, label, r.x + r.w / 2.0, r.y + (r.h - 22.0) / 2.0, color);
    }

    /// A line in a list that can be pressed across its whole width.
    pub fn row(&mut self, r: Rect, action: Action) {
        let (over, _) = self.hit(r, 8.0, action);
        if over {
            self.g.fill(r, 8.0, self.ink.lift);
        }
    }

    pub fn switch(&mut self, right: f32, y: f32, on: bool, action: Action) {
        let r = Rect::new(right - 42.0, y, 42.0, 24.0);
        self.hit(r, 12.0, action);
        self.g.fill(r, 12.0, if on { self.ink.accent } else { self.ink.lift_more });
        self.g.dot(if on { r.x + 30.0 } else { r.x + 12.0 }, y + 12.0, 8.5, if on { self.ink.on_accent } else { self.ink.soft });
    }

    /// Draws tall content in a window onto it. `body` gets the top and returns the bottom.
    /// Returns the height shown.
    pub fn scrolled(&mut self, x: f32, y: f32, w: f32, max_h: f32, body: impl FnOnce(&mut Self, f32) -> f32) -> f32 {
        let whole = self.clip;
        // Room at the sides, so rows and focus rings are not cut off.
        let Some(clip) = Rect::new(x - 12.0, y, w + 24.0, max_h).within(&whole) else {
            return (body(self, y) - y).min(max_h);
        };
        self.clip = clip;
        self.g.clip(clip);
        let top = y - self.scroll;
        let height = body(self, top) - top;
        self.g.unclip();
        self.clip = whole;
        self.scroll_max = (height - max_h).max(0.0);
        if self.scroll_max > 0.0 {
            let thumb = (max_h * max_h / height).max(28.0);
            let at = y + (max_h - thumb) * (self.scroll / self.scroll_max).clamp(0.0, 1.0);
            self.g.fill(Rect::new(x + w + 13.0, at, 3.0, thumb), 1.5, self.ink.soft.alpha(0.45));
        }
        height.min(max_h)
    }
}
