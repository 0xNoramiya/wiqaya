//! What each page shows. Every page draws from `x` across `w` and returns the height it wants.

use crate::gfx::{self, Face, Rect, Style, Tint};
use crate::system;
use crate::ui::*;
use std::collections::HashMap;
use std::ops::Range;
use wiqaya_core::alarm::{self, Alarm, DAYS, Moment};
use wiqaya_core::content::{self, BlockKind, Chapter, Passage, RECITERS, TRANSLATIONS, Tafsir};
use wiqaya_core::date::{self, Day};
use wiqaya_core::editor::Editor;
use wiqaya_core::journal::{Journal, Length, Reflection, check};
use wiqaya_core::prayer::{self, Home, METHODS, Prayer, Sky};
use wiqaya_core::progress::{Outcome, Practice, Progress, pages_label};
use wiqaya_core::settings::{self, Breaks, Chime, PUT_OFF_MINUTES, Place, Settings, TextSize, Theme, Volume};
use wiqaya_core::timer::{Phase, Timer};
use wiqaya_core::words::{self, ALL_COVERED, Meaning};

pub enum Load<T> {
    Waiting,
    Ready(T),
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    Off,
    Loading,
    Playing(usize),
    Paused(usize),
    Failed,
}

/// The Quran.com account, as far as the pages care.
#[derive(Clone, Debug, PartialEq)]
pub enum Account {
    /// This build has no client ID, so there is nothing to offer.
    None,
    Out,
    Waiting,
    In(String),
}

/// Everything the pages show.
pub struct Model {
    pub settings: Settings,
    pub journal: Journal,
    pub progress: Progress,
    pub timer: Timer,
    pub chapters: Vec<Chapter>,
    /// The passage being read, or the one coming next.
    pub passage: Load<Passage>,
    pub tafsir: Load<Tafsir>,
    /// Set when the passage is an ayah to memorise.
    pub practice: Option<Practice>,
    /// How the last practice went.
    pub outcome: Option<Outcome>,
    /// Covered words someone looked at.
    pub peeked: Vec<usize>,
    /// The word whose meaning is shown: which ayah of the passage, and which word.
    pub asked: Option<(usize, usize)>,
    /// By ayah number.
    pub meanings: HashMap<u16, Load<Vec<Meaning>>>,
    /// The last reading reached the end of the Quran.
    pub completed: bool,
    /// What was written on these ayat before.
    pub earlier: Option<Reflection>,
    pub editor: Editor,
    pub writing: bool,
    /// Why the reflection could not be saved.
    pub problem: Option<String>,
    pub saved: bool,
    pub sound: Sound,
    /// How many words of the ayah have been recited. `None` when nobody timed them.
    pub heard: Option<usize>,
    /// What someone types to find a surah or a city, and the cities found.
    pub search: Editor,
    pub found: Vec<Home>,
    /// The alarm whose page led to the prayer times.
    pub from_alarm: Option<usize>,
    pub deleting: Option<u64>,
    pub starts_with_windows: bool,
    /// Another app already has the shortcut.
    pub shortcut_taken: bool,
    /// The time on the clock, to the minute.
    pub now: Moment,
    pub account: Account,
    /// Why the last sign-in did not work.
    pub account_problem: Option<String>,
    pub max_h: f32,
}

impl Model {
    pub fn sky(&self) -> Sky<'_> {
        Sky { prayers: &self.settings.prayers, calendar: system::CALENDAR }
    }

    pub fn today(&self) -> Day {
        alarm::day(self.now)
    }

    /// The page for the passage that is ready.
    pub fn opening(&self) -> Page {
        if self.practice.is_some() { Page::Learn } else { Page::Read }
    }

    /// Which words of the ayah being memorised are covered.
    pub fn covered(&self) -> Vec<bool> {
        let (Some(practice), Load::Ready(p)) = (self.practice, &self.passage) else { return Vec::new() };
        let n = p.ayat.first().map_or(0, |a| words::split(&a.arabic).len());
        let mut covered = words::covered(n, practice.step);
        self.peeked.iter().for_each(|i| covered[*i] = false);
        covered
    }

    /// Letters still to read today, for those who follow a plan.
    fn left_today(&self) -> Option<u32> {
        let s = &self.settings;
        let plan = s.length == settings::Length::ByDate && s.breaks != Breaks::Memorise;
        plan.then(|| self.progress.share_left(self.today(), s.until, s.chapter, s.ayah))
    }
}

const NUMBER: Style = Style::new(Face::SansMedium, 14.5, 27.0);

pub fn draw(page: Page, ui: &mut Ui, m: &Model, x: f32, w: f32) -> f32 {
    match page {
        Page::Home => home(ui, m, x, w),
        Page::Journal => journal(ui, m, x, w),
        Page::Settings => settings(ui, m, x, w),
        Page::Reading => reading(ui, m, x, w),
        Page::Plan => plan(ui, m, x, w),
        Page::Alarms => alarms(ui, m, x, w),
        Page::Alarm(i) => one_alarm(ui, m, x, w, i),
        Page::Prayers => prayers(ui, m, x, w),
        Page::City => city(ui, m, x, w),
        Page::Sounds => sounds(ui, m, x, w),
        Page::Look => look(ui, m, x, w),
        Page::Pick(what) => pick(ui, m, x, w, what),
        Page::Read => read(ui, m, x, w),
        Page::Learn => learn(ui, m, x, w),
        Page::Tafsir => tafsir(ui, m, x, w),
        Page::Reflect => reflect(ui, m, x, w),
        Page::Done => done(ui, m, x, w),
    }
}

/// The closed island. Returns the size it wants.
pub fn rest(ui: &mut Ui, m: &Model, cx: f32, thin: bool, opacity: f32) -> (f32, f32) {
    let waiting = m.timer.phase() == Phase::Due;
    let progress = if waiting { 1.0 } else { m.timer.progress() };
    if thin {
        let w = 132.0;
        let left = if waiting { 1.0 } else { 1.0 - progress };
        ui.g.fill(Rect::new(cx - w / 2.0 * left, 1.0, w * left, 2.0), 1.0, ui.ink.accent.alpha(opacity));
        return (w + 12.0, 5.0);
    }
    let label = match m.timer.phase() {
        Phase::Running => format!("{} min", m.timer.minutes_left()),
        Phase::Paused => "Paused".into(),
        Phase::Off => next_alarm(m).map(|a| system::clock(alarm::minute_of_day(a))).unwrap_or_default(),
        Phase::Due => match &m.passage {
            Load::Ready(p) => p.title(),
            _ => "Your reading".into(),
        },
    };
    let text_w = ui.width(REST, &label);
    let w = if label.is_empty() { 44.0 } else { 12.0 + 20.0 + 8.0 + text_w + 14.0 };
    let left = cx - w / 2.0;
    if opacity > 0.01 {
        ui.g.fade(Rect::new(left, 0.0, w, 30.0), opacity);
        ui.g.rosette(ui.ink, (left + 22.0, 15.0), 9.5, SMALL_ROSETTE, progress, 0.0);
        ui.text(REST, &label, left + 40.0, 4.0, text_w + 2.0, if waiting { ui.ink.accent } else { ui.ink.text });
        ui.g.unfade();
    }
    (w, 30.0)
}

const REST: Style = Style::new(Face::SansMedium, 15.0, 22.0);
const SMALL_ROSETTE: (u32, f32) = (8, 0.2);

/// The next alarm, if it is less than a day away.
fn next_alarm(m: &Model) -> Option<Moment> {
    alarm::soonest(&m.settings.alarms, m.now, &m.sky()).filter(|a| a - m.now < 24 * 60)
}

/// Shown for a moment when the time is up, so the page never opens without warning.
pub fn peek(ui: &mut Ui, m: &Model, cx: f32, turn: f32) -> (f32, f32) {
    let label = "Time for the Quran";
    let detail = match &m.passage {
        Load::Ready(p) => p.title(),
        _ => String::new(),
    };
    let text_w = ui.width(TITLE, label).max(ui.width(SMALL, &detail));
    let w = 20.0 + 44.0 + 14.0 + text_w + 24.0;
    let left = cx - w / 2.0;
    ui.g.rosette(ui.ink, (left + 42.0, 35.0), 21.0, SMALL_ROSETTE, 1.0, turn);
    if detail.is_empty() {
        ui.text(TITLE, label, left + 78.0, 21.0, text_w + 2.0, ui.ink.text);
    } else {
        ui.text(TITLE, label, left + 78.0, 11.0, text_w + 2.0, ui.ink.text);
        ui.text(SMALL, &detail, left + 78.0, 36.0, text_w + 2.0, ui.ink.soft);
    }
    (w, 70.0)
}

fn tabs(ui: &mut Ui, x: f32, current: Page) -> f32 {
    let mut at = x;
    for (page, label) in [(Page::Home, "Timer"), (Page::Journal, "Journal"), (Page::Settings, "Settings")] {
        let on = page == current;
        let style = if on { TAB_ON } else { TAB };
        let w = ui.width(TAB_ON, label);
        let r = Rect::new(at - 8.0, 16.0, w + 16.0, 30.0);
        let (over, _) = ui.hit(r, 8.0, Action::Go(page));
        ui.text(style, label, at, 20.0, w + 2.0, if on || over { ui.ink.text } else { ui.ink.soft });
        at += w + 24.0;
    }
    64.0
}

const TAB: Style = Style::new(Face::Sans, 16.5, 22.0);
const TAB_ON: Style = Style::new(Face::SansBold, 16.5, 22.0);

fn home(ui: &mut Ui, m: &Model, x: f32, w: f32) -> f32 {
    let top = tabs(ui, x, Page::Home);
    let phase = m.timer.phase();
    let (cx, cy, r) = (x + 62.0, top + 66.0, 62.0);
    ui.g.rosette(ui.ink, (cx, cy), r, (16, 0.6), if phase == Phase::Due { 1.0 } else { m.timer.progress() }, 0.0);
    if let Phase::Paused | Phase::Off = phase {
        let label = if phase == Phase::Off { "Off" } else { "Paused" };
        ui.centered(LABEL, label, cx, cy - 12.0, ui.ink.text);
    } else {
        ui.centered(HEADING, &m.timer.minutes_left().to_string(), cx, cy - 23.0, ui.ink.text);
        ui.centered(SMALL, "min", cx, cy + 4.0, ui.ink.soft);
    }

    let left = x + 152.0;
    let right_w = w - 152.0;
    let mut y = top + 4.0;
    match &m.passage {
        Load::Ready(p) => {
            let title = p.title();
            let fits = (right_w / (ui.width(HEADING, &title) + 2.0)).clamp(0.7, 1.0);
            let style = Style::new(HEADING.face, HEADING.size * fits, HEADING.line);
            y += ui.text(style, &title, left - 1.0, y, right_w, ui.ink.text) + 2.0;
            let detail = match phase {
                Phase::Running => "Opens when every petal is lit.",
                Phase::Paused => "The timer is not counting.",
                Phase::Off => "The timer is turned off.",
                Phase::Due => "Ready to read.",
            };
            y += ui.text(LABEL, detail, left, y, right_w, ui.ink.soft);
        }
        Load::Waiting => y += ui.text(LABEL, "Getting your next reading.", left, y, right_w, ui.ink.soft),
        Load::Failed(why) => y += ui.text(LABEL, why, left, y, right_w, ui.ink.soft),
    }
    if let Some(next) = next_alarm(m) {
        let label = format!("Alarm at {}.", system::clock(alarm::minute_of_day(next)));
        y += ui.text(LABEL, &label, left, y, right_w, ui.ink.soft);
    }
    if let Some(left_today) = m.left_today() {
        y += ui.text(LABEL, &still_today(left_today), left, y, right_w, ui.ink.soft);
    }
    y = (y + 16.0).max(top + 84.0);
    let mut bx = left;
    if matches!(m.passage, Load::Failed(_)) {
        bx += ui.button(bx, y, "Try again", None, Kind::Primary, Action::Retry) + 10.0;
    } else {
        let label = if m.practice.is_some() { "Practise now" } else { "Read now" };
        bx += ui.button(bx, y, label, None, Kind::Primary, Action::ReadNow) + 10.0;
    }
    if let Phase::Running | Phase::Paused = phase {
        ui.button(bx, y, if phase == Phase::Paused { "Resume" } else { "Pause" }, None, Kind::Quiet, Action::Pause);
    }
    (y + BUTTON_H).max(cy + r) + 26.0
}

fn still_today(letters: u32) -> String {
    if letters == 0 { "Today's share is read.".into() } else { format!("About {} left today.", pages_label(letters)) }
}

const LINE: f32 = 38.0;

/// A line that leads to another page, with what is chosen there.
fn leads(ui: &mut Ui, x: f32, y: f32, w: f32, label: &str, value: &str, page: Page) -> f32 {
    ui.row(Rect::new(x - 12.0, y, w + 24.0, LINE), Action::Go(page));
    ui.text(LABEL, label, x, y + 8.0, w, ui.ink.text);
    let vw = ui.width(LABEL, value);
    ui.text(LABEL, value, x + w - 18.0 - vw, y + 8.0, vw + 2.0, ui.ink.soft);
    ui.g.chevron(x + w - 8.0, y + 19.0, 4.5, ui.ink.soft);
    y + LINE
}

fn toggle(ui: &mut Ui, x: f32, y: f32, w: f32, label: &str, on: bool, action: Action) -> f32 {
    ui.text(LABEL, label, x, y + 8.0, w - 50.0, ui.ink.text);
    ui.switch(x + w, y + 7.0, on, action);
    y + LINE
}

/// The top of a page inside Settings.
fn inside(ui: &mut Ui, x: f32, w: f32, title: &str, back: Page) -> f32 {
    ui.text(TITLE, title, x, 20.0, w, ui.ink.text);
    ui.button_left_of(x + w + 10.0, 15.0, "Back", Kind::Text, Action::Go(back));
    62.0
}

fn settings(ui: &mut Ui, m: &Model, x: f32, w: f32) -> f32 {
    let s = &m.settings;
    let mut y = tabs(ui, x, Page::Settings) - 6.0;
    y = toggle(ui, x, y, w, "Open the Quran after time at the screen", s.timer, Action::Timer);
    if s.timer {
        ui.text(LABEL, &format!("Every {} minutes", s.every_minutes), x, y + 8.0, w, ui.ink.text);
        ui.stepper(x + w, y + 3.0, Action::Every(-1), Action::Every(1));
        y += LINE;
    }
    let on = s.alarms.iter().filter(|a| a.on).count();
    let alarms = match (on, alarm::soonest(&s.alarms, m.now, &m.sky())) {
        (1, Some(next)) => system::clock(alarm::minute_of_day(next)),
        (0, _) => "None".into(),
        _ => format!("{on} on"),
    };
    let surah = m.chapters.get(s.chapter as usize - 1).map_or("", |c| c.name.as_str());
    y = leads(ui, x, y, w, "Alarms", &alarms, Page::Alarms);
    y = leads(ui, x, y, w, "Reading", surah, Page::Reading);
    y = leads(ui, x, y, w, "Sound", name_of(&CHIMES, s.chime), Page::Sounds);
    y = leads(ui, x, y, w, "Look", name_of(&THEMES, s.theme), Page::Look);
    y = toggle(ui, x, y, w, "Start with Windows", m.starts_with_windows, Action::StartWithWindows);
    y = toggle(ui, x, y, w, "Open and close with Ctrl+Alt+W", s.shortcut, Action::Shortcut);
    if m.shortcut_taken {
        y += ui.text(SMALL, "Another app already uses Ctrl+Alt+W.", x, y - 4.0, w, ui.ink.soft);
    }
    if m.account != Account::None {
        y = account(ui, m, x, y, w);
    }
    y += 12.0;
    ui.button(x - 10.0, y, "Quran data provided by Quran Foundation", None, Kind::Text, Action::Site);
    ui.button_left_of(x + w + 10.0, y, "Quit", Kind::Text, Action::Quit);
    y + BUTTON_H + 16.0
}

fn name_of<T: PartialEq + Copy>(all: &[(&'static str, T)], one: T) -> &'static str {
    all.iter().find(|(_, t)| *t == one).map_or("", |(name, _)| name)
}

const CHIMES: [(&str, Chime); 3] =
    [("Water drops", Chime::Drops), ("Birdsong", Chime::Birds), ("Knocks on wood", Chime::Knock)];
const THEMES: [(&str, Theme); 5] = [
    ("Kairouan", Theme::Kairouan),
    ("Mushaf", Theme::Mushaf),
    ("Iznik", Theme::Iznik),
    ("Shiraz", Theme::Shiraz),
    ("Night", Theme::Night),
];

fn surah_name(m: &Model, chapter: u16, ayah: u16) -> String {
    m.chapters.get(chapter as usize - 1).map_or(String::new(), |c| {
        if ayah > 1 { format!("{}, ayah {ayah}", c.name) } else { c.name.clone() }
    })
}

fn reading(ui: &mut Ui, m: &Model, x: f32, w: f32) -> f32 {
    let s = &m.settings;
    let mut y = inside(ui, x, w, "Reading", Page::Settings);
    y += ui.text(LABEL, "What a break is for", x, y, w, ui.ink.text) + 8.0;
    let breaks = [("Reading", Breaks::Read), ("Memorising", Breaks::Memorise), ("In turn", Breaks::Both)];
    ui.chips(Rect::new(x, y, w, 34.0), &breaks, s.breaks, Action::Breaks);
    y += 34.0 + 10.0;
    if s.breaks != Breaks::Read {
        let l = m.progress.learning;
        y = leads(ui, x, y, w, "Memorise from", &surah_name(m, l.chapter, l.ayah), Page::Pick(Picking::Learn));
    }
    if s.breaks != Breaks::Memorise {
        y = leads(ui, x, y, w, "Read from", &surah_name(m, s.chapter, s.ayah), Page::Pick(Picking::Surah));
        y += 8.0;
        y += ui.text(LABEL, "How much at a time", x, y, w, ui.ink.text) + 8.0;
        let lengths = [
            ("One ayah", settings::Length::One),
            ("A few", settings::Length::Short),
            ("More", settings::Length::Long),
            ("By a date", settings::Length::ByDate),
        ];
        ui.chips(Rect::new(x, y, w, 34.0), &lengths, s.length, Action::Take);
        y += 34.0 + 10.0;
        if s.length == settings::Length::ByDate {
            y = leads(ui, x, y, w, "Finish the Quran by", &date::name(s.until), Page::Plan);
        }
    }
    y = toggle(ui, x, y, w, "Show a translation", s.show_translation, Action::Translate);
    if s.show_translation {
        let by = content::choice_name(TRANSLATIONS, s.translation);
        y = leads(ui, x, y, w, "Translation", by, Page::Pick(Picking::Translation));
    }
    y = toggle(ui, x, y, w, "Recite when a reading opens", s.recite, Action::Recite);
    y = leads(ui, x, y, w, "Reciter", content::choice_name(RECITERS, s.reciter), Page::Pick(Picking::Reciter));
    y + 20.0
}

const DATE: Style = Style::new(Face::SansMedium, 28.0, 36.0);

fn plan(ui: &mut Ui, m: &Model, x: f32, w: f32) -> f32 {
    let s = &m.settings;
    let mut y = inside(ui, x, w, "Finish the Quran by", Page::Reading);
    ui.text(DATE, &date::name(s.until), x - 1.0, y + 18.0, w - 150.0, ui.ink.text);
    for (label, days) in [("Week", 7), ("Day", 1)] {
        let lw = ui.width(LABEL, label);
        ui.text(LABEL, label, x + w - 98.0 - lw, y + 5.0, lw + 2.0, ui.ink.soft);
        ui.stepper(x + w, y, Action::Until(-days), Action::Until(days));
        y += 40.0;
    }
    y += 8.0;
    let goals = [
        ("30 days", Goal::Days(30)),
        ("Eid al-Fitr", Goal::Fitr),
        ("Eid al-Adha", Goal::Adha),
        ("A year", Goal::Days(365)),
    ];
    let chip = (w - 8.0 * 3.0) / 4.0;
    for (i, (label, goal)) in goals.into_iter().enumerate() {
        ui.chip(Rect::new(x + i as f32 * (chip + 8.0), y, chip, 34.0), label, false, Action::FinishBy(goal));
    }
    y += 34.0 + 16.0;
    let days = s.until - m.today() + 1;
    let share = m.progress.share(m.today(), s.until, s.chapter, s.ayah);
    let about = format!(
        "From {} to the end, in {}. That is about {} a day.",
        surah_name(m, s.chapter, s.ayah),
        if days == 1 { "one day".into() } else { format!("{days} days") },
        pages_label(share),
    );
    y += ui.text(LABEL, &about, x, y, w, ui.ink.text) + 4.0;
    if let Some(left) = m.left_today() {
        y += ui.text(LABEL, &still_today(left), x, y, w, ui.ink.text) + 4.0;
    }
    let note = "Each reading takes a share of the day, and a missed day is spread over the rest. Eid buttons stop the day before, by the Umm al-Qura calendar.";
    y += ui.text(SMALL, note, x, y + 4.0, w, ui.ink.soft) + 20.0;
    if (s.chapter, s.ayah) != (1, 1) {
        ui.button(x, y, "Start from the beginning", None, Kind::Quiet, Action::Choose(Picking::Surah, place(1, 1)));
    }
    ui.button_left_of(x + w, y, "Done", Kind::Primary, Action::Go(Page::Reading));
    y + BUTTON_H + 24.0
}

const CLOCK: Style = Style::new(Face::SansMedium, 22.0, 28.0);
const BIG_CLOCK: Style = Style::new(Face::SansMedium, 54.0, 62.0);

fn alarms(ui: &mut Ui, m: &Model, x: f32, w: f32) -> f32 {
    let mut y = inside(ui, x, w, "Alarms", Page::Settings);
    let about = "An alarm opens your next reading at a set time, even when the timer is off. This PC has to be awake.";
    y += ui.text(LABEL, about, x, y, w, ui.ink.soft) + 10.0;
    for (i, a) in m.settings.alarms.iter().enumerate() {
        ui.row(Rect::new(x - 12.0, y, w + 24.0, 58.0), Action::Go(Page::Alarm(i)));
        let (name, detail) = match a.beside_label() {
            None => (system::clock(a.minute), a.days_label()),
            Some(label) => match a.time_on(m.today(), &m.sky()) {
                Some(t) => (label, format!("{}, today at {}", a.days_label(), system::clock(alarm::minute_of_day(t)))),
                None => (label, "Needs a city".into()),
            },
        };
        ui.text(CLOCK, &name, x, y + 5.0, w - 50.0, if a.on { ui.ink.text } else { ui.ink.soft });
        ui.text(SMALL, &detail, x, y + 32.0, w - 50.0, ui.ink.soft);
        ui.switch(x + w, y + 17.0, a.on, Action::AlarmOn(i));
        y += 58.0;
    }
    if m.settings.alarms.iter().any(|a| a.prayer.is_some()) {
        y = leads(ui, x, y + 6.0, w, "Prayer times", home_name(m), Page::Prayers);
    }
    if m.settings.alarms.len() < alarm::MOST {
        y += 10.0;
        ui.button(x, y, "Add an alarm", None, Kind::Quiet, Action::AddAlarm);
        y += BUTTON_H;
    }
    y + 24.0
}

fn home_name(m: &Model) -> &str {
    m.settings.prayers.home.as_ref().map_or("Choose a city", |h| h.city.as_str())
}

fn one_alarm(ui: &mut Ui, m: &Model, x: f32, w: f32, i: usize) -> f32 {
    let Some(a) = m.settings.alarms.get(i) else { return alarms(ui, m, x, w) };
    let mut y = inside(ui, x, w, "Alarm", Page::Alarms);
    let half = (w - 8.0) / 2.0;
    ui.chip(Rect::new(x, y, half, 34.0), "At a set time", a.prayer.is_none(), Action::AlarmBy(None));
    let beside = Action::AlarmBy(Some(a.prayer.unwrap_or(Prayer::Fajr)));
    ui.chip(Rect::new(x + half + 8.0, y, half, 34.0), "Beside a prayer", a.prayer.is_some(), beside);
    y += 34.0 + 16.0;

    let sky = m.sky();
    match a.beside_label() {
        None => {
            ui.text(BIG_CLOCK, &system::clock(a.minute), x - 2.0, y - 2.0, w, ui.ink.text);
            for (label, minutes) in [("Hour", 60), ("Minute", 1)] {
                let lw = ui.width(LABEL, label);
                ui.text(LABEL, label, x + w - 98.0 - lw, y + 5.0, lw + 2.0, ui.ink.soft);
                ui.stepper(x + w, y, Action::Shift(-minutes), Action::Shift(minutes));
                y += 40.0;
            }
        }
        Some(label) => {
            let chip = (w - 4.0 * 6.0) / 5.0;
            for (i, (name, prayer)) in prayer::ALL.into_iter().enumerate() {
                let r = Rect::new(x + i as f32 * (chip + 6.0), y, chip, 34.0);
                ui.chip(r, name, a.prayer == Some(prayer), Action::AlarmBy(Some(prayer)));
            }
            y += 34.0 + 14.0;
            ui.text(CLOCK, &label, x, y + 2.0, w - 90.0, ui.ink.text);
            ui.stepper(x + w, y, Action::Beside(-1), Action::Beside(1));
            y += 44.0;
        }
    }
    let next = Alarm { on: true, ..a.clone() }.next(m.now, &sky);
    let about = match next {
        None if sky.prayers.home.is_none() => "Choose your city, so the prayer can be worked out.".into(),
        None => "The sun does not set or rise there these days.".into(),
        Some(_) if !a.on => "This alarm is off.".into(),
        Some(t) if a.prayer.is_some() => {
            format!("Rings at {}, in {}.", system::clock(alarm::minute_of_day(t)), alarm::wait(t - m.now))
        }
        Some(t) => format!("Rings in {}.", alarm::wait(t - m.now)),
    };
    y += ui.text(LABEL, &about, x, y - 8.0, w, ui.ink.soft) + 4.0;
    if a.prayer.is_some() {
        y = leads(ui, x, y - 6.0, w, "Prayer times", home_name(m), Page::Prayers) + 6.0;
    }
    y += 4.0;
    let day_w = (w - 6.0 * 6.0) / 7.0;
    for (d, name) in DAYS.iter().enumerate() {
        ui.chip(Rect::new(x + d as f32 * (day_w + 6.0), y, day_w, 34.0), name, a.has_day(d), Action::Day(d));
    }
    y += 34.0 + 22.0;
    ui.button(x - 10.0, y, "Delete alarm", None, Kind::Text, Action::DropAlarm);
    ui.button_left_of(x + w, y, "Done", Kind::Primary, Action::Go(Page::Alarms));
    y + BUTTON_H + 24.0
}

fn prayers(ui: &mut Ui, m: &Model, x: f32, w: f32) -> f32 {
    let p = &m.settings.prayers;
    let mut y = inside(ui, x, w, "Prayer times", m.from_alarm.map_or(Page::Alarms, Page::Alarm));
    if let Some(times) = m.sky().times(m.today()) {
        let each = w / 5.0;
        for (i, (name, _)) in prayer::ALL.into_iter().enumerate() {
            let cx = x + each * (i as f32 + 0.5);
            ui.centered(SMALL, name, cx, y, ui.ink.soft);
            ui.centered(TIME, &system::clock(alarm::minute_of_day(times[i])), cx, y + 20.0, ui.ink.text);
        }
        y += 60.0;
    }
    let city = p.home.as_ref().map_or("Choose a city".into(), |h| format!("{}, {}", h.city, h.country));
    y = leads(ui, x, y, w, "City", &city.chars().take(38).collect::<String>(), Page::City);
    y = leads(ui, x, y, w, "Schedule", prayer::method_name(p.method), Page::Pick(Picking::Method));
    ui.text(LABEL, "Asr", x, y + 12.0, 60.0, ui.ink.text);
    let asr = [("Standard", false), ("Later, Hanafi", true)];
    ui.chips(Rect::new(x + w - 250.0, y + 6.0, 250.0, 34.0), &asr, p.late_asr, Action::LateAsr);
    y += 34.0 + 22.0;
    let note = "Today's times, worked out on this PC from the sun. Your city never leaves it. Please compare them with your mosque.";
    y += ui.text(LABEL, note, x, y, w, ui.ink.soft) + 8.0;
    y + ui.text(SMALL, "Cities from GeoNames, CC BY 4.0.", x, y, w, ui.ink.soft) + 24.0
}

const TIME: Style = Style::new(Face::SansMedium, 18.0, 24.0);

fn city(ui: &mut Ui, m: &Model, x: f32, w: f32) -> f32 {
    let mut y = inside(ui, x, w, "Your city", Page::Prayers);
    y = search(ui, m, x, y, w, "Type the name of your city");
    if m.found.is_empty() && !m.search.text().trim().is_empty() {
        let none = "No city like that. Try the nearest bigger one.";
        y += ui.text(LABEL, none, x, y + 8.0, w, ui.ink.soft) + 16.0;
    }
    for (i, home) in m.found.iter().enumerate() {
        ui.row(Rect::new(x - 12.0, y, w + 24.0, ROW), Action::Settle(i));
        ui.text(LABEL, &home.city, x, y + 8.0, w, ui.ink.text);
        let cw = ui.width(LABEL, &home.country);
        ui.text(LABEL, &home.country, x + w - cw, y + 8.0, cw + 2.0, ui.ink.soft);
        y += ROW;
    }
    y + 20.0
}

/// A field to type in. The Enter key takes the first thing found.
fn search(ui: &mut Ui, m: &Model, x: f32, y: f32, w: f32, hint: &str) -> f32 {
    write_box(ui, &m.search, m.writing, LABEL, hint, Rect::new(x, y, w, 40.0));
    y + 40.0 + 8.0
}

fn sounds(ui: &mut Ui, m: &Model, x: f32, w: f32) -> f32 {
    let s = &m.settings;
    let mut y = inside(ui, x, w, "Sound", Page::Settings);
    y += ui.text(LABEL, "Alarms ring for up to a minute, softly at first, until you come to the island.", x, y, w, ui.ink.soft);
    y += 10.0;
    for (name, chime) in CHIMES {
        let chosen = chime == s.chime;
        ui.row(Rect::new(x - 12.0, y, w + 24.0, LINE), Action::Chime(chime));
        let style = if chosen { TAB_ON } else { LABEL };
        ui.text(style, name, x, y + 8.0, w, if chosen { ui.ink.accent } else { ui.ink.text });
        y += LINE;
    }
    y += 10.0;
    let volumes = [("Quiet", Volume::Quiet), ("Medium", Volume::Medium), ("Loud", Volume::Loud)];
    ui.chips(Rect::new(x, y, w, 34.0), &volumes, s.volume, Action::Volume);
    y += 34.0 + 12.0;
    y = toggle(ui, x, y, w, "Also play when the timer runs out", s.timer_sounds, Action::TimerSounds);
    y + 20.0
}

fn look(ui: &mut Ui, m: &Model, x: f32, w: f32) -> f32 {
    let s = &m.settings;
    let mut y = inside(ui, x, w, "Look", Page::Settings);
    let tile = (w - 4.0 * 10.0) / 5.0;
    for (i, (name, theme)) in THEMES.into_iter().enumerate() {
        let r = Rect::new(x + i as f32 * (tile + 10.0), y, tile, 64.0);
        let colors = gfx::palette(theme);
        let (over, _) = ui.hit(Rect::new(r.x, r.y, r.w, 90.0), 10.0, Action::Theme(theme));
        ui.g.fill(r, 10.0, colors.page);
        ui.g.rosette(colors, (r.x + r.w / 2.0, r.y + 32.0), 20.0, SMALL_ROSETTE, 0.75, 0.0);
        let chosen = theme == s.theme;
        let edge = if chosen { ui.ink.text } else { ui.ink.lift_more };
        ui.g.outline(r, 10.0, if chosen { 2.5 } else { 1.0 }, edge);
        ui.centered(SMALL, name, r.x + r.w / 2.0, r.y + 68.0, if chosen || over { ui.ink.text } else { ui.ink.soft });
    }
    y += 98.0;
    let about = match s.theme {
        Theme::Kairouan => "Gold on indigo parchment, after the Blue Quran.",
        Theme::Mushaf => "Black ink on burnished paper.",
        Theme::Iznik => "White and coral on glazed teal tile.",
        Theme::Shiraz => "Burgundy ink on rose paper flecked with gold.",
        Theme::Night => "Black and dim, for a dark room.",
    };
    y += ui.text(LABEL, about, x, y, w, ui.ink.soft) + 16.0;
    y += ui.text(LABEL, "Text size", x, y, w, ui.ink.text) + 8.0;
    let sizes = [
        ("Small", TextSize::Small),
        ("Medium", TextSize::Medium),
        ("Large", TextSize::Large),
        ("Larger", TextSize::Larger),
    ];
    ui.chips(Rect::new(x, y, w, 34.0), &sizes, s.text_size, Action::TextSize);
    y += 34.0 + 16.0;
    y += ui.text(LABEL, "Where it hangs", x, y, w, ui.ink.text) + 8.0;
    let places = [("Left", Place::Left), ("Middle", Place::Middle), ("Right", Place::Right)];
    ui.chips(Rect::new(x, y, w, 34.0), &places, s.place, Action::Place);
    y + 34.0 + 26.0
}

fn account(ui: &mut Ui, m: &Model, x: f32, y: f32, w: f32) -> f32 {
    ui.text(LABEL, "Quran.com", x, y + 8.0, 110.0, ui.ink.text);
    let (state, label, action) = match &m.account {
        Account::In(name) if name.is_empty() => ("Signed in".into(), "Sign out", Action::SignOut),
        // A very long name must not run into the label.
        Account::In(name) => (name.chars().take(26).collect(), "Sign out", Action::SignOut),
        Account::Waiting => (String::from("Waiting for your browser"), "Cancel", Action::CancelSignIn),
        _ => (String::new(), "Sign in", Action::SignIn),
    };
    let left = ui.button_left_of(x + w + 10.0, y + 1.0, label, Kind::Text, action);
    let sw = ui.width(LABEL, &state);
    ui.text(LABEL, &state, left - 6.0 - sw, y + 8.0, sw + 2.0, ui.ink.soft);
    match &m.account_problem {
        Some(problem) => y + 38.0 + ui.text(SMALL, problem, x, y + 36.0, w, ui.ink.soft),
        None => y + 38.0,
    }
}

fn pick(ui: &mut Ui, m: &Model, x: f32, w: f32, what: Picking) -> f32 {
    let heading = match what {
        Picking::Surah => "Read from",
        Picking::Learn => "Memorise from",
        Picking::Translation => "Translation",
        Picking::Reciter => "Reciter",
        Picking::Method => "Schedule",
    };
    let back = if what == Picking::Method { Page::Prayers } else { Page::Reading };
    let mut top = inside(ui, x, w, heading, back);
    if let Picking::Surah | Picking::Learn = what {
        top = search(ui, m, x, top, w, "A name or a number, such as 2:255");
    }
    let shown = ui.scrolled(x, top, w, m.max_h - top - 20.0, |ui, mut y| {
        let mut line = |ui: &mut Ui, id: u32, name: &str, chosen: bool, arabic: Option<&str>| {
            ui.row(Rect::new(x - 12.0, y, w + 24.0, ROW), Action::Choose(what, id));
            let style = if chosen { TAB_ON } else { LABEL };
            ui.text(style, name, x, y + 8.0, w, if chosen { ui.ink.accent } else { ui.ink.text });
            if let Some(arabic) = arabic {
                ui.text(SURAH_ARABIC, arabic, x, y + 3.0, w, if chosen { ui.ink.accent } else { ui.ink.soft });
            }
            y += ROW;
        };
        match what {
            Picking::Surah | Picking::Learn => {
                let now = if what == Picking::Learn { m.progress.learning.chapter } else { m.settings.chapter };
                for (chapter, ayah) in content::find(&m.chapters, &m.search.text()) {
                    let c = &m.chapters[chapter as usize - 1];
                    let name = format!("{chapter}  {}", surah_name(m, chapter, ayah));
                    line(ui, place(chapter, ayah), &name, chapter == now && ayah == 1, Some(&c.arabic));
                }
            }
            Picking::Translation => {
                TRANSLATIONS.iter().for_each(|c| line(ui, c.id, c.name, c.id == m.settings.translation, None))
            }
            Picking::Reciter => {
                RECITERS.iter().for_each(|c| line(ui, c.id, c.name, c.id == m.settings.reciter, None))
            }
            Picking::Method => {
                METHODS.iter().for_each(|c| line(ui, c.id, c.name, c.id == m.settings.prayers.method, None))
            }
        }
        y
    });
    top + shown + 20.0
}

/// A place in the Quran as one number, for a choice in a list.
pub fn place(chapter: u16, ayah: u16) -> u32 {
    chapter as u32 * 1_000 + ayah as u32
}

pub const ROW: f32 = 38.0;
const SURAH_ARABIC: Style = Style::new(Face::Arabic, 19.0, 32.0);

fn journal(ui: &mut Ui, m: &Model, x: f32, w: f32) -> f32 {
    let top = tabs(ui, x, Page::Journal);
    if m.journal.reflections.is_empty() {
        let text = "What you write after a reading is kept here. When the same ayat come around again, your words come back with them.";
        return top + ui.text(BODY, text, x, top, w, ui.ink.soft) + 28.0;
    }
    let shown = ui.scrolled(x, top, w, m.max_h - top - 24.0, |ui, mut y| {
        for (i, r) in m.journal.reflections.iter().rev().enumerate() {
            if i > 0 {
                y += 22.0;
            }
            ui.text(TITLE, &r.title(), x, y, w, ui.ink.text);
            let day = date::long(&r.day);
            let dw = ui.width(SMALL, &day);
            ui.text(SMALL, &day, x + w - dw, y + 3.0, dw + 2.0, ui.ink.soft);
            y += 30.0;
            y += ui.text(BODY, &r.body, x, y, w, ui.ink.text);
            if m.deleting == Some(r.id) {
                let next = ui.button(x - 10.0, y, "Delete for good", None, Kind::Text, Action::Delete(r.id));
                ui.button(x - 10.0 + next, y, "Keep", None, Kind::Text, Action::Go(Page::Journal));
            } else {
                let next = ui.button(x - 10.0, y, "Copy", None, Kind::Text, Action::Copy(r.id));
                ui.button(x - 10.0 + next, y, "Delete", None, Kind::Text, Action::AskDelete(r.id));
            }
            y += BUTTON_H;
        }
        y
    });
    top + shown + 24.0
}

/// The title on the left and the ways out on the right. Someone can always put a reading off.
fn reading_head(ui: &mut Ui, m: &Model, x: f32, w: f32) -> f32 {
    let title = match &m.passage {
        Load::Ready(p) => p.title(),
        _ => "Your reading".into(),
    };
    ui.text(TITLE, &title, x, 20.0, w, ui.ink.text);
    let right = ui.button_left_of(x + w + 10.0, 15.0, "Skip", Kind::Text, Action::Skip);
    ui.button_left_of(right, 15.0, &format!("In {PUT_OFF_MINUTES} minutes"), Kind::Text, Action::PutOff);
    66.0
}

/// The passage, or the height of a page that says why there is none.
fn opened<'a>(ui: &mut Ui, m: &'a Model, x: f32, top: f32, w: f32) -> Result<&'a Passage, f32> {
    match &m.passage {
        Load::Ready(p) => Ok(p),
        Load::Waiting => Err(top + ui.text(BODY, "Opening the page.", x, top, w, ui.ink.soft) + 34.0),
        Load::Failed(why) => {
            let y = top + ui.text(BODY, why, x, top, w, ui.ink.text) + 18.0;
            ui.button(x, y, "Try again", None, Kind::Primary, Action::Retry);
            Err(y + BUTTON_H + 26.0)
        }
    }
}

/// Some of the passage's ayat as one flowing text. Returns its height.
fn ayat(ui: &mut Ui, m: &Model, p: &Passage, which: Range<usize>, x: f32, y: f32, w: f32, size: f32) -> f32 {
    // Pause marks stand high above their line, so the lines need this much room.
    let style = Style::new(Face::Quran, size, size * 2.4);
    let first = which.start;
    let list: Vec<_> = p.ayat[which].iter().map(|a| (a.number, a.arabic.as_str())).collect();
    let covered = m.covered();
    let hides = |word: usize| covered.get(word) == Some(&true);
    let reciting = match m.sound {
        Sound::Playing(i) | Sound::Paused(i) => Some(i),
        _ => None,
    };
    let heard = |ayah: usize, word: usize| reciting == Some(ayah) && m.heard.is_none_or(|n| word < n);
    let (layout, mut words) = ui.g.ayat(style, &list, w, |ayah, word| {
        if hides(word) {
            Tint::Covered
        } else if heard(first + ayah, word) {
            Tint::Lit
        } else {
            Tint::Plain
        }
    });
    words.iter_mut().for_each(|w| w.0 += first);

    let h = gfx::size(&layout).1;
    ui.hit(Rect::new(x, y, w, h), 8.0, Action::Word);
    for (ayah, word, at) in &words {
        if hides(*word) {
            for b in gfx::boxes(&layout, at.start, at.end) {
                let r = Rect::new(x + b.x + 3.0, y + b.y + size * 0.95, b.w - 6.0, size * 0.8);
                ui.g.fill(r, 8.0, if heard(*ayah, *word) { ui.ink.accent } else { ui.ink.lift_more });
            }
        }
    }
    ui.g.draw(&layout, x, y, ui.ink.ayat);

    let now = m.heard.map_or(0, |n| n.saturating_sub(1));
    if let Some((_, _, at)) = words.iter().find(|(ayah, word, _)| reciting == Some(*ayah) && *word == now)
        && let Some(b) = gfx::boxes(&layout, at.start, at.end).first()
    {
        ui.lit = Some((y + b.y, y + b.y + b.h, ui.clip));
    }
    ui.ayat.push(Shown { layout, x, y, style, words });
    h
}

fn translated(ui: &mut Ui, m: &Model, p: &Passage, which: Range<usize>, x: f32, mut y: f32, w: f32) -> f32 {
    let body = BODY.scaled(m.settings.text_size.scale());
    for a in &p.ayat[which] {
        let number = Style { line: body.line, ..NUMBER };
        ui.text(number, &a.number.to_string(), x, y, 34.0, ui.ink.soft);
        y += ui.text(body, &a.translation, x + 34.0, y, w - 34.0, ui.ink.text) + 4.0;
    }
    y
}

/// Who translated it, and what pressing a word does.
fn sources(ui: &mut Ui, m: &Model, x: f32, y: f32, w: f32) -> f32 {
    let words = "Press a word for its meaning, from Quran.com.";
    if !m.settings.show_translation {
        return y + ui.text(SMALL, words, x, y, w, ui.ink.soft);
    }
    let by = content::choice_name(TRANSLATIONS, m.settings.translation);
    y + ui.text(SMALL, &format!("{by}. {words}"), x + 34.0, y, w - 34.0, ui.ink.soft)
}

fn listen_button(ui: &mut Ui, m: &Model, x: f32, y: f32) -> f32 {
    let (label, icon) = match m.sound {
        Sound::Off => ("Listen", Icon::Play),
        Sound::Loading => ("Loading", Icon::Play),
        Sound::Playing(_) => ("Pause", Icon::Pause),
        Sound::Paused(_) => ("Resume", Icon::Play),
        Sound::Failed => ("Try the recitation again", Icon::Play),
    };
    ui.button(x, y, label, Some(icon), Kind::Quiet, Action::Listen)
}

fn read(ui: &mut Ui, m: &Model, x: f32, w: f32) -> f32 {
    let top = reading_head(ui, m, x, w);
    let p = match opened(ui, m, x, top, w) {
        Ok(p) => p,
        Err(height) => return height,
    };
    let foot = BUTTON_H + 18.0 + 26.0;
    let scale = m.settings.text_size.scale();
    let long = p.letters() > 260;
    let size = if long { 26.0 } else { 33.0 } * scale;
    let shown = ui.scrolled(x, top, w, m.max_h - top - foot, |ui, mut y| {
        if let Some(b) = &p.bismillah {
            let style = Style::new(Face::Quran, 22.0, 48.0).scaled(scale);
            let bw = ui.width(style, b);
            ui.text(style, b, x + (w - bw) / 2.0, y - 4.0, bw + 1.0, ui.ink.soft);
            y += 2.0 + style.line;
        } else {
            y += 14.0; // For the marks above the first line.
        }
        // In a long passage each ayah keeps its translation close by.
        let together = if long && m.settings.show_translation { 1 } else { p.ayat.len() };
        for start in (0..p.ayat.len()).step_by(together) {
            let which = start..start + together;
            y += ayat(ui, m, p, which.clone(), x, y, w, size) + 12.0;
            if m.settings.show_translation {
                y = translated(ui, m, p, which, x, y + 4.0, w) + 6.0;
            }
        }
        sources(ui, m, x, y, w)
    });

    let y = top + shown + 18.0;
    let lw = listen_button(ui, m, x, y);
    ui.button(x + lw + 10.0, y, "Tafsir", None, Kind::Quiet, Action::Go(Page::Tafsir));
    ui.button_left_of(x + w, y, "Reflect", Kind::Primary, Action::Go(Page::Reflect));
    meaning(ui, m, p, Rect::new(x, top, w, shown));
    y + BUTTON_H + 26.0
}

fn learn(ui: &mut Ui, m: &Model, x: f32, w: f32) -> f32 {
    let mut top = reading_head(ui, m, x, w);
    let p = match opened(ui, m, x, top, w) {
        Ok(p) => p,
        Err(height) => return height,
    };
    let Some(practice) = m.practice else { return read(ui, m, x, w) };
    let guide = match (practice.learned, practice.step) {
        (Some(day), _) => format!("You learned this on {}. Recite it, then press the words to check.", date::name(day)),
        (None, 0) => "Read it aloud until it feels familiar.".into(),
        (None, ALL_COVERED) => "Recite all of it, then press the words to check.".into(),
        _ => "Recite it with the covered words. Press one to check.".into(),
    };
    ui.g.rosette(ui.ink, (x + 11.0, top + 9.0), 12.0, SMALL_ROSETTE, practice.step as f32 / ALL_COVERED as f32, 0.0);
    top += ui.text(LABEL, &guide, x + 34.0, top - 2.0, w - 34.0, ui.ink.soft) + 8.0;

    let foot = BUTTON_H + 18.0 + 26.0;
    let size = if p.letters() > 260 { 28.0 } else { 38.0 } * m.settings.text_size.scale();
    let shown = ui.scrolled(x, top, w, m.max_h - top - foot, |ui, mut y| {
        y += 14.0; // For the marks above the first line.
        y += ayat(ui, m, p, 0..p.ayat.len(), x, y, w, size) + 12.0;
        if m.settings.show_translation {
            y = translated(ui, m, p, 0..p.ayat.len(), x, y + 4.0, w) + 6.0;
        }
        sources(ui, m, x, y, w)
    });

    let y = top + shown + 18.0;
    let lw = listen_button(ui, m, x, y);
    ui.button(x + lw + 10.0, y, "Tafsir", None, Kind::Quiet, Action::Go(Page::Tafsir));
    if practice.step == 0 {
        ui.button_left_of(x + w, y, "Cover some words", Kind::Primary, Action::Knew(true));
    } else {
        let left = ui.button_left_of(x + w, y, "I knew it", Kind::Primary, Action::Knew(true));
        ui.button_left_of(left - 10.0, y, "Not yet", Kind::Quiet, Action::Knew(false));
    }
    meaning(ui, m, p, Rect::new(x, top, w, shown));
    y + BUTTON_H + 26.0
}

/// What the pressed word means, beside it.
fn meaning(ui: &mut Ui, m: &Model, p: &Passage, view: Rect) {
    let Some(asked) = m.asked else { return };
    let found = ui.ayat.iter().find_map(|s| {
        let (_, _, at) = s.words.iter().find(|(ayah, word, _)| (*ayah, *word) == asked)?;
        let b = *gfx::boxes(&s.layout, at.start, at.end).first()?;
        let size = s.style.size;
        // The letters themselves, without the room above and below their line.
        Some(Rect::new(s.x + b.x, s.y + b.y + size * 0.75, b.w, size * 1.15))
    });
    let Some(word) = found.filter(|r| r.y + r.h / 2.0 > view.y && r.y + r.h / 2.0 < view.y + view.h) else { return };
    let ayah = &p.ayat[asked.0];
    let same_words = |list: &&Vec<Meaning>| list.len() == words::split(&ayah.arabic).len();
    let (text, sound) = match m.meanings.get(&ayah.number) {
        Some(Load::Ready(list)) => match Some(list).filter(same_words).and_then(|l| l.get(asked.1)) {
            Some(m) => (m.text.as_str(), m.sound.as_str()),
            None => ("There are no word meanings for this ayah.", ""),
        },
        Some(Load::Failed(why)) => (why.as_str(), ""),
        _ => ("Looking it up", ""),
    };
    let w = ui.width(MEANING, text).max(ui.width(SMALL, sound)).min(300.0) + 1.0;
    let layout = ui.g.text(MEANING, text, w);
    let th = gfx::size(&layout).1;
    let h = th + if sound.is_empty() { 0.0 } else { 20.0 } + 18.0;
    let cx = word.x + word.w / 2.0;
    let x = (cx - w / 2.0 - 14.0).clamp(view.x - 12.0, view.x + view.w + 12.0 - w - 28.0);
    let above = word.y - h - 8.0 > 6.0;
    let y = if above { word.y - h - 8.0 } else { word.y + word.h + 8.0 };
    let (edge, tip) = if above { (y + h - 0.5, y + h + 7.0) } else { (y + 0.5, y - 7.0) };
    ui.g.fill(Rect::new(x, y, w + 28.0, h), 10.0, ui.ink.text);
    ui.g.polygon(&[(cx - 8.0, edge), (cx + 8.0, edge), (cx, tip)], ui.ink.text);
    ui.g.draw(&layout, x + 14.0, y + 8.0, ui.ink.page);
    if !sound.is_empty() {
        ui.text(SMALL, sound, x + 14.0, y + 8.0 + th, w, ui.ink.page);
    }
}

const MEANING: Style = Style::new(Face::SansMedium, 17.0, 23.0);

fn tafsir(ui: &mut Ui, m: &Model, x: f32, w: f32) -> f32 {
    let top = reading_head(ui, m, x, w);
    let foot = BUTTON_H + 18.0 + 26.0;
    let scale = m.settings.text_size.scale();
    let (body, quote) = (BODY.scaled(scale), QUOTE.scaled(scale));
    let shown = match &m.tafsir {
        Load::Waiting => ui.text(BODY, "Getting the tafsir.", x, top, w, ui.ink.soft),
        Load::Failed(why) => ui.text(BODY, why, x, top, w, ui.ink.text),
        Load::Ready(t) => ui.scrolled(x, top, w, m.max_h - top - foot, |ui, mut y| {
            y += ui.text(SMALL, &t.source, x, y, w, ui.ink.soft) + 12.0;
            for b in &t.blocks {
                y += match b.kind {
                    BlockKind::Heading => ui.text(TITLE, &b.text, x, y + 8.0, w, ui.ink.text) + 14.0,
                    BlockKind::Paragraph => ui.text(body, &b.text, x, y, w, ui.ink.text) + 14.0,
                    BlockKind::Arabic => ui.text(quote, &b.text, x, y, w, ui.ink.ayat) + 14.0,
                };
            }
            y
        }),
    };
    let y = top + shown + 18.0;
    let back = if m.practice.is_some() { "Back to the ayah" } else { "Back to the ayat" };
    ui.button(x, y, back, None, Kind::Quiet, Action::Go(m.opening()));
    if matches!(m.tafsir, Load::Failed(_)) {
        ui.button_left_of(x + w, y, "Try again", Kind::Primary, Action::Retry);
    } else if m.practice.is_none() {
        ui.button_left_of(x + w, y, "Reflect", Kind::Primary, Action::Go(Page::Reflect));
    }
    y + BUTTON_H + 26.0
}

const QUOTE: Style = Style::new(Face::Arabic, 21.0, 40.0);

fn reflect(ui: &mut Ui, m: &Model, x: f32, w: f32) -> f32 {
    let mut y = reading_head(ui, m, x, w);
    if let (Load::Ready(p), true) = (&m.passage, m.settings.show_translation) {
        let text = p.ayat.iter().map(|a| a.translation.as_str()).collect::<Vec<_>>().join(" ");
        let layout = ui.g.text(LABEL, &text, w);
        let h = gfx::size(&layout).1.min(66.0);
        ui.g.clip(Rect::new(x, y, w, h));
        ui.g.draw(&layout, x, y, ui.ink.soft);
        ui.g.unclip();
        y += h + 18.0;
    }

    if let Some(r) = &m.earlier {
        let title = format!("You wrote on {}", date::long(&r.day));
        let body = ui.g.text(BODY, &r.body, w - 18.0);
        let h = gfx::size(&body).1.min(27.0 * 4.0);
        ui.g.fill(Rect::new(x, y + 3.0, 2.5, h + 24.0), 1.0, ui.ink.accent);
        ui.text(SMALL, &title, x + 18.0, y, w - 18.0, ui.ink.accent);
        ui.g.clip(Rect::new(x + 18.0, y + 24.0, w - 18.0, h));
        ui.g.draw(&body, x + 18.0, y + 24.0, ui.ink.text);
        ui.g.unclip();
        y += h + 24.0 + 20.0;
    }

    let ask = if m.earlier.is_some() { "What stands out to you now?" } else { "What stood out to you?" };
    y += ui.text(HEADING, ask, x - 1.0, y, w, ui.ink.text) + 10.0;
    let box_h = 27.0 * 5.0 + 24.0;
    write_box(ui, &m.editor, m.writing, BODY, "", Rect::new(x, y, w, box_h));
    y += box_h + 8.0;
    if let Some(problem) = &m.problem {
        y += ui.text(LABEL, problem, x, y, w, ui.ink.accent) + 4.0;
    }
    y += 10.0;

    ui.button(x, y, "Back to the ayat", None, Kind::Quiet, Action::Go(Page::Read));
    let left = ui.button_left_of(x + w, y, "Save reflection", Kind::Primary, Action::Save);
    let leave = if check(&m.editor.text()) == Length::Good { "Finish without saving" } else { "Finish" };
    ui.button_left_of(left - 6.0, y, leave, Kind::Text, Action::Finish);
    y + BUTTON_H + 26.0
}

fn write_box(ui: &mut Ui, editor: &Editor, writing: bool, style: Style, hint: &str, r: Rect) {
    ui.hit(r, 10.0, Action::Write);
    ui.g.fill(r, 10.0, ui.ink.lift);
    if writing {
        ui.g.outline(r, 10.0, 1.5, ui.ink.accent);
    }
    let pad = if r.h > 60.0 { 12.0 } else { (r.h - style.line) / 2.0 };
    let inner = Rect::new(r.x + 14.0, r.y + pad, r.w - 28.0, r.h - 2.0 * pad);
    if editor.units().is_empty() {
        ui.text(style, hint, inner.x, inner.y, inner.w, ui.ink.soft);
    }
    let layout = ui.g.units(style, editor.units(), inner.w);
    let (cx, cy, ch) = gfx::caret(&layout, editor.caret());
    // Keep the caret in view.
    let ch = ch.max(style.line);
    ui.writing_scroll = ui.writing_scroll.min(cy).max(cy + ch - inner.h).max(0.0);
    let top = inner.y - ui.writing_scroll;

    ui.g.clip(inner.grow(2.0));
    let (a, b) = editor.selection();
    if a < b {
        for s in gfx::boxes(&layout, a, b) {
            ui.g.fill(Rect::new(inner.x + s.x, top + s.y, s.w.max(4.0), s.h), 2.0, ui.ink.accent.alpha(0.35));
        }
    }
    ui.g.draw(&layout, inner.x, top, ui.ink.text);
    if writing && ui.caret_on {
        ui.g.fill(Rect::new(inner.x + cx - 0.5, top + cy + 3.0, 1.5, ch - 6.0), 0.0, ui.ink.accent);
    }
    ui.g.unclip();
    ui.writing = Some(Writing { layout, x: inner.x, y: top });
}

fn done(ui: &mut Ui, m: &Model, x: f32, w: f32) -> f32 {
    let mut y = 26.0;
    let (heading, detail) = match m.outcome {
        Some(Outcome::MoreCovered) => ("Next time with more words covered", String::new()),
        Some(Outcome::FewerCovered) => ("Next time with fewer words covered", String::new()),
        Some(Outcome::Again) => ("Once more next time", String::new()),
        Some(Outcome::Learned) => ("You know this ayah by heart", "It comes back tomorrow, so you keep it.".into()),
        Some(Outcome::Kept(days)) => ("You still know it by heart", format!("It comes back in {days} days.")),
        Some(Outcome::Slipped) => ("It comes back tomorrow", "Forgetting is part of learning by heart.".into()),
        None if m.completed => ("You have read the Quran to the end", "Your next reading starts from the beginning.".into()),
        None if m.saved => ("Saved on this PC", String::new()),
        None => ("Reading finished", String::new()),
    };
    y += ui.text(HEADING, heading, x - 1.0, y, w, ui.ink.text) + 4.0;
    if !detail.is_empty() {
        y += ui.text(LABEL, &detail, x, y, w, ui.ink.text) + 4.0;
    }
    let name = match &m.passage {
        Load::Ready(p) => p.title(),
        _ => "your next reading".into(),
    };
    let when = match (m.timer.phase(), next_alarm(m)) {
        (Phase::Running, _) => format!(", in {} minutes at the screen", m.timer.minutes_left()),
        (_, Some(next)) => format!(", at {}", system::clock(alarm::minute_of_day(next))),
        _ => String::new(),
    };
    y += ui.text(LABEL, &format!("Next time: {name}{when}."), x, y, w, ui.ink.soft);
    let left = m.left_today().filter(|_| m.outcome.is_none() && !m.completed);
    if let Some(left) = left {
        y += ui.text(LABEL, &still_today(left), x, y, w, ui.ink.soft);
    }
    y += 22.0;
    if m.outcome.is_some() {
        let label = if m.practice.is_some() { "Practise again" } else { "Read now" };
        ui.button(x, y, label, None, Kind::Quiet, Action::ReadNow);
        ui.button_left_of(x + w, y, "Close", Kind::Primary, Action::Close);
        return y + BUTTON_H + 26.0;
    }
    y += ui.text(TITLE, "Reflections from others", x, y, w, ui.ink.text) + 2.0;
    let soon = "Reviewed QuranReflect posts on these ayat will appear here in a later version.";
    y += ui.text(LABEL, soon, x, y, w, ui.ink.soft) + 20.0;
    ui.button(x, y, "Open journal", None, Kind::Quiet, Action::Go(Page::Journal));
    if left.is_some_and(|n| n > 0) {
        let at = ui.button_left_of(x + w, y, "Keep reading", Kind::Primary, Action::ReadNow);
        ui.button_left_of(at - 6.0, y, "Close", Kind::Text, Action::Close);
    } else {
        ui.button_left_of(x + w, y, "Close", Kind::Primary, Action::Close);
    }
    y + BUTTON_H + 26.0
}
