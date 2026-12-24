//! Reflections, and finding the ones written on these ayat before.

use serde::{Deserialize, Serialize};

/// The limits Quran.com sets on a note, kept here too so any reflection can be saved there later.
pub const MIN_UNITS: usize = 6;
pub const MAX_UNITS: usize = 10_000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reflection {
    /// Unix milliseconds when it was saved.
    pub id: u64,
    /// The local day, `YYYY-MM-DD`.
    pub day: String,
    pub chapter: u16,
    pub surah: String,
    pub from: u16,
    pub to: u16,
    pub body: String,
}

impl Reflection {
    pub fn title(&self) -> String {
        crate::content::title(&self.surah, self.from, self.to)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Draft {
    pub chapter: u16,
    pub from: u16,
    pub body: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Journal {
    /// Oldest first.
    pub reflections: Vec<Reflection>,
    /// Words not saved yet, kept if the page is put away.
    pub draft: Option<Draft>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Length {
    Good,
    TooShort,
    TooLong,
}

pub fn check(body: &str) -> Length {
    match body.trim().encode_utf16().count() {
        n if n < MIN_UNITS => Length::TooShort,
        n if n > MAX_UNITS => Length::TooLong,
        _ => Length::Good,
    }
}

impl Journal {
    pub fn add(&mut self, r: Reflection) {
        self.draft = None;
        self.reflections.push(r);
    }

    pub fn remove(&mut self, id: u64) {
        self.reflections.retain(|r| r.id != id);
    }

    /// The latest reflection that shares an ayah with this passage.
    pub fn last_on(&self, chapter: u16, from: u16, to: u16) -> Option<&Reflection> {
        self.reflections.iter().rev().find(|r| r.chapter == chapter && r.from <= to && r.to >= from)
    }

    pub fn draft_for(&self, chapter: u16, from: u16) -> Option<&str> {
        self.draft.as_ref().filter(|d| d.chapter == chapter && d.from == from).map(|d| d.body.as_str())
    }

    pub fn keep_draft(&mut self, chapter: u16, from: u16, body: String) {
        self.draft = (!body.trim().is_empty()).then_some(Draft { chapter, from, body });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: u64, from: u16, to: u16) -> Reflection {
        Reflection { id, day: "2026-12-24".into(), chapter: 93, surah: "Ad-Duhaa".into(), from, to, body: format!("note {id}") }
    }

    #[test]
    fn earlier_words_come_back_on_any_shared_ayah() {
        let mut j = Journal::default();
        j.add(note(1, 1, 3));
        j.add(note(2, 3, 5));
        assert_eq!(j.last_on(93, 1, 2).unwrap().id, 1);
        assert_eq!(j.last_on(93, 3, 3).unwrap().id, 2, "the latest one wins");
        assert!(j.last_on(93, 6, 8).is_none());
        assert!(j.last_on(94, 1, 3).is_none());
    }

    #[test]
    fn length_counts_utf16_units_like_the_api() {
        assert_eq!(check("  hello "), Length::TooShort);
        assert_eq!(check("hello!"), Length::Good);
        assert_eq!(check("🌙🌙🌙"), Length::Good);
        assert_eq!(check(&"a".repeat(10_001)), Length::TooLong);
    }

    #[test]
    fn drafts_belong_to_their_passage() {
        let mut j = Journal::default();
        j.keep_draft(93, 1, "half a thought".into());
        assert_eq!(j.draft_for(93, 1), Some("half a thought"));
        assert_eq!(j.draft_for(93, 4), None);
        j.keep_draft(93, 1, "  ".into());
        assert!(j.draft.is_none());
    }
}
