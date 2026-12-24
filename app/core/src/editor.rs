//! The text being written. Positions are UTF-16 units, which is what DirectWrite and Windows use.

use crate::journal::MAX_UNITS;

#[derive(Clone, Debug, Default)]
pub struct Editor {
    text: Vec<u16>,
    caret: usize,
    anchor: usize,
    undo: Vec<(Vec<u16>, usize)>,
    redo: Vec<(Vec<u16>, usize)>,
    /// Typing in one go undoes in one go.
    typing: bool,
}

const UNDO_STEPS: usize = 200;

fn is_low(u: u16) -> bool {
    (0xDC00..0xE000).contains(&u)
}

fn is_space(u: u16) -> bool {
    matches!(u, 0x20 | 0x09 | 0x0A | 0xA0)
}

impl Editor {
    pub fn new(text: &str) -> Self {
        let text: Vec<u16> = text.encode_utf16().collect();
        let end = text.len();
        Self { text, caret: end, anchor: end, ..Self::default() }
    }

    pub fn units(&self) -> &[u16] {
        &self.text
    }

    pub fn text(&self) -> String {
        String::from_utf16_lossy(&self.text)
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn caret(&self) -> usize {
        self.caret
    }

    /// Start and end of the selection. Equal when nothing is selected.
    pub fn selection(&self) -> (usize, usize) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }

    pub fn selected(&self) -> Option<String> {
        let (a, b) = self.selection();
        (a < b).then(|| String::from_utf16_lossy(&self.text[a..b]))
    }

    /// Puts the caret somewhere, for a click or an up or down key.
    pub fn place(&mut self, at: usize, select: bool) {
        let mut at = at.min(self.text.len());
        if at < self.text.len() && is_low(self.text[at]) {
            at -= 1;
        }
        self.caret = at;
        if !select {
            self.anchor = at;
        }
        self.typing = false;
    }

    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.caret = self.text.len();
        self.typing = false;
    }

    fn before(&self, at: usize) -> usize {
        match at {
            0 => 0,
            1 => 0,
            n if is_low(self.text[n - 1]) => n - 2,
            n => n - 1,
        }
    }

    fn after(&self, at: usize) -> usize {
        match self.text.get(at + 1) {
            Some(&u) if is_low(u) => at + 2,
            _ => (at + 1).min(self.text.len()),
        }
    }

    fn word_before(&self, mut at: usize) -> usize {
        while at > 0 && is_space(self.text[at - 1]) {
            at -= 1;
        }
        while at > 0 && !is_space(self.text[at - 1]) {
            at -= 1;
        }
        at
    }

    fn word_after(&self, mut at: usize) -> usize {
        while at < self.text.len() && !is_space(self.text[at]) {
            at += 1;
        }
        while at < self.text.len() && is_space(self.text[at]) {
            at += 1;
        }
        at
    }

    pub fn left(&mut self, word: bool, select: bool) {
        let (a, b) = self.selection();
        let at = match (a < b && !select, word) {
            (true, _) => a,
            (_, true) => self.word_before(self.caret),
            _ => self.before(self.caret),
        };
        self.place(at, select);
    }

    pub fn right(&mut self, word: bool, select: bool) {
        let (a, b) = self.selection();
        let at = match (a < b && !select, word) {
            (true, _) => b,
            (_, true) => self.word_after(self.caret),
            _ => self.after(self.caret),
        };
        self.place(at, select);
    }

    fn remember(&mut self, typing: bool) {
        if !(typing && self.typing) {
            self.undo.push((self.text.clone(), self.caret));
            if self.undo.len() > UNDO_STEPS {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.typing = typing;
    }

    fn replace(&mut self, a: usize, b: usize, with: &[u16]) {
        self.text.splice(a..b, with.iter().copied());
        self.caret = a + with.len();
        self.anchor = self.caret;
    }

    /// Types or pastes. Text past the note limit is left out.
    pub fn insert(&mut self, text: &str) {
        let (a, b) = self.selection();
        let mut new: Vec<u16> = Vec::new();
        for c in text.replace("\r\n", "\n").replace('\r', "\n").chars() {
            if c != '\n' && c != '\t' && c.is_control() {
                continue;
            }
            if self.text.len() - (b - a) + new.len() + c.len_utf16() > MAX_UNITS {
                break;
            }
            new.extend_from_slice(c.encode_utf16(&mut [0; 2]));
        }
        if new.is_empty() {
            return;
        }
        let one_letter = text.chars().count() == 1 && a == b && !is_space(new[0]);
        self.remember(one_letter);
        self.replace(a, b, &new);
    }

    pub fn backspace(&mut self, word: bool) {
        let (mut a, b) = self.selection();
        if a == b {
            a = if word { self.word_before(b) } else { self.before(b) };
        }
        self.cut_out(a, b);
    }

    pub fn delete(&mut self, word: bool) {
        let (a, mut b) = self.selection();
        if a == b {
            b = if word { self.word_after(a) } else { self.after(a) };
        }
        self.cut_out(a, b);
    }

    fn cut_out(&mut self, a: usize, b: usize) {
        if a < b {
            self.remember(false);
            self.replace(a, b, &[]);
        }
    }

    pub fn undo(&mut self) {
        if let Some((text, caret)) = self.undo.pop() {
            self.redo.push((std::mem::replace(&mut self.text, text), self.caret));
            self.place(caret, false);
        }
    }

    pub fn redo(&mut self) {
        if let Some((text, caret)) = self.redo.pop() {
            self.undo.push((std::mem::replace(&mut self.text, text), self.caret));
            self.place(caret, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_over_a_selection() {
        let mut e = Editor::new("one two");
        e.left(true, true);
        assert_eq!(e.selected().as_deref(), Some("two"));
        e.insert("three");
        assert_eq!(e.text(), "one three");
        assert_eq!(e.selected(), None);
    }

    #[test]
    fn never_splits_an_emoji() {
        let mut e = Editor::new("a🌙b");
        e.left(false, false);
        e.left(false, false);
        assert_eq!(e.caret(), 1);
        e.right(false, false);
        assert_eq!(e.caret(), 3);
        e.place(2, false);
        assert_eq!(e.caret(), 1);
        e.right(false, false);
        e.backspace(false);
        assert_eq!(e.text(), "ab");
    }

    #[test]
    fn undo_takes_back_a_word_not_a_letter() {
        let mut e = Editor::default();
        "hi there".chars().for_each(|c| e.insert(&c.to_string()));
        e.undo();
        assert_eq!(e.text(), "hi ");
        e.redo();
        assert_eq!(e.text(), "hi there");
        e.undo();
        e.undo();
        e.undo();
        assert_eq!(e.text(), "");
        e.undo();
    }

    #[test]
    fn arrow_leaves_a_selection_at_its_edge() {
        let mut e = Editor::new("abcd");
        e.place(1, false);
        e.place(3, true);
        e.left(false, false);
        assert_eq!(e.caret(), 1);
        e.place(3, true);
        e.right(false, false);
        assert_eq!(e.caret(), 3);
    }

    #[test]
    fn line_breaks_are_kept_and_control_characters_are_not() {
        let mut e = Editor::default();
        e.insert("a\r\nb\u{8}\u{1b}c");
        assert_eq!(e.text(), "a\nbc");
    }

    #[test]
    fn stops_at_the_note_limit() {
        let mut e = Editor::default();
        e.insert(&"x".repeat(MAX_UNITS + 5));
        assert_eq!(e.units().len(), MAX_UNITS);
        e.insert("y");
        assert_eq!(e.units().len(), MAX_UNITS);
        e.select_all();
        e.insert("z");
        assert_eq!(e.text(), "z");
        e.backspace(true);
        e.backspace(true);
        e.delete(false);
        assert!(e.is_empty());
    }
}
