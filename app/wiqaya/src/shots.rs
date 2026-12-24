//! `wiqaya --shots <dir>` draws every page into raw images, with real content, for review.

use crate::audio::Ringer;
use crate::gfx::{self, Gfx, Picture, Rect};
use crate::net::{Ask, Got, Source};
use crate::pages::{self, Load, Model, Sound};
use crate::ui::{PAD, Page, Picking, Ui};
use std::path::PathBuf;
use windows::core::Result;
use wiqaya_core::editor::Editor;
use wiqaya_core::journal::Reflection;
use wiqaya_core::alarm::{self, Alarm};
use wiqaya_core::prayer::Prayer;
use wiqaya_core::progress::{Outcome, Practice};
use wiqaya_core::settings::{self, Breaks, Chime, Settings, Take, TextSize, Theme, Volume};
use wiqaya_core::{cities, content, date};
use crate::system;

const SCALE: f32 = 1.5;
const W: f32 = 660.0;
const H: f32 = 680.0;

enum What {
    Rest { thin: bool },
    Peek,
    Page(Page),
}

pub fn take(dir: PathBuf) -> Result<()> {
    std::fs::create_dir_all(&dir).expect("the folder for the images");
    let source = Source::new();
    let load = |settings: Settings| {
        let mut m = crate::app::model(settings);
        let s = &m.settings;
        let take = if s.breaks == Breaks::Memorise { Take::ONE } else { s.take(&m.progress, m.today()) };
        let ask = Ask::Passage { chapter: s.chapter, ayah: s.ayah, translation: s.translation, take };
        let tafsir = Ask::Tafsir { chapter: s.chapter, ayah: s.ayah };
        if let Ok(Got::Chapters(c)) = source.answer(&Ask::Chapters) {
            m.chapters = c;
        }
        m.passage = match source.answer(&ask) {
            Ok(Got::Passage(p)) => Load::Ready(p),
            Err(e) => Load::Failed(e),
            _ => Load::Waiting,
        };
        if let Ok(Got::Tafsir(t)) = source.answer(&tafsir) {
            m.tafsir = Load::Ready(t);
        }
        m
    };
    let spend = |m: &mut Model, minutes: u64| (0..minutes * 12).for_each(|_| _ = m.timer.tick(5_000, true));
    let note = |id, day: &str, body: &str| Reflection {
        id,
        day: day.into(),
        chapter: 93,
        surah: "Ad-Duhaa".into(),
        from: 1,
        to: 5,
        body: body.into(),
    };

    let mut gfx = Gfx::new(Theme::default())?;
    let mut shot = |name: &str, what: What, m: &Model, scroll: f32| -> Result<()> {
        let picture = Picture::new(&gfx, (W * SCALE) as u32, (H * SCALE) as u32)?;
        let theme = m.settings.theme;
        gfx.wear(theme);
        let mut size = (W, H);
        // The first pass finds the size, the second draws the island to fit.
        for _ in 0..2 {
            gfx.begin(&picture.target, SCALE);
            let open = matches!(what, What::Page(_));
            gfx.island(W / 2.0, size.0, size.1, if open { 1.0 } else { 0.0 });
            let mut ui = Ui {
                ink: if open { gfx::palette(theme) } else { gfx::closed(theme) },
                g: &mut gfx,
                hits: Vec::new(),
                mouse: None,
                down: None,
                ring: None,
                clip: Rect::new(0.0, 0.0, W, H),
                scroll,
                scroll_max: 0.0,
                caret_on: true,
                writing_scroll: 0.0,
                writing: None,
                ayat: Vec::new(),
                lit: None,
            };
            size = match what {
                What::Rest { thin } => pages::rest(&mut ui, m, W / 2.0, thin, 1.0),
                What::Peek => pages::peek(&mut ui, m, W / 2.0, 0.0),
                What::Page(p) => {
                    let pw = p.width();
                    (pw, pages::draw(p, &mut ui, m, W / 2.0 - pw / 2.0 + PAD, pw - 2.0 * PAD))
                }
            };
            gfx.end()?;
        }
        std::fs::write(dir.join(format!("{name}.bgra")), picture.pixels()?).expect("writing an image");
        Ok(())
    };

    let mut m = load(Settings::default());
    spend(&mut m, 19);
    shot("01-rest", What::Rest { thin: false }, &m, 0.0)?;
    shot("02-thin", What::Rest { thin: true }, &m, 0.0)?;
    shot("03-peek", What::Peek, &m, 0.0)?;
    shot("04-home", What::Page(Page::Home), &m, 0.0)?;
    shot("05-settings", What::Page(Page::Settings), &m, 0.0)?;
    shot("06-surahs", What::Page(Page::Pick(Picking::Surah)), &m, 89.0 * pages::ROW)?;
    shot("07-journal-empty", What::Page(Page::Journal), &m, 0.0)?;
    m.journal.add(note(1, "2026-03-04", "Sample note. The night is sworn by, right after the morning."));
    m.journal.add(note(2, "2026-12-24", "Sample note. A second reflection, to see two of them on the page with enough words to wrap onto a second line."));
    shot("08-journal", What::Page(Page::Journal), &m, 0.0)?;
    shot("09-read", What::Page(Page::Read), &m, 0.0)?;
    m.sound = Sound::Playing(1);
    shot("10-reciting", What::Page(Page::Read), &m, 0.0)?;
    shot("11-tafsir", What::Page(Page::Tafsir), &m, 0.0)?;
    m.writing = true;
    shot("12-reflect", What::Page(Page::Reflect), &m, 0.0)?;
    m.earlier = m.journal.reflections.first().cloned();
    m.editor = Editor::new("Sample text being written, long enough to wrap onto the next line of the box so the caret can be checked.");
    m.editor.left(true, true);
    shot("13-reflect-again", What::Page(Page::Reflect), &m, 0.0)?;
    m.saved = true;
    shot("14-done", What::Page(Page::Done), &m, 0.0)?;
    m.passage = Load::Failed("There is no connection to the Quran service.".into());
    shot("15-offline", What::Page(Page::Read), &m, 0.0)?;
    let long = load(Settings { chapter: 2, ayah: 282, translation: 33, ..Settings::default() });
    shot("16-long-ayah", What::Page(Page::Read), &long, 0.0)?;
    let opening = load(Settings { chapter: 1, translation: 33, ..Settings::default() });
    shot("17-fatihah", What::Page(Page::Read), &opening, 0.0)?;

    let mut m = load(Settings::default());
    spend(&mut m, 19);
    m.now = alarm::moment(2026, 12, 24, 22, 40);
    let ring = |minute, days, on| Alarm { minute, days, on, prayer: None, beside: 10 };
    shot("18-reading", What::Page(Page::Reading), &m, 0.0)?;
    shot("19-alarms-none", What::Page(Page::Alarms), &m, 0.0)?;
    shot("20-sounds", What::Page(Page::Sounds), &m, 0.0)?;
    m.settings.alarms = vec![ring(5 * 60, alarm::EVERY_DAY, true), ring(12 * 60 + 30, 0b1_1111, true), ring(21 * 60, 0b100_1000, false)];
    shot("21-alarms", What::Page(Page::Alarms), &m, 0.0)?;
    shot("22-alarm", What::Page(Page::Alarm(1)), &m, 0.0)?;
    shot("23-home-alarm", What::Page(Page::Home), &m, 0.0)?;
    m.timer.enable(false);
    shot("24-home-off", What::Page(Page::Home), &m, 0.0)?;
    shot("25-rest-off", What::Rest { thin: false }, &m, 0.0)?;
    let mut m = load(Settings::default());
    spend(&mut m, 19);
    m.sound = Sound::Playing(2);
    m.heard = Some(3);
    for theme in [Theme::Kairouan, Theme::Mushaf, Theme::Iznik, Theme::Shiraz, Theme::Night] {
        m.settings.theme = theme;
        shot(&format!("30-{theme:?}-read"), What::Page(Page::Read), &m, 0.0)?;
        shot(&format!("31-{theme:?}-look"), What::Page(Page::Look), &m, 0.0)?;
        shot(&format!("32-{theme:?}-settings"), What::Page(Page::Settings), &m, 0.0)?;
        shot(&format!("33-{theme:?}-reflect"), What::Page(Page::Reflect), &m, 0.0)?;
        shot(&format!("34-{theme:?}-peek"), What::Peek, &m, 0.0)?;
        shot(&format!("35-{theme:?}-home"), What::Page(Page::Home), &m, 0.0)?;
    }
    m.settings.text_size = TextSize::Larger;
    shot("40-larger", What::Page(Page::Read), &m, 0.0)?;
    m.settings.text_size = TextSize::Small;
    m.settings.show_translation = false;
    shot("41-small-arabic-only", What::Page(Page::Read), &m, 0.0)?;

    // --- Word by word ---
    let mean = |m: &mut Model, ayah: u16| {
        let language = content::words_language(m.settings.translation);
        if let Ok(Got::Words(list)) = source.answer(&Ask::Words { chapter: m.settings.chapter, ayah, language }) {
            m.meanings.insert(ayah, Load::Ready(list));
        }
    };
    let mut m = load(Settings::default());
    m.sound = Sound::Playing(2);
    m.heard = Some(3);
    shot("50-following", What::Page(Page::Read), &m, 0.0)?;
    mean(&mut m, 5);
    m.asked = Some((4, 2));
    shot("51-meaning", What::Page(Page::Read), &m, 0.0)?;
    m.settings.theme = Theme::Mushaf;
    m.asked = Some((0, 0));
    mean(&mut m, 1);
    shot("52-meaning-top", What::Page(Page::Read), &m, 0.0)?;
    let mut m = load(Settings { chapter: 18, ayah: 9, length: settings::Length::Long, translation: 33, ..Settings::default() });
    m.sound = Sound::Playing(1);
    m.heard = Some(4);
    shot("53-long-passage", What::Page(Page::Read), &m, 0.0)?;

    // --- Memorising ---
    let mut m = load(Settings { chapter: 94, breaks: Breaks::Memorise, ..Settings::default() });
    let practice = |step, learned| Some(Practice { chapter: 94, ayah: 1, step, learned });
    m.practice = practice(0, None);
    shot("60-learn-0", What::Page(Page::Learn), &m, 0.0)?;
    shot("61-reading-memorise", What::Page(Page::Reading), &m, 0.0)?;
    m.progress.learned = Vec::new();
    let mut long = load(Settings { chapter: 2, ayah: 255, breaks: Breaks::Memorise, theme: Theme::Iznik, ..Settings::default() });
    for (name, step) in [("62-learn-1", 1), ("63-learn-2", 2), ("64-learn-4", 4)] {
        long.practice = Some(Practice { chapter: 2, ayah: 255, step, learned: None });
        shot(name, What::Page(Page::Learn), &long, 0.0)?;
    }
    long.settings.theme = Theme::Kairouan;
    long.practice = Some(Practice { chapter: 2, ayah: 255, step: 4, learned: Some(date::day(2026, 12, 12)) });
    long.peeked = vec![0, 1, 2, 5];
    long.sound = Sound::Playing(0);
    long.heard = Some(9);
    shot("65-learn-back", What::Page(Page::Learn), &long, 0.0)?;
    for (name, outcome) in [("66-more", Outcome::MoreCovered), ("67-learned", Outcome::Learned), ("68-kept", Outcome::Kept(16))] {
        m.outcome = Some(outcome);
        shot(name, What::Page(Page::Done), &m, 0.0)?;
    }

    // --- A plan ---
    let mut m = load(Settings { chapter: 36, ..Settings::default() });
    spend(&mut m, 19);
    m.settings.length = settings::Length::ByDate;
    let fitr = system::next_hijri(10, 1, m.today()).unwrap_or_default();
    m.settings.until = fitr - 1;
    shot("70-plan", What::Page(Page::Plan), &m, 0.0)?;
    shot("71-reading-plan", What::Page(Page::Reading), &m, 0.0)?;
    shot("72-home-plan", What::Page(Page::Home), &m, 0.0)?;
    shot("73-done-plan", What::Page(Page::Done), &m, 0.0)?;
    m.completed = true;
    shot("74-the-end", What::Page(Page::Done), &m, 0.0)?;

    // --- Prayers ---
    let mut m = load(Settings::default());
    spend(&mut m, 19);
    let beside = |prayer, beside| Alarm { prayer: Some(prayer), beside, ..ring(300, alarm::EVERY_DAY, true) };
    m.settings.alarms = vec![beside(Prayer::Fajr, 10), beside(Prayer::Maghrib, -15), ring(12 * 60 + 30, 0b1_1111, true)];
    shot("80-no-city", What::Page(Page::Alarm(0)), &m, 0.0)?;
    m.writing = true;
    m.found = cities::near("ID", 480, 9);
    shot("81-city", What::Page(Page::City), &m, 0.0)?;
    m.search = Editor::new("kuala");
    m.found = cities::find("kuala", "", 9);
    shot("82-city-typed", What::Page(Page::City), &m, 0.0)?;
    m.search = Editor::new("2:255");
    shot("83-surah-typed", What::Page(Page::Pick(Picking::Surah)), &m, 0.0)?;
    m.writing = false;
    m.settings.prayers.move_to(cities::find("jakarta", "", 1).remove(0));
    shot("84-alarm", What::Page(Page::Alarm(0)), &m, 0.0)?;
    shot("85-alarms", What::Page(Page::Alarms), &m, 0.0)?;
    shot("86-prayers", What::Page(Page::Prayers), &m, 0.0)?;
    shot("87-schedule", What::Page(Page::Pick(Picking::Method)), &m, 0.0)?;
    let day = |d| date::name(d);
    let (winter, summer) = (date::day(2027, 1, 15), date::day(2027, 7, 15));
    let about = format!(
        "Country {}. Ahead of UTC: {} minutes in January, {} in July. Next Eid al-Fitr {}, Eid al-Adha {}, Ramadan {}.\n",
        system::country(),
        (system::CALENDAR.ahead)(winter),
        (system::CALENDAR.ahead)(summer),
        day(fitr),
        system::next_hijri(12, 10, m.today()).map_or("unknown".into(), day),
        system::next_hijri(9, 1, m.today()).map_or("unknown".into(), day),
    );
    std::fs::write(dir.join("calendar.txt"), about).expect("writing the calendar");

    // Silent, but a sound that moves forward is one that plays.
    let mut heard = String::new();
    for chime in [Chime::Drops, Chime::Birds, Chime::Knock] {
        let ringer = Ringer::play(chime, Volume::Quiet, true)?;
        std::thread::sleep(std::time::Duration::from_millis(1500));
        let (at, all) = ringer.at()?;
        heard += &format!("{chime:?} played {at:.1} of {all:.1} seconds\n");
    }
    std::fs::write(dir.join("sounds.txt"), heard).expect("writing the sounds");
    Ok(())
}
