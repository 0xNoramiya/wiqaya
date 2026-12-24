use crate::alarm::{self, Alarm};
use crate::date::Day;
use crate::prayer::Prayers;
use crate::progress::Progress;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};

pub const PUT_OFF_MINUTES: u64 = 10;
const MINUTES: std::ops::RangeInclusive<u32> = 5..=240;

/// Named after where each surface and its colours come from.
#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    /// The Blue Quran: gold on indigo parchment.
    #[default]
    Kairouan,
    /// Black ink on burnished paper.
    Mushaf,
    /// Glazed teal tile, white and coral.
    Iznik,
    /// Rose-dyed paper flecked with gold.
    Shiraz,
    /// Black and dim, for a dark room.
    Night,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextSize {
    Small,
    #[default]
    Medium,
    Large,
    Larger,
}

impl TextSize {
    pub fn scale(self) -> f32 {
        match self {
            Self::Small => 0.88,
            Self::Medium => 1.0,
            Self::Large => 1.18,
            Self::Larger => 1.4,
        }
    }
}

/// How much to read at a time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Length {
    One,
    #[default]
    Short,
    Long,
    /// Enough to reach the end of the Quran by `Settings::until`.
    ByDate,
}

/// The most to read at a time. There is always at least one ayah.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Take {
    pub ayat: usize,
    pub letters: usize,
}

impl Take {
    pub const ONE: Take = Take { ayat: 1, letters: 0 };
}

/// What a break is for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Breaks {
    #[default]
    Read,
    Memorise,
    /// One after the other.
    Both,
}

/// Where the island hangs from the top edge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Place {
    Left,
    #[default]
    Middle,
    Right,
}

/// Nature sounds only. Many Muslims avoid bells.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Chime {
    #[default]
    Drops,
    Birds,
    Knock,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Volume {
    Quiet,
    #[default]
    Medium,
    Loud,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Whether time at the screen opens a reading. Alarms work either way.
    pub timer: bool,
    pub every_minutes: u32,
    pub translation: u32,
    pub reciter: u32,
    /// Where the next reading starts.
    pub chapter: u16,
    pub ayah: u16,
    #[serde(deserialize_with = "or_default")]
    pub length: Length,
    /// The last day of a plan to finish the Quran.
    pub until: Day,
    #[serde(deserialize_with = "or_default")]
    pub breaks: Breaks,
    pub show_translation: bool,
    /// The city and schedule for alarms beside a prayer.
    #[serde(deserialize_with = "or_default")]
    pub prayers: Prayers,
    #[serde(deserialize_with = "or_default")]
    pub alarms: Vec<Alarm>,
    #[serde(deserialize_with = "or_default")]
    pub chime: Chime,
    #[serde(deserialize_with = "or_default")]
    pub volume: Volume,
    /// Alarms always sound. The timer only does when asked to.
    pub timer_sounds: bool,
    pub recite: bool,
    #[serde(deserialize_with = "or_default")]
    pub theme: Theme,
    #[serde(deserialize_with = "or_default")]
    pub text_size: TextSize,
    #[serde(deserialize_with = "or_default")]
    pub place: Place,
    /// Whether Ctrl+Alt+W opens the island.
    pub shortcut: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            timer: true,
            every_minutes: 45,
            translation: 85,
            reciter: 7,
            chapter: 93,
            ayah: 1,
            length: Length::default(),
            until: 0,
            breaks: Breaks::default(),
            show_translation: true,
            prayers: Prayers::default(),
            alarms: Vec::new(),
            chime: Chime::default(),
            volume: Volume::default(),
            timer_sounds: false,
            recite: false,
            theme: Theme::default(),
            text_size: TextSize::default(),
            place: Place::default(),
            shortcut: false,
        }
    }
}

/// A choice this version does not know must not cost someone the rest of their settings.
pub(crate) fn or_default<'de, D: Deserializer<'de>, T: DeserializeOwned + Default>(d: D) -> Result<T, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(d)?).unwrap_or_default())
}

impl Settings {
    /// Values from a hand-edited or newer file must not break the app.
    pub fn checked(mut self) -> Self {
        self.every_minutes = self.every_minutes.clamp(*MINUTES.start(), *MINUTES.end());
        self.chapter = self.chapter.clamp(1, 114);
        self.ayah = self.ayah.max(1);
        self.alarms = self.alarms.into_iter().take(alarm::MOST).map(Alarm::checked).collect();
        self
    }

    pub fn interval_ms(&self) -> u64 {
        self.every_minutes as u64 * 60_000
    }

    /// Moves the interval in steps of five minutes.
    pub fn step_interval(&mut self, steps: i32) {
        let to = (self.every_minutes / 5) as i32 * 5 + steps * 5;
        self.every_minutes = to.clamp(*MINUTES.start() as i32, *MINUTES.end() as i32) as u32;
    }

    /// How much to read this time.
    pub fn take(&self, progress: &Progress, today: Day) -> Take {
        match self.length {
            Length::One => Take::ONE,
            Length::Short => Take { ayat: 5, letters: 130 },
            Length::Long => Take { ayat: 10, letters: 320 },
            Length::ByDate => progress.take(today, self.until, self.chapter, self.ayah),
        }
    }

    /// Moves the last day of the plan, which is never before today or more than three years away.
    pub fn plan_until(&mut self, day: Day, today: Day) {
        self.until = day.clamp(today, today + 3 * 365);
    }

    /// Moves past the ayah just read, into the next surah at the end, and from the last back to the first.
    pub fn move_past(&mut self, last_read: u16, ayat_in_surah: u16) {
        if last_read < ayat_in_surah {
            self.ayah = last_read + 1;
        } else {
            self.chapter = self.chapter % 114 + 1;
            self.ayah = 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_moves_on_through_the_quran() {
        let mut s = Settings::default();
        s.move_past(5, 11);
        assert_eq!((s.chapter, s.ayah), (93, 6));
        s.move_past(11, 11);
        assert_eq!((s.chapter, s.ayah), (94, 1));
        s.chapter = 114;
        s.move_past(6, 6);
        assert_eq!((s.chapter, s.ayah), (1, 1));
    }

    #[test]
    fn old_or_odd_files_still_load() {
        let s: Settings = serde_json::from_str(r#"{"chapter": 900, "ayah": 0, "later": true}"#).unwrap();
        let s = s.checked();
        assert_eq!((s.chapter, s.ayah, s.every_minutes), (114, 1, 45));
        assert!(s.timer && s.show_translation);
    }

    #[test]
    fn unknown_choices_do_not_cost_the_rest() {
        let odd = r#"{"theme": "Neon", "text_size": 7, "alarms": [{"minute": "x"}], "chapter": 36, "chime": "Birds"}"#;
        let s: Settings = serde_json::from_str(odd).unwrap();
        assert_eq!((s.theme, s.text_size, s.chapter, s.chime), (Theme::Kairouan, TextSize::Medium, 36, Chime::Birds));
        assert!(s.alarms.is_empty());
        let saved = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&saved).unwrap(), s);
    }

    #[test]
    fn interval_moves_in_fives() {
        let mut s = Settings { every_minutes: 47, ..Settings::default() };
        s.step_interval(1);
        assert_eq!(s.every_minutes, 50);
        s.step_interval(-100);
        assert_eq!(s.every_minutes, 5);
        s.step_interval(100);
        assert_eq!(s.every_minutes, 240);
    }
}
