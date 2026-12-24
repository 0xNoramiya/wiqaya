//! How far someone has come: ayat they are memorising, and a plan to finish by a date.

use crate::date::Day;
use crate::settings::Take;
use crate::words::ALL_COVERED;
use serde::{Deserialize, Serialize};

/// Ayat in each surah, and letters in the text the app shows. The letters say how long a reading takes.
#[rustfmt::skip]
const SURAHS: [(u16, u32); 114] = [
    (7, 143), (286, 26346), (200, 15045), (176, 16364), (120, 12261), (165, 12792), (206, 14530), (75, 5425),
    (129, 11141), (109, 7641), (123, 7864), (111, 7324), (43, 3563), (52, 3545), (99, 2890), (128, 7847),
    (111, 6680), (110, 6589), (98, 3961), (135, 5435), (112, 5122), (78, 5330), (118, 4501), (64, 5767),
    (77, 3898), (227, 5654), (93, 4836), (88, 5976), (69, 4353), (60, 3499), (34, 2172), (30, 1571),
    (73, 5786), (54, 3612), (45, 3233), (83, 3076), (182, 3914), (88, 3085), (75, 4881), (85, 5141),
    (54, 3386), (53, 3529), (89, 3635), (59, 1485), (37, 2102), (35, 2684), (38, 2439), (29, 2508),
    (18, 1539), (45, 1512), (60, 1548), (49, 1328), (62, 1438), (55, 1475), (78, 1677), (96, 1763),
    (29, 2553), (22, 2054), (24, 1975), (13, 1564), (14, 967), (11, 771), (11, 804), (18, 1093),
    (12, 1208), (12, 1104), (30, 1354), (52, 1290), (52, 1130), (44, 970), (28, 964), (28, 1114),
    (20, 856), (56, 1040), (40, 681), (31, 1093), (50, 839), (40, 794), (46, 786), (42, 553),
    (29, 434), (19, 333), (36, 757), (25, 447), (22, 470), (17, 254), (19, 297), (26, 383),
    (30, 584), (20, 347), (15, 252), (21, 314), (11, 166), (8, 102), (8, 164), (19, 289),
    (5, 115), (8, 408), (8, 158), (11, 168), (11, 158), (8, 123), (3, 74), (9, 134),
    (5, 97), (4, 78), (7, 114), (3, 43), (6, 99), (3, 80), (5, 81), (4, 47),
    (5, 73), (6, 81),
];
/// Pages in a printed mushaf of the most common kind.
const PAGES: f32 = 604.0;

/// A learned ayah comes back after this many days, and later each time it is still known.
const COMES_BACK: [Day; 6] = [1, 3, 7, 16, 35, 90];

pub fn ayat_in(chapter: u16) -> u16 {
    SURAHS[chapter.clamp(1, 114) as usize - 1].0
}

/// Letters from an ayah to the end of the Quran.
fn letters_left(chapter: u16, ayah: u16) -> u32 {
    let i = chapter.clamp(1, 114) as usize - 1;
    let (ayat, letters) = SURAHS[i];
    let here = letters * (ayat + 1 - ayah.clamp(1, ayat)) as u32 / ayat as u32;
    here + SURAHS[i + 1..].iter().map(|s| s.1).sum::<u32>()
}

pub fn pages(letters: u32) -> f32 {
    letters as f32 * PAGES / SURAHS.iter().map(|s| s.1).sum::<u32>() as f32
}

/// Lines on a page of the Madinah mushaf.
const LINES: f32 = 15.0;

/// An amount of reading, in words.
pub fn pages_label(letters: u32) -> String {
    match pages(letters) {
        p if p < 0.4 => match (p * LINES).round().max(1.0) {
            1.0 => "1 line".into(),
            n => format!("{n} lines"),
        },
        p if p < 0.75 => "half a page".into(),
        p if p < 1.5 => "1 page".into(),
        p => format!("{} pages", p.round()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Learning {
    pub chapter: u16,
    pub ayah: u16,
    /// 0 shows every word, `ALL_COVERED` none.
    pub step: u8,
}

impl Default for Learning {
    fn default() -> Self {
        Self { chapter: 94, ayah: 1, step: 0 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Learned {
    pub chapter: u16,
    pub ayah: u16,
    /// How often in a row it was still known.
    pub times: u8,
    pub since: Day,
    pub back: Day,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Today {
    day: Day,
    /// Letters left in the Quran when the day began.
    left: u32,
    read: u32,
    readings: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Progress {
    pub learning: Learning,
    pub learned: Vec<Learned>,
    /// The last one was an ayah coming back, so a new one is next.
    checked_last: bool,
    /// The last break was for reading, for those who read and memorise in turn.
    pub read_last: bool,
    today: Today,
    /// Readings on each of the last days that had any.
    readings: Vec<u32>,
}

/// What to practise now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Practice {
    pub chapter: u16,
    pub ayah: u16,
    pub step: u8,
    /// The day it was learned, for an ayah that comes back.
    pub learned: Option<Day>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    MoreCovered,
    FewerCovered,
    Again,
    Learned,
    /// Still known, and back after this many days.
    Kept(Day),
    /// Forgotten, so it is learned again.
    Slipped,
}

impl Progress {
    /// Values from a hand-edited or newer file must not break the app.
    pub fn checked(mut self) -> Self {
        let l = &mut self.learning;
        l.chapter = l.chapter.clamp(1, 114);
        l.ayah = l.ayah.clamp(1, ayat_in(l.chapter));
        l.step = l.step.min(ALL_COVERED);
        self.learned.retain(|l| (1..=114).contains(&l.chapter) && (1..=ayat_in(l.chapter)).contains(&l.ayah));
        self
    }

    // --- Memorising ---

    fn coming_back(&self, today: Day) -> Option<&Learned> {
        self.learned.iter().filter(|l| l.back <= today).min_by_key(|l| l.back)
    }

    pub fn back_today(&self, today: Day) -> usize {
        self.learned.iter().filter(|l| l.back <= today).count()
    }

    /// Ayat that come back take turns with the new one, so neither waits for ever.
    pub fn practice(&self, today: Day) -> Practice {
        let l = self.learning;
        match self.coming_back(today).filter(|_| !self.checked_last) {
            Some(b) => Practice { chapter: b.chapter, ayah: b.ayah, step: ALL_COVERED, learned: Some(b.since) },
            None => Practice { chapter: l.chapter, ayah: l.ayah, step: l.step, learned: None },
        }
    }

    pub fn answer(&mut self, practice: Practice, knew: bool, today: Day) -> Outcome {
        self.checked_last = practice.learned.is_some();
        if practice.learned.is_some() {
            let Some(at) = self.learned.iter().position(|l| (l.chapter, l.ayah) == (practice.chapter, practice.ayah))
            else {
                return Outcome::Again;
            };
            let l = &mut self.learned[at];
            l.times = if knew { l.times.saturating_add(1) } else { 0 };
            let days = COMES_BACK[(l.times as usize).min(COMES_BACK.len() - 1)];
            l.back = today + days;
            return if knew { Outcome::Kept(days) } else { Outcome::Slipped };
        }
        let l = &mut self.learning;
        match (knew, l.step) {
            (true, ALL_COVERED) => {
                let (chapter, ayah) = (l.chapter, l.ayah);
                self.learned.retain(|l| (l.chapter, l.ayah) != (chapter, ayah));
                self.learned.push(Learned { chapter, ayah, times: 0, since: today, back: today + COMES_BACK[0] });
                self.move_on();
                Outcome::Learned
            }
            (true, _) => {
                l.step += 1;
                Outcome::MoreCovered
            }
            (false, 0..=1) => Outcome::Again,
            (false, _) => {
                l.step -= 1;
                Outcome::FewerCovered
            }
        }
    }

    fn move_on(&mut self) {
        let l = &mut self.learning;
        l.step = 0;
        if l.ayah < ayat_in(l.chapter) {
            l.ayah += 1;
        } else {
            l.chapter = l.chapter % 114 + 1;
            l.ayah = 1;
        }
    }

    pub fn learn_from(&mut self, chapter: u16, ayah: u16) {
        self.learning = Learning { chapter, ayah: ayah.clamp(1, ayat_in(chapter)), step: 0 };
        self.checked_last = true;
    }

    // --- A plan ---

    fn begin_day(&mut self, today: Day, chapter: u16, ayah: u16) {
        if self.today.day != today {
            if self.today.readings > 0 {
                self.readings.push(self.today.readings);
                let extra = self.readings.len().saturating_sub(7);
                self.readings.drain(..extra);
            }
            self.today = Today { day: today, left: letters_left(chapter, ayah), read: 0, readings: 0 };
        }
    }

    /// Starts the day's share again, for a new date or a new place to read from.
    pub fn replan(&mut self, today: Day, chapter: u16, ayah: u16) {
        self.begin_day(today, chapter, ayah);
        self.today = Today { left: letters_left(chapter, ayah), read: 0, ..self.today };
    }

    pub fn did_read(&mut self, letters: usize, today: Day, chapter: u16, ayah: u16) {
        self.begin_day(today, chapter, ayah);
        self.today.read += letters as u32;
        self.today.readings += 1;
    }

    /// Letters for today, so that the last ones fall on the last day.
    pub fn share(&self, today: Day, until: Day, chapter: u16, ayah: u16) -> u32 {
        let left = if self.today.day == today { self.today.left } else { letters_left(chapter, ayah) };
        left.div_ceil((until - today + 1).max(1) as u32)
    }

    /// How much of today's share is still to be read.
    pub fn share_left(&self, today: Day, until: Day, chapter: u16, ayah: u16) -> u32 {
        let read = if self.today.day == today { self.today.read } else { 0 };
        self.share(today, until, chapter, ayah).saturating_sub(read)
    }

    /// Splits what is left of today's share over the readings still likely to come.
    pub fn take(&self, today: Day, until: Day, chapter: u16, ayah: u16) -> Take {
        // Until there are days to go by.
        const USUAL: u32 = 4;
        let usual = match self.readings.len() as u32 {
            0 => USUAL,
            n => self.readings.iter().sum::<u32>().div_ceil(n),
        };
        let had = if self.today.day == today { self.today.readings } else { 0 };
        let letters = self.share_left(today, until, chapter, ayah) / usual.saturating_sub(had).max(1);
        // Up to about three pages in one sitting.
        Take { ayat: 50, letters: letters.clamp(130, 1_650) as usize }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TODAY: Day = 20_811;

    #[test]
    fn the_table_is_the_whole_quran() {
        assert_eq!(SURAHS.iter().map(|s| s.0 as u32).sum::<u32>(), 6236);
        assert_eq!((ayat_in(1), ayat_in(2), ayat_in(114)), (7, 286, 6));
        assert!((pages(letters_left(1, 1)) - 604.0).abs() < 0.1);
        assert_eq!(letters_left(114, 6), SURAHS[113].1 / 6);
    }

    #[test]
    fn an_ayah_is_learned_step_by_step() {
        let mut p = Progress::default();
        for _ in 0..4 {
            assert_eq!(p.answer(p.practice(TODAY), true, TODAY), Outcome::MoreCovered);
        }
        assert_eq!(p.practice(TODAY).step, ALL_COVERED);
        assert_eq!(p.answer(p.practice(TODAY), false, TODAY), Outcome::FewerCovered);
        assert_eq!(p.answer(p.practice(TODAY), true, TODAY), Outcome::MoreCovered);
        assert_eq!(p.answer(p.practice(TODAY), true, TODAY), Outcome::Learned);
        assert_eq!(p.practice(TODAY), Practice { chapter: 94, ayah: 2, step: 0, learned: None });
        assert_eq!(p.answer(p.practice(TODAY), false, TODAY), Outcome::Again);
    }

    #[test]
    fn learned_ayat_come_back_and_take_turns() {
        let mut p = Progress { learning: Learning { chapter: 112, ayah: 4, step: ALL_COVERED }, ..Default::default() };
        p.answer(p.practice(TODAY), true, TODAY);
        assert_eq!((p.learning.chapter, p.learning.ayah), (113, 1), "on to the next surah");
        assert_eq!(p.back_today(TODAY), 0);
        let back = p.practice(TODAY + 1);
        assert_eq!((back.chapter, back.ayah, back.step, back.learned), (112, 4, ALL_COVERED, Some(TODAY)));
        assert_eq!(p.answer(back, true, TODAY + 1), Outcome::Kept(3));
        assert_eq!(p.practice(TODAY + 4).learned, None, "a new ayah has its turn first");
        p.answer(p.practice(TODAY + 4), true, TODAY + 4);
        let back = p.practice(TODAY + 4);
        assert_eq!(p.answer(back, false, TODAY + 4), Outcome::Slipped);
        assert_eq!(p.learned[0].back, TODAY + 5);
    }

    #[test]
    fn a_plan_reaches_the_end_on_time() {
        let mut p = Progress::default();
        let (mut chapter, mut ayah) = (1, 1);
        let until = TODAY + 29;
        for day in TODAY..=until {
            while p.share_left(day, until, chapter, ayah) > 0 && chapter <= 114 {
                let take = p.take(day, until, chapter, ayah);
                assert!((130..=1_650).contains(&take.letters));
                // Read whole ayat of the surah's average length.
                let (ayat, letters) = SURAHS[chapter as usize - 1];
                let each = (letters / ayat as u32).max(1);
                let n = (take.letters as u32 / each).clamp(1, (ayat + 1 - ayah) as u32);
                p.did_read((n * each) as usize, day, chapter, ayah);
                ayah += n as u16;
                if ayah > ayat {
                    (chapter, ayah) = (chapter + 1, 1);
                }
                if chapter > 114 {
                    break;
                }
            }
            if chapter > 114 {
                assert!(day >= until - 1, "not days early either: {}", until - day);
                return;
            }
        }
        assert!(chapter >= 114, "stopped at {chapter}:{ayah}");
    }

    #[test]
    fn a_late_plan_still_works() {
        let p = Progress::default();
        assert!(p.share(TODAY, TODAY - 5, 114, 1) > 0);
        assert_eq!(pages_label(5), "1 line");
        assert_eq!(pages_label(110), "3 lines");
        assert_eq!(pages_label(300), "half a page");
        assert_eq!(pages_label(550), "1 page");
        assert_eq!(pages_label(11_000), "20 pages");
    }

    #[test]
    fn odd_files_still_load() {
        let p: Progress = serde_json::from_str(r#"{"learning": {"chapter": 500, "ayah": 0, "step": 9}, "learned": [{"chapter": 1, "ayah": 8, "times": 0, "since": 1, "back": 1}]}"#).unwrap();
        let p = p.checked();
        assert_eq!(p.learning, Learning { chapter: 114, ayah: 1, step: ALL_COVERED });
        assert!(p.learned.is_empty());
    }
}
