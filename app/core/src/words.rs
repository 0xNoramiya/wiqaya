//! The words of an ayah: where each one stands, when it is recited, and which ones are covered.

use std::ops::Range;

/// Pause signs and the like stand apart in the text, but belong to the word beside them.
fn is_sign(c: char) -> bool {
    matches!(c, '\u{6D6}'..='\u{6ED}')
}

/// Where each word is, in UTF-16 units. Signs after a word are part of it.
pub fn split(arabic: &str) -> Vec<Range<usize>> {
    let mut words: Vec<Range<usize>> = Vec::new();
    let mut at = 0;
    let mut waiting = None;
    for part in arabic.split(' ') {
        let end = at + part.encode_utf16().count();
        if !part.is_empty() {
            if !part.chars().all(is_sign) {
                words.push(waiting.take().unwrap_or(at)..end);
            } else if let Some(last) = words.last_mut() {
                last.end = end;
            } else {
                // A sign that opens the ayah goes with the first word.
                waiting.get_or_insert(at);
            }
        }
        at = end + 1;
    }
    words
}

/// The last step covers every word.
pub const ALL_COVERED: u8 = 4;

/// Which words are covered at a step. Each step covers the same words as the one before, and some more.
pub fn covered(words: usize, step: u8) -> Vec<bool> {
    // Steps of the golden ratio spread the covered words evenly over the ayah.
    let mut order: Vec<usize> = (0..words).collect();
    order.sort_by(|a, b| {
        let place = |i: &usize| ((i + 1) as f64 * 0.618_033_988_75).fract();
        place(a).total_cmp(&place(b))
    });
    let step = step.min(ALL_COVERED) as usize;
    let n = (words * step).div_ceil(ALL_COVERED as usize);
    let mut covered = vec![false; words];
    order[..n].iter().for_each(|i| covered[*i] = true);
    covered
}

/// What a word means, for someone who presses it.
#[derive(Clone, Debug, PartialEq)]
pub struct Meaning {
    pub text: String,
    /// How it sounds, in Latin letters.
    pub sound: String,
}

/// One ayah's recitation.
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub ayah: u16,
    pub url: String,
    /// When each word starts and ends, in milliseconds. Empty when nobody timed it.
    pub words: Vec<(u32, u32)>,
}

impl Track {
    /// The word being recited, and how long until that changes.
    pub fn at(&self, ms: u32) -> (Option<usize>, Option<u32>) {
        let Some(next) = self.words.iter().position(|(_, end)| ms < *end) else {
            return (self.words.len().checked_sub(1), None);
        };
        let (start, end) = self.words[next];
        if ms >= start {
            (Some(next), Some(end - ms))
        } else {
            // Between two words the last one stays lit, so the light does not flicker.
            (next.checked_sub(1), Some(start - ms))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_belong_to_the_word_beside_them() {
        let text = "\u{6DE} \u{628}\u{64E} \u{62A}\u{62B} \u{6D6} \u{62C}";
        let words = split(text);
        assert_eq!(words, [0..4, 5..9, 10..11]);
        let units: Vec<u16> = text.encode_utf16().collect();
        assert_eq!(String::from_utf16(&units[words[1].clone()]).unwrap(), "\u{62A}\u{62B} \u{6D6}");
        assert!(split("").is_empty());
    }

    #[test]
    fn each_step_covers_more_of_the_same() {
        for n in 0..60 {
            let mut before = covered(n, 0);
            assert!(before.iter().all(|c| !c));
            for step in 1..=ALL_COVERED {
                let now = covered(n, step);
                assert!(before.iter().zip(&now).all(|(b, a)| !b || *a), "{n} words, step {step}");
                before = now;
            }
            assert!(before.iter().all(|c| *c));
        }
        assert_eq!(covered(8, 2).iter().filter(|c| **c).count(), 4);
    }

    #[test]
    fn covered_words_are_spread_out() {
        let c = covered(12, 2);
        let longest = c.split(|c| !c).map(<[bool]>::len).max().unwrap();
        assert!(longest <= 2, "{c:?}");
    }

    #[test]
    fn follows_the_recitation() {
        let t = Track { ayah: 1, url: String::new(), words: vec![(30, 1580), (1590, 2030)] };
        assert_eq!(t.at(0), (None, Some(30)));
        assert_eq!(t.at(30), (Some(0), Some(1550)));
        assert_eq!(t.at(1585), (Some(0), Some(5)));
        assert_eq!(t.at(1600), (Some(1), Some(430)));
        assert_eq!(t.at(9000), (Some(1), None));
        assert_eq!(Track { words: Vec::new(), ..t }.at(5), (None, None));
    }
}
