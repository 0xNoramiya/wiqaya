//! The island: what it is showing, how it moves, and what each click, key and timer does.

use crate::account::{self, Door, News};
use crate::audio::{self, Player, Ringer};
use crate::gfx::{self, Gfx, Rect, Surface};
use crate::net::{Answer, Ask, Got, Net};
use crate::pages::{self, Account, Load, Model, Sound};
use crate::system::{self, Cover, Menu};
use crate::Spot;
use crate::ui::{Action, Goal, Hit, PAD, Page, Picking, Shown, Ui, Writing};
use std::time::{Duration, Instant, SystemTime};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::Input::Ime::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result};
use wiqaya_core::alarm::{Alarm, Watch};
use wiqaya_core::content::{self, Passage};
use wiqaya_core::editor::Editor;
use wiqaya_core::journal::{Length, Reflection, check};
use wiqaya_core::progress::{Progress, ayat_in};
use wiqaya_core::settings::{self, Breaks, PUT_OFF_MINUTES, Place, Settings, Take};
use wiqaya_core::spring::Spring;
use wiqaya_core::timer::{Phase, Timer, someone_is_here, wait_for_a_pause};
use wiqaya_core::words::{self, Track};
use wiqaya_core::{alarm, cities, store};

/// The window's size. The island moves inside it, so the window itself never has to.
pub const WINDOW_W: f32 = 660.0;
pub const WINDOW_H: f32 = 680.0;
const CENTER: f32 = WINDOW_W / 2.0;

const TICK: usize = 1;
const HOVER_OPEN: usize = 2;
const HOVER_CLOSE: usize = 3;
const PEEK: usize = 4;
const FOLD: usize = 5;
const CARET: usize = 6;
const HUSH: usize = 7;
const REPEAT: usize = 8;
const WORD: usize = 9;
const PAUSE: usize = 10;

/// The only thing that runs while the island rests: one wake-up every five seconds.
const TICK_MS: u32 = 5_000;
const HOVER_OPEN_MS: u32 = 130;
/// Longer over a window's own tabs, where the pointer is usually on its way to something else.
const HOVER_OPEN_THIN_MS: u32 = 400;
const HOVER_CLOSE_MS: u32 = 320;
/// When a shorter page leaves the pointer outside, there is time to come back to it.
const HOVER_CLOSE_SHRUNK_MS: u32 = 4_000;
const PEEK_MS: u32 = 2_400;
/// A page nobody came to folds away, and waits in the closed island.
const FOLD_MS: u32 = 180_000;
/// How long an alarm rings with nobody coming, and how long the longest sound lasts.
const RING_MS: u32 = 60_000;
const CHIME_MS: u32 = 7_000;
const REPEAT_FIRST_MS: u32 = 400;
const REPEAT_MS: u32 = 80;
/// Cities shown at a time.
const CITIES: usize = 9;

const OPEN_SPEED: f32 = 17.0;
const CLOSE_SPEED: f32 = 26.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    Rest,
    Peek,
    Open(Page),
}

struct Motion {
    w: Spring,
    h: Spring,
    /// 0 is the closed black island, 1 the open page.
    open: Spring,
    /// A new page's content appearing.
    fade: Spring,
    turn: Spring,
    scroll: Spring,
}

impl Motion {
    fn all(&mut self) -> [&mut Spring; 6] {
        [&mut self.w, &mut self.h, &mut self.open, &mut self.fade, &mut self.turn, &mut self.scroll]
    }

    fn moving(&mut self) -> bool {
        self.all().iter().any(|s| s.moving())
    }
}

pub struct App {
    hwnd: HWND,
    scale: f32,
    monitor: RECT,
    /// The island's middle on the screen.
    center: i32,
    gfx: Gfx,
    surface: Surface,
    m: Model,
    view: View,
    motion: Motion,
    last_frame: Option<Instant>,
    last_tick: Instant,
    page_changed: Option<Instant>,
    /// The width and height that take clicks. Everything outside belongs to the windows behind.
    region: (f32, f32),
    hits: Vec<Hit>,
    mouse: Option<(f32, f32)>,
    down: Option<Action>,
    ring: Option<usize>,
    scroll_max: f32,
    writing: Option<Writing>,
    writing_scroll: f32,
    /// Where the ayat are, for the mouse.
    ayat: Vec<Shown>,
    /// How far down the page the line being recited is, once it was brought into view.
    lit_line: Option<i32>,
    caret_on: bool,
    half_letter: u16,
    net: Net,
    door: Door,
    renewed: Instant,
    player: Option<Player>,
    tracks: Vec<Track>,
    /// The passage asked for last. Answers to anything older are out of date.
    wanted: Option<Ask>,
    ringer: Option<Ringer>,
    watch: Watch,
    locked: bool,
    cover: Cover,
    /// The time ran out, but the page could not open yet.
    announce: bool,
    /// Whether it waits until nobody is typing, and since when it has.
    patient: bool,
    waiting: Option<Instant>,
    country: String,
    /// The window to give the keyboard back to.
    before: Option<HWND>,
    calm: bool,
    /// Running on a short timer from `WIQAYA_SECONDS`, which counts even with nobody at the PC.
    trial: bool,
    dirty: bool,
}

/// `WIQAYA_SECONDS` runs a short timer, for trying the whole flow without waiting.
fn interval_ms(settings: &Settings) -> u64 {
    std::env::var("WIQAYA_SECONDS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .map_or(settings.interval_ms(), |s| s * 1000)
}

pub fn model(settings: Settings) -> Model {
    let mut timer = Timer::new(interval_ms(&settings));
    timer.enable(settings.timer);
    Model {
        timer,
        now: system::now(),
        settings,
        journal: Default::default(),
        progress: Default::default(),
        chapters: Vec::new(),
        passage: Load::Waiting,
        tafsir: Load::Waiting,
        practice: None,
        outcome: None,
        peeked: Vec::new(),
        asked: None,
        meanings: Default::default(),
        completed: false,
        earlier: None,
        editor: Editor::default(),
        writing: false,
        problem: None,
        saved: false,
        sound: Sound::Off,
        heard: None,
        search: Editor::default(),
        found: Vec::new(),
        from_alarm: None,
        deleting: None,
        starts_with_windows: false,
        shortcut_taken: false,
        account: Account::None,
        account_problem: None,
        max_h: 640.0,
    }
}

impl App {
    pub fn new(hwnd: HWND) -> Result<Self> {
        let settings: Settings = store::load(&system::data_dir().join("settings.json"));
        let settings = settings.checked();
        let Spot { scale, monitor, center, max_h } = crate::hang(hwnd, settings.place);
        let gfx = Gfx::new(settings.theme)?;
        let surface = new_surface(&gfx, hwnd, scale)?;
        let mut m = model(settings);
        m.shortcut_taken = !system::set_shortcut(hwnd, m.settings.shortcut);
        m.journal = store::load(&system::data_dir().join("journal.json"));
        m.progress = store::load::<Progress>(&system::data_dir().join("progress.json")).checked();
        m.starts_with_windows = system::starts_with_windows();
        m.max_h = max_h;
        if account::offered() {
            m.account = account::name().map_or(Account::Out, Account::In);
        }
        let still = |v| Spring::new(v, OPEN_SPEED);
        let mut app = Self {
            hwnd,
            scale,
            monitor,
            center,
            gfx,
            surface,
            m,
            view: View::Rest,
            motion: Motion { w: still(90.0), h: still(0.0), open: still(0.0), fade: still(1.0), turn: still(0.0), scroll: still(0.0) },
            last_frame: None,
            last_tick: Instant::now(),
            page_changed: None,
            region: (0.0, 0.0),
            hits: Vec::new(),
            mouse: None,
            down: None,
            ring: None,
            scroll_max: 0.0,
            writing: None,
            writing_scroll: 0.0,
            ayat: Vec::new(),
            lit_line: None,
            caret_on: true,
            half_letter: 0,
            net: Net::start(hwnd),
            door: Door::new(hwnd),
            renewed: Instant::now(),
            player: None,
            tracks: Vec::new(),
            wanted: None,
            ringer: None,
            watch: Watch::new(system::now()),
            locked: false,
            cover: Cover::Clear,
            announce: false,
            patient: false,
            waiting: None,
            country: system::country(),
            before: None,
            calm: system::animations_off(),
            trial: std::env::var_os("WIQAYA_SECONDS").is_some(),
            dirty: true,
        };
        app.net.ask(Ask::Chapters);
        app.load_passage();
        app.door.renew();
        app.set_timer(TICK, TICK_MS);
        app.look_around();
        Ok(app)
    }

    // --- Drawing ---

    /// Draws if something changed. Returns whether another frame should follow at once.
    pub fn frame(&mut self) -> bool {
        if !self.dirty && self.last_frame.is_none() {
            return false;
        }
        self.dirty = false;
        let now = Instant::now();
        let dt = self.last_frame.map_or(1.0 / 120.0, |t| (now - t).as_secs_f32().min(1.0 / 30.0));
        for s in self.motion.all() {
            if self.calm { s.jump(s.target) } else { s.step(dt) }
        }
        if self.draw().is_err() {
            self.rebuild();
            return true;
        }
        let moving = self.motion.moving() || self.dirty;
        self.last_frame = moving.then_some(now);
        self.fit_region(moving);
        if !moving && self.view == View::Rest {
            self.gfx.rest();
        }
        moving
    }

    fn draw(&mut self) -> Result<()> {
        let thin = self.thin();
        self.gfx.begin(self.surface.target(), self.scale);
        let (w, h, open) = (self.motion.w.pos, self.motion.h.pos, self.motion.open.pos);
        if h > 0.5 {
            self.gfx.island(CENTER, w, h, open);
        }

        let theme = self.m.settings.theme;
        let mut ui = Ui {
            ink: if matches!(self.view, View::Open(_)) { gfx::palette(theme) } else { gfx::closed(theme) },
            g: &mut self.gfx,
            hits: Vec::new(),
            mouse: self.mouse,
            down: self.down,
            ring: self.ring,
            clip: Rect::new(CENTER - w / 2.0, 0.0, w, h),
            scroll: self.motion.scroll.pos,
            scroll_max: 0.0,
            caret_on: self.caret_on,
            writing_scroll: self.writing_scroll,
            writing: None,
            ayat: Vec::new(),
            lit: None,
        };
        let clip = ui.clip;
        let wants = match self.view {
            View::Rest => pages::rest(&mut ui, &self.m, CENTER, thin, (1.0 - open * 2.0).clamp(0.0, 1.0)),
            View::Peek => {
                ui.g.clip(clip);
                let wants = pages::peek(&mut ui, &self.m, CENTER, self.motion.turn.pos);
                ui.g.unclip();
                wants
            }
            View::Open(page) => {
                let pw = page.width();
                let opacity = (open * 1.6 - 0.6).clamp(0.0, 1.0) * self.motion.fade.pos.clamp(0.0, 1.0);
                ui.g.clip(clip);
                if opacity < 1.0 {
                    ui.g.fade(clip, opacity);
                }
                let height = pages::draw(page, &mut ui, &self.m, CENTER - pw / 2.0 + PAD, pw - 2.0 * PAD);
                if opacity < 1.0 {
                    ui.g.unfade();
                }
                ui.g.unclip();
                (pw, height.min(self.m.max_h))
            }
        };
        self.hits = ui.hits;
        self.scroll_max = ui.scroll_max;
        self.writing = ui.writing;
        self.writing_scroll = ui.writing_scroll;
        self.ayat = ui.ayat;
        let lit = ui.lit;
        self.gfx.end()?;
        self.surface.show()?;

        // The content decides the size, so the island follows it.
        let speed = if self.view == View::Rest { CLOSE_SPEED } else { OPEN_SPEED };
        let hidden = self.cover == Cover::FullScreen && self.view == View::Rest;
        self.motion.w.to(wants.0.round(), speed);
        self.motion.h.to(if hidden { 0.0 } else { wants.1.round() }, speed);
        if self.motion.scroll.target > self.scroll_max {
            self.motion.scroll.to(self.scroll_max, 30.0);
        }
        self.follow_line(lit);
        Ok(())
    }

    /// Brings the line being recited into view, once, so scrolling elsewhere stays possible.
    fn follow_line(&mut self, lit: Option<(f32, f32, Rect)>) {
        let Some((top, bottom, view)) = lit.filter(|_| matches!(self.m.sound, Sound::Playing(_))) else { return };
        let down = top + self.motion.scroll.pos;
        if self.lit_line.replace(down as i32) != Some(down as i32) && (top < view.y || bottom > view.y + view.h) {
            // Some marks stand above their line.
            self.motion.scroll.to((down - view.y - 18.0).clamp(0.0, self.scroll_max), 9.0);
        }
    }

    /// The graphics driver restarted or the card went away, so everything on it is gone.
    fn rebuild(&mut self) {
        let made = Gfx::new(self.m.settings.theme).and_then(|g| Ok((new_surface(&g, self.hwnd, self.scale)?, g)));
        if let Ok((surface, gfx)) = made {
            self.surface = surface;
            self.gfx = gfx;
        } else {
            std::thread::sleep(Duration::from_millis(500));
        }
        self.dirty = true;
    }

    pub fn place(&self) -> Place {
        self.m.settings.place
    }

    pub fn moved_to(&mut self, Spot { scale, monitor, center, max_h }: Spot) {
        self.monitor = monitor;
        self.center = center;
        self.m.max_h = max_h;
        self.region = (0.0, 0.0);
        if scale != self.scale {
            self.scale = scale;
            self.rebuild();
        }
        self.dirty = true;
    }

    fn thin(&self) -> bool {
        self.cover == Cover::Under && self.view == View::Rest
    }

    /// Grows at once to where the island is going, and shrinks only when it has arrived.
    fn fit_region(&mut self, moving: bool) {
        let (w, h) = (&self.motion.w, &self.motion.h);
        // Room for the curves beside the top edge. An empty region would mean no region at all.
        let mut fit = (w.pos.max(w.target) + 20.0, h.pos.max(h.target).max(0.1) + 1.0);
        if moving {
            fit = (fit.0.max(self.region.0), fit.1.max(self.region.1));
        }
        if fit != self.region {
            self.region = fit;
            system::set_region(self.hwnd, Rect::new(CENTER - fit.0 / 2.0, 0.0, fit.0, fit.1), self.scale);
        }
    }

    // --- Moving between views ---

    fn show(&mut self, view: View) {
        if view == self.view {
            return;
        }
        let was = self.view;
        self.view = view;
        self.ring = None;
        self.down = None;
        self.dirty = true;
        for t in [HOVER_OPEN, HOVER_CLOSE, PEEK, FOLD] {
            self.stop_timer(t);
        }
        match view {
            View::Rest => {
                self.motion.open.to(0.0, CLOSE_SPEED);
                self.keep_draft();
                self.give_back_keyboard();
            }
            View::Peek => self.motion.open.to(0.0, OPEN_SPEED),
            View::Open(_) => self.motion.open.to(1.0, OPEN_SPEED),
        }
        if let (View::Open(_), View::Open(page)) = (was, view) {
            self.page_changed = Some(Instant::now());
            self.motion.fade.jump(0.0);
            self.motion.fade.to(1.0, 28.0);
            let selected = match page {
                Page::Pick(Picking::Surah) => self.m.settings.chapter as f32 - 4.0,
                Page::Pick(Picking::Learn) => self.m.progress.learning.chapter as f32 - 4.0,
                _ => 0.0,
            };
            self.motion.scroll.jump((selected * pages::ROW).max(0.0));
        } else {
            self.motion.fade.jump(1.0);
            self.motion.scroll.jump(0.0);
        }
    }

    fn open(&mut self, page: Page) {
        if self.view == View::Open(Page::Reflect) && page != Page::Reflect {
            self.keep_draft();
        }
        self.m.writing = false;
        self.m.deleting = None;
        self.m.problem = None;
        self.m.asked = None;
        self.m.now = system::now();
        match page {
            Page::Alarm(i) => self.m.from_alarm = Some(i),
            Page::Alarms => self.m.from_alarm = None,
            _ => {}
        }
        if page.searches() {
            self.m.search = Editor::default();
            self.search();
        }
        self.show(View::Open(page));
        if page == Page::Reflect {
            self.quiet();
        }
        if page == Page::Reflect || page.searches() {
            self.take_keyboard();
            self.start_writing();
        }
    }

    fn begin_reading(&mut self) {
        self.announce = false;
        self.waiting = None;
        self.m.timer.hold();
        self.recall();
        self.open(self.m.opening());
        self.recite();
    }

    fn at_the_ayat(&self) -> bool {
        matches!(self.view, View::Open(Page::Read | Page::Learn))
    }

    /// Starts the recitation by itself, for those who asked for that.
    fn recite(&mut self) {
        if self.m.settings.recite && self.m.sound == Sound::Off && self.at_the_ayat() {
            self.listen();
        }
    }

    // --- Chimes ---

    fn ring(&mut self, again: bool) {
        let s = &self.m.settings;
        self.ringer = Ringer::play(s.chime, s.volume, again).ok();
        self.set_timer(HUSH, if again { RING_MS } else { CHIME_MS });
    }

    fn hush(&mut self) {
        if self.ringer.take().is_some() {
            self.stop_timer(HUSH);
        }
    }

    /// Brings back what was written on these ayat before, and any unfinished words.
    fn recall(&mut self) {
        let Load::Ready(p) = &self.m.passage else { return };
        self.m.earlier = self.m.journal.last_on(p.chapter, p.from(), p.to()).cloned();
        self.m.editor = Editor::new(self.m.journal.draft_for(p.chapter, p.from()).unwrap_or_default());
        self.writing_scroll = 0.0;
    }

    /// Opens the page once the time is up and nothing full screen is in the way.
    fn announce(&mut self) {
        if !self.announce || self.cover == Cover::FullScreen || self.locked {
            self.waiting = None;
            return;
        }
        if self.patient && self.view == View::Rest {
            let since = *self.waiting.get_or_insert_with(Instant::now);
            if let Some(ms) = wait_for_a_pause(system::idle_ms(), since.elapsed().as_millis() as u64) {
                return self.set_timer(PAUSE, ms as u32);
            }
        }
        self.waiting = None;
        self.announce = false;
        if self.m.settings.timer_sounds && self.ringer.is_none() && !matches!(self.view, View::Open(p) if p.stays()) {
            self.ring(false);
        }
        match self.view {
            View::Rest => {
                self.gfx.warm();
                self.show(View::Peek);
                self.motion.turn.jump(-std::f32::consts::FRAC_PI_4 * 3.0);
                self.motion.turn.to(0.0, 3.6);
                self.set_timer(PEEK, PEEK_MS);
            }
            View::Open(page) if !page.stays() => self.begin_reading(),
            _ => {}
        }
    }

    fn finish(&mut self) {
        let Load::Ready(p) = &self.m.passage else { return };
        let (first, last, chapter, letters) = (p.from(), p.to(), p.chapter, p.letters());
        self.m.now = system::now();
        self.m.progress.did_read(letters, self.m.today(), chapter, first);
        self.m.progress.read_last = true;
        self.save_progress();
        self.m.settings.chapter = chapter;
        self.m.settings.move_past(last, ayat_in(chapter));
        self.m.completed = (chapter, last) == (114, ayat_in(114));
        if self.m.completed && self.m.settings.length == settings::Length::ByDate {
            self.m.settings.length = settings::Length::default();
        }
        self.save_settings();
        self.m.outcome = None;
        self.m.editor = Editor::default();
        self.m.timer.restart();
        self.quiet();
        self.load_passage();
        self.open(Page::Done);
    }

    /// Someone recited the ayah, or could not yet.
    fn practised(&mut self, knew: bool) {
        let Some(practice) = self.m.practice else { return };
        self.m.now = system::now();
        self.m.outcome = Some(self.m.progress.answer(practice, knew, self.m.today()));
        self.m.progress.read_last = false;
        self.save_progress();
        self.m.timer.restart();
        self.quiet();
        self.load_passage();
        self.open(Page::Done);
    }

    fn save_reflection(&mut self) {
        let Load::Ready(p) = &self.m.passage else { return };
        let body = self.m.editor.text().trim().to_string();
        self.m.problem = match check(&body) {
            Length::TooShort => Some("Write a few words first, or choose Finish.".into()),
            Length::TooLong => Some("This is longer than a Quran.com note can be. Shorten it a little.".into()),
            Length::Good => None,
        };
        self.dirty = true;
        if self.m.problem.is_some() {
            return;
        }
        let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        let reflection = Reflection {
            id: since.as_millis() as u64,
            day: system::today(),
            chapter: p.chapter,
            surah: p.surah.clone(),
            from: p.from(),
            to: p.to(),
            body,
        };
        let mut journal = self.m.journal.clone();
        journal.add(reflection);
        // Only move on once it is safely on disk.
        match store::save(&system::data_dir().join("journal.json"), &journal) {
            Ok(()) => {
                self.m.journal = journal;
                self.m.saved = true;
                self.finish();
            }
            Err(e) => self.m.problem = Some(format!("This could not be saved to disk: {e}. Your words are still here.")),
        }
    }

    fn keep_draft(&mut self) {
        let Load::Ready(p) = &self.m.passage else { return };
        let (chapter, from, text) = (p.chapter, p.from(), self.m.editor.text());
        if text.is_empty() && self.m.journal.draft_for(chapter, from).is_none() {
            return;
        }
        self.m.journal.keep_draft(chapter, from, text);
        self.save_journal();
    }

    /// Before Windows shuts down or the app quits.
    pub fn close(&mut self) {
        self.keep_draft();
        self.quiet();
    }

    fn save_settings(&self) {
        let _ = store::save(&system::data_dir().join("settings.json"), &self.m.settings);
    }

    fn save_progress(&self) {
        let _ = store::save(&system::data_dir().join("progress.json"), &self.m.progress);
    }

    fn save_journal(&self) {
        let _ = store::save(&system::data_dir().join("journal.json"), &self.m.journal);
    }

    // --- Content ---

    /// Gets what the next break is for: the next ayat, or an ayah to memorise.
    fn load_passage(&mut self) {
        let today = self.m.today();
        let (s, progress) = (&self.m.settings, &self.m.progress);
        let memorise = match s.breaks {
            Breaks::Read => false,
            Breaks::Memorise => true,
            Breaks::Both => progress.read_last,
        };
        self.m.practice = memorise.then(|| progress.practice(today));
        let (chapter, ayah, take) = match self.m.practice {
            Some(p) => (p.chapter, p.ayah, Take::ONE),
            None => (s.chapter, s.ayah, s.take(progress, today)),
        };
        let ask = Ask::Passage { chapter, ayah, translation: s.translation, take };
        self.wanted = Some(ask.clone());
        self.net.ask(ask);
        self.quiet();
        self.m.passage = Load::Waiting;
        self.m.tafsir = Load::Waiting;
        self.m.earlier = None;
        self.m.asked = None;
        self.m.peeked.clear();
        self.m.meanings.clear();
    }

    fn load_tafsir(&mut self, p: (u16, u16)) {
        self.m.tafsir = Load::Waiting;
        self.net.ask(Ask::Tafsir { chapter: p.0, ayah: p.1 });
    }

    fn at(&self) -> Option<&Passage> {
        if let Load::Ready(p) = &self.m.passage { Some(p) } else { None }
    }

    pub fn answers(&mut self) {
        while let Some(Answer { ask, got }) = self.net.next() {
            self.dirty = true;
            match (ask, got) {
                (Ask::Chapters, Ok(Got::Chapters(list))) => self.m.chapters = list,
                (ask @ Ask::Passage { .. }, got) => {
                    if Some(&ask) != self.wanted.as_ref() {
                        continue; // Something else was chosen since.
                    }
                    match got {
                        Ok(Got::Passage(p)) => {
                            let at = (p.chapter, p.from());
                            self.m.passage = Load::Ready(p);
                            self.recall();
                            self.load_tafsir(at);
                            self.recite();
                        }
                        Err(why) => self.m.passage = Load::Failed(why),
                        _ => {}
                    }
                }
                (Ask::Tafsir { chapter, ayah }, got) => {
                    if self.at().is_none_or(|p| (p.chapter, p.from()) != (chapter, ayah)) {
                        continue;
                    }
                    match got {
                        Ok(Got::Tafsir(t)) if t.blocks.is_empty() => {
                            self.m.tafsir = Load::Failed(format!("{} has no entry for this ayah.", t.source));
                        }
                        Ok(Got::Tafsir(t)) => self.m.tafsir = Load::Ready(t),
                        Err(why) => self.m.tafsir = Load::Failed(why),
                        _ => {}
                    }
                }
                (Ask::Words { chapter, ayah, .. }, got) => {
                    if self.at().is_some_and(|p| p.chapter == chapter) {
                        let list = match got {
                            Ok(Got::Words(list)) => Load::Ready(list),
                            Err(why) => Load::Failed(why),
                            _ => continue,
                        };
                        self.m.meanings.insert(ayah, list);
                    }
                }
                (Ask::Audio { chapter, from, .. }, got) => {
                    let Some(p) = self.at().filter(|p| (p.chapter, p.from()) == (chapter, from)) else { continue };
                    if self.m.sound != Sound::Loading {
                        continue;
                    }
                    if let Ok(Got::Audio(mut tracks)) = got {
                        for (track, ayah) in tracks.iter_mut().zip(&p.ayat) {
                            // Counted differently, the light would run ahead or fall behind.
                            if track.words.len() != words::split(&ayah.arabic).len() {
                                track.words.clear();
                            }
                        }
                        self.player = Player::play(self.hwnd, &tracks).ok();
                        self.tracks = tracks;
                    }
                    if self.player.is_none() {
                        self.m.sound = Sound::Failed;
                    }
                }
                _ => {}
            }
        }
    }

    // --- The Quran.com account ---

    pub fn account_news(&mut self) {
        while let Some(news) = self.door.next() {
            self.dirty = true;
            (self.m.account, self.m.account_problem) = match news {
                News::SignedIn(name) => (Account::In(name), None),
                News::SignedOut(why) => (Account::Out, why),
            };
        }
    }

    fn sign_in(&mut self) {
        (self.m.account, self.m.account_problem) = if self.door.sign_in() {
            (Account::Waiting, None)
        } else {
            (Account::Out, Some("Windows did not let Wiqaya wait for your browser. Try again.".into()))
        };
    }

    // --- Recitation ---

    fn listen(&mut self) {
        self.m.sound = match (self.m.sound, &self.player) {
            (Sound::Playing(i), Some(p)) => {
                p.pause();
                Sound::Paused(i)
            }
            (Sound::Paused(i), Some(p)) => {
                p.resume();
                self.set_timer(WORD, 100);
                Sound::Playing(i)
            }
            (Sound::Loading, _) => Sound::Loading,
            _ => {
                let Some(p) = self.at() else { return };
                let ask = Ask::Audio { reciter: self.m.settings.reciter, chapter: p.chapter, from: p.from(), to: p.to() };
                self.player = None;
                self.net.ask(ask);
                Sound::Loading
            }
        };
    }

    fn quiet(&mut self) {
        self.player = None;
        self.m.sound = Sound::Off;
        self.m.heard = None;
        self.lit_line = None;
        self.stop_timer(WORD);
    }

    /// Lights the words up to the one being recited, then sleeps until the next one.
    fn follow_words(&mut self) {
        let (Sound::Playing(i), Some(player)) = (self.m.sound, &self.player) else { return };
        let Some(track) = self.tracks.get(i).filter(|t| !t.words.is_empty()) else {
            self.m.heard = None;
            return;
        };
        let (word, until) = match player.at() {
            Ok((now, ms)) if now == i => track.at(ms),
            // Just before an ayah starts, the player still talks about the last one.
            _ => (None, Some(100)),
        };
        let heard = Some(word.map_or(0, |w| w + 1));
        if self.m.heard != heard {
            self.m.heard = heard;
            self.dirty = true;
        }
        if let Some(ms) = until {
            self.set_timer(WORD, ms.clamp(30, 60_000));
        }
    }

    pub fn audio(&mut self, what: usize, at: usize) {
        if self.player.is_none() {
            return;
        }
        self.dirty = true;
        if what == audio::RECITING {
            // An alarm rings until the recitation really starts.
            self.hush();
        }
        match what {
            audio::RECITING if !matches!(self.m.sound, Sound::Paused(_)) => {
                self.m.sound = Sound::Playing(at);
                self.follow_words();
            }
            audio::ENDED => self.quiet(),
            audio::FAILED => {
                self.quiet();
                self.m.sound = Sound::Failed;
            }
            _ => {}
        }
    }

    // --- Actions ---

    fn act(&mut self, action: Action) {
        self.dirty = true;
        match action {
            Action::Go(page) => {
                if self.view == View::Open(page) {
                    self.m.deleting = None;
                } else {
                    self.open(page);
                }
            }
            Action::ReadNow => {
                self.m.saved = false;
                self.begin_reading();
            }
            Action::Pause => self.m.timer.toggle_pause(),
            Action::PutOff => {
                self.quiet();
                self.m.timer.put_off(PUT_OFF_MINUTES * 60_000);
                self.show(View::Rest);
            }
            Action::Skip => {
                self.quiet();
                self.m.timer.restart();
                self.show(View::Rest);
            }
            Action::Word => self.press_word(self.mouse),
            Action::Knew(knew) => self.practised(knew),
            Action::Retry => {
                match self.at().map(|p| (p.chapter, p.from())) {
                    Some(at) => self.load_tafsir(at),
                    None => self.load_passage(),
                }
                if self.m.chapters.is_empty() {
                    self.net.ask(Ask::Chapters);
                }
            }
            Action::Listen => self.listen(),
            Action::Save => self.save_reflection(),
            Action::Finish => {
                self.m.saved = false;
                self.m.editor = Editor::default();
                self.keep_draft();
                self.finish();
            }
            Action::Close => self.show(View::Rest),
            Action::Timer => {
                self.change(|s| s.timer = !s.timer);
                self.m.timer.enable(self.m.settings.timer);
            }
            Action::Every(steps) => {
                self.change(|s| s.step_interval(steps));
                self.m.timer.set_interval(self.m.settings.interval_ms());
            }
            Action::AddAlarm => {
                let new = Alarm::after(system::now());
                self.change(|s| s.alarms.push(new));
                self.open(Page::Alarm(self.m.settings.alarms.len() - 1));
            }
            Action::AlarmOn(i) => self.change(|s| s.alarms[i].on = !s.alarms[i].on),
            Action::Shift(minutes) => self.change_alarm(|a| {
                a.shift(minutes);
                a.on = true;
            }),
            Action::AlarmBy(prayer) => {
                self.change_alarm(|a| a.prayer = prayer);
                if prayer.is_some() && self.m.settings.prayers.home.is_none() {
                    self.open(Page::City);
                }
            }
            Action::Beside(steps) => self.change_alarm(|a| {
                a.shift_beside(steps);
                a.on = true;
            }),
            Action::Settle(i) => {
                if let Some(home) = self.m.found.get(i).cloned() {
                    self.change(|s| s.prayers.move_to(home));
                    self.open(Page::Prayers);
                }
            }
            Action::LateAsr(late) => self.change(|s| s.prayers.late_asr = late),
            Action::Breaks(breaks) => {
                self.change(|s| s.breaks = breaks);
                self.load_passage();
            }
            Action::Until(days) => self.finish_by(self.m.settings.until + days as i64),
            Action::FinishBy(goal) => {
                let today = self.m.today();
                let day = match goal {
                    Goal::Days(n) => Some(today + n - 1),
                    // The last day before Eid.
                    Goal::Fitr => system::next_hijri(10, 1, today).map(|d| d - 1),
                    Goal::Adha => system::next_hijri(12, 10, today).map(|d| d - 1),
                };
                if let Some(day) = day {
                    self.finish_by(day);
                }
            }
            Action::Day(day) => self.change_alarm(|a| a.flip_day(day)),
            Action::DropAlarm => {
                if let View::Open(Page::Alarm(i)) = self.view {
                    self.change(|s| _ = s.alarms.remove(i));
                    self.open(Page::Alarms);
                }
            }
            Action::Take(length) => {
                self.change(|s| s.length = length);
                if length == settings::Length::ByDate && self.m.settings.until <= self.m.today() {
                    self.act(Action::FinishBy(Goal::Days(30)));
                }
                self.load_passage();
            }
            Action::Translate => self.change(|s| s.show_translation = !s.show_translation),
            Action::Recite => self.change(|s| s.recite = !s.recite),
            Action::Chime(chime) => {
                self.change(|s| s.chime = chime);
                self.ring(false);
            }
            Action::Volume(volume) => {
                self.change(|s| s.volume = volume);
                self.ring(false);
            }
            Action::TimerSounds => self.change(|s| s.timer_sounds = !s.timer_sounds),
            Action::Theme(theme) => {
                self.change(|s| s.theme = theme);
                self.gfx.wear(theme);
            }
            Action::TextSize(size) => self.change(|s| s.text_size = size),
            Action::Place(place) => {
                self.change(|s| s.place = place);
                // The pointer stays behind, so leave time to follow the island.
                self.page_changed = Some(Instant::now());
                self.moved_to(crate::hang(self.hwnd, place));
            }
            Action::Shortcut => {
                let on = !self.m.settings.shortcut;
                self.m.shortcut_taken = !system::set_shortcut(self.hwnd, on);
                let on = on && !self.m.shortcut_taken;
                self.change(|s| s.shortcut = on);
            }
            Action::Choose(what, id) => self.choose(what, id),
            Action::StartWithWindows => {
                system::set_starts_with_windows(!self.m.starts_with_windows);
                self.m.starts_with_windows = system::starts_with_windows();
            }
            Action::SignIn => self.sign_in(),
            Action::CancelSignIn => {
                self.door.cancel();
                self.m.account = Account::Out;
            }
            Action::SignOut => {
                self.door.sign_out();
                self.m.account = Account::Out;
            }
            Action::Copy(id) => {
                if let Some(r) = self.m.journal.reflections.iter().find(|r| r.id == id) {
                    system::copy(self.hwnd, &format!("{}\n\n{}", r.title(), r.body));
                }
            }
            Action::AskDelete(id) => self.m.deleting = Some(id),
            Action::Delete(id) => {
                self.m.deleting = None;
                self.m.journal.remove(id);
                self.save_journal();
            }
            Action::Site => system::open_site("https://quran.foundation"),
            Action::Quit => unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, Default::default(), Default::default());
            },
            Action::Write => {
                self.take_keyboard();
                self.start_writing();
            }
        }
    }

    fn change(&mut self, how: impl FnOnce(&mut Settings)) {
        how(&mut self.m.settings);
        // While a button is held down, saving waits for it to be let go.
        if !self.down.is_some_and(Action::repeats) {
            self.save_settings();
        }
    }

    fn change_alarm(&mut self, how: impl FnOnce(&mut Alarm)) {
        if let View::Open(Page::Alarm(i)) = self.view {
            self.change(|s| {
                if let Some(alarm) = s.alarms.get_mut(i) {
                    how(alarm);
                }
            });
        }
    }

    /// Moves the last day of the plan. Today's share is worked out again.
    fn finish_by(&mut self, day: i64) {
        let today = self.m.today();
        self.change(|s| s.plan_until(day, today));
        self.replan();
    }

    fn replan(&mut self) {
        let (chapter, ayah) = (self.m.settings.chapter, self.m.settings.ayah);
        self.m.progress.replan(self.m.today(), chapter, ayah);
        // While a button is held down, this waits for it to be let go.
        if !self.down.is_some_and(Action::repeats) {
            self.save_progress();
            self.load_passage();
        }
    }

    fn choose(&mut self, what: Picking, id: u32) {
        let (chapter, ayah) = ((id / 1_000) as u16, (id % 1_000) as u16);
        match what {
            Picking::Surah => {
                self.change(|s| (s.chapter, s.ayah) = (chapter, ayah));
                self.replan();
                if self.view == View::Open(Page::Plan) {
                    return;
                }
            }
            Picking::Learn => {
                self.m.progress.learn_from(chapter, ayah);
                self.save_progress();
                self.load_passage();
            }
            Picking::Translation => {
                self.change(|s| s.translation = id);
                self.load_passage();
            }
            Picking::Reciter => {
                self.quiet();
                self.change(|s| s.reciter = id);
            }
            Picking::Method => {
                self.change(|s| s.prayers.method = id);
                return self.open(Page::Prayers);
            }
        }
        self.open(Page::Reading);
    }

    // --- Finding something by typing ---

    /// What the keyboard writes into.
    fn field(&mut self) -> &mut Editor {
        if self.searching() { &mut self.m.search } else { &mut self.m.editor }
    }

    fn searching(&self) -> bool {
        matches!(self.view, View::Open(p) if p.searches())
    }

    fn search(&mut self) {
        let text = self.m.search.text();
        self.m.found = if text.trim().is_empty() {
            cities::near(&self.country, (system::CALENDAR.ahead)(self.m.today()), CITIES)
        } else {
            cities::find(&text, "", CITIES)
        };
    }

    /// The Enter key takes the first thing found.
    fn take_first(&mut self) {
        let View::Open(page) = self.view else { return };
        match page {
            Page::City => self.act(Action::Settle(0)),
            Page::Pick(what) => {
                if let Some((chapter, ayah)) = content::find(&self.m.chapters, &self.m.search.text()).first() {
                    self.choose(what, pages::place(*chapter, *ayah));
                }
            }
            _ => {}
        }
    }

    // --- Words ---

    fn word_at(&self, at: (f32, f32)) -> Option<(usize, usize)> {
        self.ayat.iter().find_map(|s| {
            let letter = gfx::inside(&s.layout, at.0 - s.x, at.1 - s.y)?;
            s.words.iter().find(|(_, _, r)| r.contains(&letter)).map(|(ayah, word, _)| (*ayah, *word))
        })
    }

    /// Uncovers a covered word, and tells what any other one means.
    fn press_word(&mut self, at: Option<(f32, f32)>) {
        let first = || self.ayat.first()?.words.first().map(|w| (w.0, w.1));
        let word = if let Some(at) = at { self.word_at(at) } else { first() };
        match word {
            Some((_, word)) if self.m.covered().get(word) == Some(&true) => self.m.peeked.push(word),
            Some(word) if self.m.asked != Some(word) => self.explain(word),
            _ => self.m.asked = None,
        }
    }

    fn explain(&mut self, word: (usize, usize)) {
        self.m.asked = Some(word);
        let Some(p) = self.at() else { return };
        let (chapter, ayah) = (p.chapter, p.ayat[word.0].number);
        if !matches!(self.m.meanings.get(&ayah), Some(Load::Ready(_) | Load::Waiting)) {
            self.m.meanings.insert(ayah, Load::Waiting);
            self.net.ask(Ask::Words { chapter, ayah, language: content::words_language(self.m.settings.translation) });
        }
    }

    /// Moves to the word beside the one whose meaning is shown.
    fn explain_beside(&mut self, by: isize) {
        let all: Vec<_> = self.ayat.iter().flat_map(|s| s.words.iter().map(|w| (w.0, w.1))).collect();
        let now = all.iter().position(|w| Some(*w) == self.m.asked);
        if let Some(word) = now.and_then(|i| all.get(i.checked_add_signed(by)?)) {
            self.explain(*word);
        }
    }

    pub fn menu(&mut self, chosen: Menu) {
        match chosen {
            Menu::Open => self.open_from_outside(),
            Menu::Read => self.act(Action::ReadNow),
            Menu::Pause => self.act(Action::Pause),
            Menu::Quit => self.act(Action::Quit),
        }
    }

    pub fn phase(&self) -> Phase {
        self.m.timer.phase()
    }

    pub fn shortcut(&mut self) {
        if let View::Open(_) = self.view { self.show(View::Rest) } else { self.open_from_outside() }
    }

    /// From the icon by the clock, or from starting Wiqaya a second time.
    pub fn open_from_outside(&mut self) {
        self.hush();
        if self.m.timer.phase() == Phase::Due {
            self.begin_reading();
        } else {
            self.open(Page::Home);
        }
        self.take_keyboard();
    }

    // --- Timers ---

    fn set_timer(&self, id: usize, ms: u32) {
        // Windows may line the slow tick up with other work, which saves power.
        let slack = if id == TICK { 500 } else { 0 };
        unsafe { SetCoalescableTimer(Some(self.hwnd), id, ms, None, slack) };
    }

    fn stop_timer(&self, id: usize) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), id);
        }
    }

    pub fn timer(&mut self, id: usize) {
        if id != TICK && id != CARET {
            self.stop_timer(id);
        }
        match id {
            TICK => self.tick(),
            HOVER_OPEN if self.mouse.is_some() => self.open_by_hand(),
            HOVER_CLOSE => match self.view {
                View::Open(page) if !page.stays() && self.mouse.is_none() && !self.m.writing => self.show(View::Rest),
                _ => {}
            },
            PEEK if self.view == View::Peek => {
                self.begin_reading();
                self.set_timer(FOLD, FOLD_MS);
            }
            FOLD if self.mouse.is_none() && self.at_the_ayat() && self.m.sound == Sound::Off => self.show(View::Rest),
            WORD => self.follow_words(),
            PAUSE => self.look_around(),
            HUSH => self.ringer = None,
            REPEAT => {
                if let Some(action) = self.down.filter(|a| a.repeats())
                    && self.mouse.and_then(|m| self.under(m)) == Some(action)
                {
                    self.act(action);
                    self.set_timer(REPEAT, REPEAT_MS);
                }
            }
            CARET => {
                self.caret_on = !self.caret_on;
                self.dirty = true;
            }
            _ => {}
        }
    }

    fn tick(&mut self) {
        let now = Instant::now();
        let elapsed = (now - std::mem::replace(&mut self.last_tick, now)).as_millis() as u64;
        let before = (self.m.timer.minutes_left(), (self.m.timer.progress() * 120.0) as u32);
        let here = self.trial || someone_is_here(system::idle_ms(), self.locked);
        if self.m.timer.tick(elapsed, here) {
            (self.announce, self.patient) = (true, true);
        }
        if before != (self.m.timer.minutes_left(), (self.m.timer.progress() * 120.0) as u32) {
            self.dirty = true;
        }
        let clock = system::now();
        if clock != self.m.now {
            let new_day = alarm::day(clock) != self.m.today();
            self.m.now = clock;
            // Open pages say how long it is until the next alarm.
            self.dirty |= matches!(self.view, View::Open(_)) && !self.m.settings.alarms.is_empty();
            // A new day brings its own share to read, and ayat that come back.
            if new_day && !matches!(self.view, View::Open(p) if p.stays()) {
                self.load_passage();
            }
        }
        if let Some(ringer) = &mut self.ringer {
            ringer.louder();
        }
        if self.watch.rings(&self.m.settings.alarms, clock, &self.m.sky()) && !matches!(self.view, View::Open(p) if p.stays()) {
            // Over a film it plays once, and the page waits.
            self.ring(self.cover != Cover::FullScreen);
            self.m.timer.hold();
            (self.announce, self.patient) = (true, false);
        }
        if self.renewed.elapsed() > Duration::from_secs(24 * 3600) {
            self.renewed = now;
            self.door.renew();
        }
        self.look_around();
    }

    /// Looks at the window in front, and stays out of its way.
    pub fn look_around(&mut self) {
        let half = (80.0 * self.scale) as i32;
        let cover = system::cover(self.hwnd, &self.monitor, (self.center - half, self.center + half));
        if cover != self.cover {
            self.cover = cover;
            self.dirty = true;
        }
        self.announce();
    }

    pub fn lock(&mut self, locked: bool) {
        self.locked = locked;
        self.last_tick = Instant::now();
        if !locked {
            self.look_around();
        }
    }

    // --- Mouse ---

    fn under(&self, at: (f32, f32)) -> Option<Action> {
        // The last one drawn is on top.
        self.hits.iter().rev().find(|h| h.rect.has(at)).map(|h| h.action)
    }

    fn dip(&self, x: i32, y: i32) -> (f32, f32) {
        (x as f32 / self.scale, y as f32 / self.scale)
    }

    pub fn mouse_move(&mut self, x: i32, y: i32) {
        let at = self.dip(x, y);
        let (w, h) = (self.motion.w.pos, self.motion.h.pos);
        if self.down.is_none() && !Rect::new(CENTER - w / 2.0, 0.0, w, h).has(at) {
            if self.mouse.is_some() {
                self.mouse_leave();
            }
            return;
        }
        if self.mouse.is_none() {
            // Windows also reports the pointer when the island moves under it. That is not a visit.
            if system::idle_ms() > 500 {
                return;
            }
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            unsafe {
                let _ = TrackMouseEvent(&mut track);
            }
            self.stop_timer(HOVER_CLOSE);
            self.hush();
            if self.view == View::Rest {
                self.gfx.warm();
                self.set_timer(HOVER_OPEN, if self.thin() { HOVER_OPEN_THIN_MS } else { HOVER_OPEN_MS });
            }
        }
        let was = self.mouse.and_then(|m| self.under(m));
        self.mouse = Some(at);
        if was != self.under(at) {
            self.dirty = true;
        }
        if self.down == Some(Action::Write) {
            self.point_caret(at, true);
        }
    }

    pub fn mouse_leave(&mut self) {
        self.mouse = None;
        self.dirty = true;
        self.stop_timer(HOVER_OPEN);
        if matches!(self.view, View::Open(p) if !p.stays()) {
            let shrunk = self.page_changed.is_some_and(|t| t.elapsed() < Duration::from_millis(700));
            self.set_timer(HOVER_CLOSE, if shrunk { HOVER_CLOSE_SHRUNK_MS } else { HOVER_CLOSE_MS });
        }
    }

    fn open_by_hand(&mut self) {
        if self.view != View::Rest {
            return;
        }
        if self.m.timer.phase() == Phase::Due {
            self.begin_reading();
        } else {
            self.open(Page::Home);
        }
    }

    pub fn mouse_down(&mut self, x: i32, y: i32, twice: bool) {
        let at = self.dip(x, y);
        self.mouse = Some(at);
        self.ring = None;
        self.dirty = true;
        self.hush();
        match self.view {
            View::Rest => return self.open_by_hand(),
            View::Peek => return self.begin_reading(),
            _ => {}
        }
        self.down = self.under(at);
        if self.down != Some(Action::Word) {
            self.m.asked = None;
        }
        unsafe { SetCapture(self.hwnd) };
        if let Some(action) = self.down.filter(|a| a.repeats()) {
            self.act(action);
            self.set_timer(REPEAT, REPEAT_FIRST_MS);
        }
        if self.down == Some(Action::Write) {
            self.act(Action::Write);
            self.point_caret(at, system::key_down(VK_SHIFT));
            if twice {
                self.field().left(true, false);
                self.field().right(true, true);
            }
        }
    }

    pub fn mouse_up(&mut self, x: i32, y: i32) {
        unsafe {
            let _ = ReleaseCapture();
        }
        self.dirty = true;
        self.stop_timer(REPEAT);
        if let Some(held) = self.down.filter(|a| a.repeats()) {
            self.down = None;
            if let Action::Until(_) = held {
                self.replan();
            }
            return self.save_settings();
        }
        if let Some(down) = self.down.take()
            && down != Action::Write
            && self.under(self.dip(x, y)) == Some(down)
        {
            self.act(down);
        }
    }

    pub fn wheel(&mut self, delta: i32) {
        if let Some(step) = self.mouse.and_then(|m| self.under(m)).and_then(|a| a.turned(delta > 0)) {
            self.act(step);
        } else if self.view != View::Rest && self.scroll_max > 0.0 {
            self.scroll_by(-delta as f32 / 120.0 * 78.0);
        }
    }

    fn scroll_by(&mut self, by: f32) {
        let to = (self.motion.scroll.target + by).clamp(0.0, self.scroll_max);
        self.motion.scroll.to(to, 30.0);
        self.dirty = true;
    }

    pub fn cursor(&self) -> PCWSTR {
        match self.mouse.and_then(|m| self.under(m)) {
            Some(Action::Write) => IDC_IBEAM,
            Some(Action::Word) if self.mouse.and_then(|m| self.word_at(m)).is_none() => IDC_ARROW,
            Some(_) => IDC_HAND,
            None => IDC_ARROW,
        }
    }

    // --- Keyboard ---

    /// Only ever after a click or a menu choice, so typing elsewhere is never interrupted.
    fn take_keyboard(&mut self) {
        unsafe {
            let front = GetForegroundWindow();
            if front != self.hwnd {
                self.before = (!front.is_invalid()).then_some(front);
                let _ = SetForegroundWindow(self.hwnd);
            }
            let _ = SetFocus(Some(self.hwnd));
        }
    }

    fn give_back_keyboard(&mut self) {
        self.stop_writing();
        if let Some(before) = self.before.take() {
            unsafe {
                if GetForegroundWindow() == self.hwnd {
                    let _ = SetForegroundWindow(before);
                }
            }
        }
    }

    fn start_writing(&mut self) {
        self.m.writing = true;
        self.show_caret();
    }

    fn stop_writing(&mut self) {
        self.m.writing = false;
        self.stop_timer(CARET);
        self.dirty = true;
    }

    fn show_caret(&mut self) {
        self.caret_on = true;
        self.set_timer(CARET, unsafe { GetCaretBlinkTime() }.clamp(200, 2_000));
        self.dirty = true;
    }

    pub fn lost_keyboard(&mut self) {
        self.stop_writing();
        self.keep_draft();
        self.ring = None;
        if matches!(self.view, View::Open(p) if !p.stays()) && self.mouse.is_none() {
            self.show(View::Rest);
        }
    }

    fn point_caret(&mut self, at: (f32, f32), select: bool) {
        if let Some(w) = &self.writing {
            let to = gfx::position(&w.layout, at.0 - w.x, at.1 - w.y);
            self.field().place(to, select);
            self.show_caret();
        }
    }

    fn caret_by_lines(&mut self, lines: f32, select: bool) {
        let at = self.field().caret();
        if let Some(w) = &self.writing {
            let (x, y, h) = gfx::caret(&w.layout, at);
            let to = gfx::position(&w.layout, x, y + h * (0.5 + lines));
            self.field().place(to, select);
        }
    }

    fn caret_to_line_edge(&mut self, end: bool, select: bool) {
        let at = self.field().caret();
        if let Some(w) = &self.writing {
            let (_, y, h) = gfx::caret(&w.layout, at);
            let to = gfx::position(&w.layout, if end { 1.0e5 } else { -1.0e5 }, y + h * 0.5);
            self.field().place(to, select);
        }
    }

    /// Returns whether the key meant something here.
    pub fn key(&mut self, key: VIRTUAL_KEY) -> bool {
        let (ctrl, shift) = (system::key_down(VK_CONTROL), system::key_down(VK_SHIFT));
        self.dirty = true;
        self.hush();
        match key {
            VK_ESCAPE if self.m.asked.is_some() => self.m.asked = None,
            VK_ESCAPE => self.show(View::Rest),
            // The next word is to the left.
            VK_LEFT if self.m.asked.is_some() => self.explain_beside(1),
            VK_RIGHT if self.m.asked.is_some() => self.explain_beside(-1),
            VK_TAB => {
                let n = self.hits.len();
                if n > 0 {
                    self.ring = Some(match (self.ring, shift) {
                        (None, false) => 0,
                        (None, true) => n - 1,
                        (Some(i), false) => (i + 1) % n,
                        (Some(i), true) => (i + n - 1) % n,
                    });
                    let on_text = self.ring.is_some_and(|i| self.hits[i].action == Action::Write);
                    if on_text { self.start_writing() } else { self.stop_writing() }
                }
            }
            VK_RETURN if ctrl && self.view == View::Open(Page::Reflect) => self.save_reflection(),
            VK_RETURN if self.m.writing && self.searching() => self.take_first(),
            VK_UP | VK_DOWN | VK_NEXT | VK_PRIOR if self.searching() => {
                let page = if matches!(key, VK_NEXT | VK_PRIOR) { 320.0 } else { 60.0 };
                self.scroll_by(if matches!(key, VK_DOWN | VK_NEXT) { page } else { -page });
            }
            _ if self.m.writing => return self.writing_key(key, ctrl, shift),
            VK_RETURN | VK_SPACE => {
                match self.ring.and_then(|i| self.hits.get(i)).map(|h| h.action) {
                    Some(Action::Word) => self.press_word(None),
                    Some(action) => self.act(action),
                    None => {}
                }
            }
            VK_DOWN => self.scroll_by(60.0),
            VK_UP => self.scroll_by(-60.0),
            VK_NEXT => self.scroll_by(320.0),
            VK_PRIOR => self.scroll_by(-320.0),
            _ => return false,
        }
        true
    }

    fn writing_key(&mut self, key: VIRTUAL_KEY, ctrl: bool, shift: bool) -> bool {
        let e = self.field();
        match key {
            VK_LEFT => e.left(ctrl, shift),
            VK_RIGHT => e.right(ctrl, shift),
            VK_UP => self.caret_by_lines(-1.0, shift),
            VK_DOWN => self.caret_by_lines(1.0, shift),
            VK_HOME if ctrl => e.place(0, shift),
            VK_END if ctrl => e.place(usize::MAX, shift),
            VK_HOME => self.caret_to_line_edge(false, shift),
            VK_END => self.caret_to_line_edge(true, shift),
            VK_BACK => e.backspace(ctrl),
            VK_DELETE => e.delete(ctrl),
            VK_A if ctrl => e.select_all(),
            VK_Z if ctrl && shift => e.redo(),
            VK_Z if ctrl => e.undo(),
            VK_Y if ctrl => e.redo(),
            VK_C | VK_X if ctrl => {
                if let Some(text) = e.selected() {
                    system::copy(self.hwnd, &text);
                    if key == VK_X {
                        self.field().delete(false);
                    }
                }
            }
            VK_V if ctrl => {
                if let Some(text) = system::paste(self.hwnd) {
                    let line = if self.searching() { text.lines().next().unwrap_or("") } else { &text };
                    self.field().insert(line);
                }
            }
            _ => return false,
        }
        self.wrote();
        true
    }

    fn wrote(&mut self) {
        self.m.problem = None;
        self.show_caret();
        if self.searching() {
            self.search();
            self.motion.scroll.jump(0.0);
        }
    }

    /// A typed letter. Letters outside the basic range arrive in two halves.
    pub fn letter(&mut self, unit: u16) {
        if !self.m.writing {
            return;
        }
        let units = match unit {
            0xD800..0xDC00 => {
                self.half_letter = unit;
                return;
            }
            0xDC00..0xE000 => vec![std::mem::take(&mut self.half_letter), unit],
            0x0D if self.searching() => return,
            0x0D => vec![0x0A],
            // Keys handled in `writing_key` also arrive here as control codes.
            0..0x20 | 0x7F => return,
            _ => vec![unit],
        };
        self.field().insert(&String::from_utf16_lossy(&units));
        self.wrote();
    }

    /// Puts an input method's window next to the caret.
    pub fn place_input_method(&mut self) {
        let caret = self.field().caret();
        let Some(w) = &self.writing else { return };
        let (x, y, _) = gfx::caret(&w.layout, caret);
        let form = COMPOSITIONFORM {
            dwStyle: CFS_POINT,
            ptCurrentPos: windows::Win32::Foundation::POINT {
                x: ((w.x + x) * self.scale) as i32,
                y: ((w.y + y) * self.scale) as i32,
            },
            ..Default::default()
        };
        unsafe {
            let ime = ImmGetContext(self.hwnd);
            let _ = ImmSetCompositionWindow(ime, &form);
            let _ = ImmReleaseContext(self.hwnd, ime);
        }
    }
}

fn new_surface(gfx: &Gfx, hwnd: HWND, scale: f32) -> Result<Surface> {
    Surface::new(gfx, hwnd, (WINDOW_W * scale).ceil() as u32, (WINDOW_H * scale).ceil() as u32)
}
