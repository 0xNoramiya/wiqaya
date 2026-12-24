//! What the app asks the Quran API for, and how the answers are read.
//!
//! Quran text is shown exactly as received. Only surrounding spaces are trimmed.

use crate::settings::Take;
use crate::words::{Meaning, Track};
use serde::{Deserialize, Deserializer};

/// Quran Foundation allows keeping content on a device for a week at most.
pub const KEEP_CONTENT_SECS: u64 = 7 * 24 * 60 * 60;
pub const VERSES_PER_PAGE: u16 = 50;
pub const TAFSIR_ID: u32 = 169;

/// The public API needs no key.
const API: &str = "https://api.quran.com/api/v4";
const AUDIO: &str = "https://audio.qurancdn.com/";

pub struct Choice {
    pub id: u32,
    pub name: &'static str,
}

pub const TRANSLATIONS: &[Choice] = &[
    Choice { id: 85, name: "M.A.S. Abdel Haleem, English" },
    Choice { id: 20, name: "Saheeh International, English" },
    Choice { id: 84, name: "Mufti Taqi Usmani, English" },
    Choice { id: 149, name: "Bridges, Fadel Soliman, English" },
    Choice { id: 19, name: "M. Pickthall, English" },
    Choice { id: 95, name: "A. Maududi, English" },
    Choice { id: 33, name: "Kementerian Agama, Indonesia" },
    Choice { id: 134, name: "King Fahad Complex, Indonesia" },
    Choice { id: 141, name: "The Sabiq Company, Indonesia" },
];

pub const RECITERS: &[Choice] = &[
    Choice { id: 7, name: "Mishari Rashid al-Afasy" },
    Choice { id: 2, name: "AbdulBaset AbdulSamad, Murattal" },
    Choice { id: 1, name: "AbdulBaset AbdulSamad, Mujawwad" },
    Choice { id: 3, name: "Abdur-Rahman as-Sudais" },
    Choice { id: 4, name: "Abu Bakr al-Shatri" },
    Choice { id: 6, name: "Mahmoud Khalil Al-Husary" },
    Choice { id: 9, name: "Mohamed Siddiq al-Minshawi, Murattal" },
    Choice { id: 10, name: "Saud ash-Shuraym" },
];

/// The language for the meaning of single words, to go with a translation.
pub fn words_language(translation: u32) -> &'static str {
    let name = choice_name(TRANSLATIONS, translation);
    if name.ends_with("Indonesia") { "id" } else { "en" }
}

pub fn choice_name(list: &'static [Choice], id: u32) -> &'static str {
    list.iter().find(|c| c.id == id).map_or("Unknown", |c| c.name)
}

// --- Addresses ---

fn page_of(ayah: u16) -> u16 {
    (ayah.max(1) - 1) / VERSES_PER_PAGE + 1
}

pub fn chapters_url() -> String {
    format!("{API}/chapters?language=en")
}

pub fn verses_url(chapter: u16, ayah: u16, translation: u32) -> String {
    format!(
        "{API}/verses/by_chapter/{chapter}?fields=text_uthmani&translations={translation}&words=false&per_page={VERSES_PER_PAGE}&page={}",
        page_of(ayah)
    )
}

pub fn bismillah_url() -> String {
    format!("{API}/verses/by_key/1:1?fields=text_uthmani")
}

pub fn tafsir_url(chapter: u16, ayah: u16) -> String {
    format!("{API}/tafsirs/{TAFSIR_ID}/by_ayah/{chapter}:{ayah}")
}

pub fn words_url(chapter: u16, ayah: u16, language: &str) -> String {
    format!("{API}/verses/by_key/{chapter}:{ayah}?words=true&word_fields=text_uthmani&language={language}")
}

/// `segments` say when each word is recited.
pub fn recitation_url(reciter: u32, chapter: u16, ayah: u16) -> String {
    format!("{API}/recitations/{reciter}/by_chapter/{chapter}?fields=segments&per_page={VERSES_PER_PAGE}&page={}", page_of(ayah))
}

// --- Answers ---

pub type Parsed<T> = Result<T, String>;

fn read<'a, T: Deserialize<'a>>(json: &'a [u8]) -> Parsed<T> {
    serde_json::from_slice(json).map_err(|e| e.to_string())
}

#[derive(Clone, Debug, Deserialize)]
pub struct Chapter {
    pub id: u16,
    #[serde(rename = "name_simple")]
    pub name: String,
    #[serde(rename = "name_arabic")]
    pub arabic: String,
    #[serde(rename = "verses_count")]
    pub ayat: u16,
    pub bismillah_pre: bool,
    /// What the name means.
    #[serde(rename = "translated_name", default, deserialize_with = "inner_name")]
    pub meaning: String,
}

fn inner_name<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    #[derive(Deserialize)]
    struct Name {
        name: String,
    }
    Name::deserialize(d).map(|n| n.name)
}

pub fn parse_chapters(json: &[u8]) -> Parsed<Vec<Chapter>> {
    #[derive(Deserialize)]
    struct Body {
        chapters: Vec<Chapter>,
    }
    let list = read::<Body>(json)?.chapters;
    if list.len() == 114 { Ok(list) } else { Err(format!("expected 114 surahs, got {}", list.len())) }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ayah {
    pub number: u16,
    pub arabic: String,
    pub translation: String,
}

#[derive(Deserialize)]
struct RawVerse {
    #[serde(default)]
    verse_number: u16,
    text_uthmani: String,
    #[serde(default)]
    translations: Vec<RawText>,
}

#[derive(Deserialize)]
struct RawText {
    text: String,
}

pub fn parse_verses(json: &[u8]) -> Parsed<Vec<Ayah>> {
    #[derive(Deserialize)]
    struct Body {
        verses: Vec<RawVerse>,
    }
    Ok(read::<Body>(json)?
        .verses
        .into_iter()
        .map(|v| Ayah {
            number: v.verse_number,
            arabic: v.text_uthmani.trim().to_string(),
            translation: v.translations.first().map(|t| plain(&t.text)).unwrap_or_default(),
        })
        .collect())
}

pub fn parse_bismillah(json: &[u8]) -> Parsed<String> {
    #[derive(Deserialize)]
    struct Body {
        verse: RawVerse,
    }
    Ok(read::<Body>(json)?.verse.text_uthmani.trim().to_string())
}

/// What each word of an ayah means.
pub fn parse_words(json: &[u8]) -> Parsed<Vec<Meaning>> {
    #[derive(Deserialize)]
    struct Body {
        verse: Verse,
    }
    #[derive(Deserialize)]
    struct Verse {
        words: Vec<Word>,
    }
    #[derive(Deserialize)]
    struct Word {
        char_type_name: String,
        translation: Text,
        transliteration: Text,
    }
    #[derive(Deserialize)]
    struct Text {
        text: Option<String>,
    }
    let words = read::<Body>(json)?.verse.words.into_iter().filter(|w| w.char_type_name == "word");
    let clean = |t: Text| plain(&t.text.unwrap_or_default());
    Ok(words.map(|w| Meaning { text: clean(w.translation), sound: clean(w.transliteration) }).collect())
}

/// Where each ayah's recitation is, and when its words are said.
pub fn parse_recitation(json: &[u8]) -> Parsed<Vec<Track>> {
    #[derive(Deserialize)]
    struct Body {
        audio_files: Vec<File>,
    }
    #[derive(Deserialize)]
    struct File {
        verse_key: String,
        url: String,
        #[serde(default)]
        segments: Option<Vec<Vec<Number>>>,
    }
    Ok(read::<Body>(json)?
        .audio_files
        .into_iter()
        .filter_map(|f| {
            let ayah = f.verse_key.split(':').nth(1)?.parse().ok()?;
            let url = if f.url.starts_with("//") {
                format!("https:{}", f.url)
            } else if f.url.starts_with("http") {
                f.url
            } else {
                format!("{AUDIO}{}", f.url)
            };
            Some(Track { ayah, url, words: timing(&f.segments.unwrap_or_default()) })
        })
        .collect())
}

/// Some reciters' numbers arrive as text.
#[derive(Deserialize)]
#[serde(untagged)]
enum Number {
    Digits(u32),
    Text(String),
}

impl Number {
    fn value(&self) -> Option<u32> {
        match self {
            Self::Digits(n) => Some(*n),
            Self::Text(t) => t.parse().ok(),
        }
    }
}

/// From `[place, word, start, end]`, in milliseconds. A word nobody timed gets the moment before the next.
fn timing(segments: &[Vec<Number>]) -> Vec<(u32, u32)> {
    let mut words: Vec<(u32, u32)> = Vec::new();
    for s in segments {
        let [_, word, start, end] = &s[..] else { continue };
        let (Some(word), Some(start), Some(end)) = (word.value(), start.value(), end.value()) else { continue };
        // A word that comes again was already said. No ayah has anywhere near a thousand words.
        if (word as usize) <= words.len() || word > 1_000 {
            continue;
        }
        words.resize(word as usize - 1, (start, start));
        words.push((start, end));
    }
    words
}

// --- Finding a place in the Quran ---

/// Places that match what someone typed: a name or a number, then perhaps an ayah, as in `2:255`.
pub fn find(chapters: &[Chapter], query: &str) -> Vec<(u16, u16)> {
    let numbers: Vec<u16> =
        query.split(|c: char| !c.is_ascii_digit()).filter(|n| !n.is_empty()).map(|n| n.parse().unwrap_or(u16::MAX)).collect();
    let name = squash(query);
    let place = |c: &Chapter, ayah: Option<&u16>| (c.id, ayah.map_or(1, |a| (*a).clamp(1, c.ayat)));
    if name.is_empty() {
        return match numbers[..] {
            [] => chapters.iter().map(|c| place(c, None)).collect(),
            [chapter, ..] => chapters.iter().filter(|c| c.id == chapter).map(|c| place(c, numbers.get(1))).collect(),
        };
    }
    if "ayatalkursi".contains(&name) && name.len() > 3 {
        return vec![(2, 255)];
    }
    let mut found: Vec<(bool, u16, u16)> = chapters
        .iter()
        .filter_map(|c| {
            let own = squash(&c.name);
            let hit = own.contains(&name) || squash(&c.meaning).contains(&name) || c.arabic.contains(query.trim());
            let (chapter, ayah) = place(c, numbers.first());
            // Those that begin with it come first, whether or not `al` was typed.
            let begins = own.starts_with(&name) || squash(c.name.split_once('-').map_or("", |n| n.1)).starts_with(&name);
            hit.then_some((!begins, chapter, ayah))
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, chapter, ayah)| (chapter, ayah)).collect()
}

/// Names are spelled in many ways, so `Yaseen`, `Ya-Sin` and `yasin` become the same.
fn squash(name: &str) -> String {
    let letters: String = name.to_lowercase().chars().filter(|c| c.is_alphabetic()).collect();
    let mut out = String::new();
    for c in letters.replace("ee", "i").replace("oo", "u").chars() {
        if !out.ends_with(c) {
            out.push(c);
        }
    }
    out
}

// --- Tafsir ---

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Heading,
    Paragraph,
    Arabic,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub kind: BlockKind,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct Tafsir {
    pub source: String,
    pub blocks: Vec<Block>,
}

pub fn parse_tafsir(json: &[u8]) -> Parsed<Tafsir> {
    #[derive(Deserialize)]
    struct Body {
        tafsir: Raw,
    }
    #[derive(Deserialize)]
    struct Raw {
        resource_name: String,
        text: String,
    }
    let raw = read::<Body>(json)?.tafsir;
    Ok(Tafsir { source: raw.resource_name, blocks: blocks(&raw.text) })
}

/// Splits tafsir HTML into headings, paragraphs and Arabic quotations.
pub fn blocks(html: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut kind = BlockKind::Paragraph;
    let mut text = String::new();
    let mut flush = |kind: BlockKind, text: &mut String| {
        let clean = tidy(text);
        if !clean.is_empty() {
            out.push(Block { kind, text: clean });
        }
        text.clear();
    };
    walk(html, |piece| match piece {
        Piece::Text(t) => text.push_str(t),
        Piece::Tag { name, closing, attrs } => match name {
            "h1" | "h2" | "h3" | "h4" | "p" | "div" | "br" | "li" => {
                flush(kind, &mut text);
                kind = match (closing, name) {
                    (false, "h1" | "h2" | "h3" | "h4") => BlockKind::Heading,
                    (false, "div") if attrs.contains("arabic") => BlockKind::Arabic,
                    _ => BlockKind::Paragraph,
                };
            }
            _ => {}
        },
    });
    flush(kind, &mut text);
    out
}

/// Text without tags. Footnote markers go too, or they would read as stray numbers.
pub fn plain(html: &str) -> String {
    let mut text = String::new();
    let mut in_footnote = false;
    walk(html, |piece| match piece {
        Piece::Text(t) if !in_footnote => text.push_str(t),
        Piece::Tag { name: "sup", closing, .. } => in_footnote = !closing,
        _ => {}
    });
    tidy(&text)
}

enum Piece<'a> {
    Text(&'a str),
    Tag { name: &'a str, closing: bool, attrs: &'a str },
}

fn walk<'a>(html: &'a str, mut each: impl FnMut(Piece<'a>)) {
    let mut rest = html;
    while let Some(open) = rest.find('<') {
        if open > 0 {
            each(Piece::Text(&rest[..open]));
        }
        let Some(len) = rest[open..].find('>') else {
            each(Piece::Text(&rest[open..]));
            return;
        };
        let inside = &rest[open + 1..open + len];
        let closing = inside.starts_with('/');
        let inside = inside.trim_start_matches('/');
        let end = inside.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(inside.len());
        each(Piece::Tag { name: &inside[..end], closing, attrs: &inside[end..] });
        rest = &rest[open + len + 1..];
    }
    if !rest.is_empty() {
        each(Piece::Text(rest));
    }
}

fn tidy(text: &str) -> String {
    let decoded = if text.contains('&') {
        text.replace("&nbsp;", " ")
            .replace("&quot;", "\"")
            .replace("&#39;", "'")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&")
    } else {
        text.to_string()
    };
    decoded.split_whitespace().collect::<Vec<_>>().join(" ")
}

// --- Passages ---

/// Consecutive ayat read in one sitting.
#[derive(Clone, Debug, PartialEq)]
pub struct Passage {
    pub chapter: u16,
    pub surah: String,
    /// Shown above the first ayah of a surah that opens with it.
    pub bismillah: Option<String>,
    pub ayat: Vec<Ayah>,
}

impl Passage {
    pub fn from(&self) -> u16 {
        self.ayat.first().map_or(1, |a| a.number)
    }

    pub fn to(&self) -> u16 {
        self.ayat.last().map_or(1, |a| a.number)
    }

    pub fn title(&self) -> String {
        title(&self.surah, self.from(), self.to())
    }

    pub fn letters(&self) -> usize {
        self.ayat.iter().map(|a| letters(&a.arabic)).sum()
    }
}

pub fn title(surah: &str, from: u16, to: u16) -> String {
    if from == to { format!("{surah}, ayah {from}") } else { format!("{surah}, ayah {from} to {to}") }
}

fn letters(arabic: &str) -> usize {
    arabic.chars().filter(|c| matches!(c, '\u{621}'..='\u{64A}' | '\u{671}'..='\u{6D3}')).count()
}

/// Takes ayat from `start` until there is enough. Always at least one.
pub fn pick(verses: &[Ayah], start: u16, take: Take) -> Vec<Ayah> {
    let mut total = 0;
    let mut picked: Vec<Ayah> = Vec::new();
    for ayah in verses.iter().filter(|a| a.number >= start) {
        total += letters(&ayah.arabic);
        if !picked.is_empty() && (total > take.letters || picked.len() == take.ayat) {
            break;
        }
        picked.push(ayah.clone());
    }
    picked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words;

    const SHORT: Take = Take { ayat: 5, letters: 130 };

    fn ayah(number: u16, letters: usize) -> Ayah {
        Ayah { number, arabic: "ب".repeat(letters), translation: String::new() }
    }

    #[test]
    fn passages_group_short_ayat_and_keep_long_ones_whole() {
        let v = [ayah(1, 60), ayah(2, 60), ayah(3, 60), ayah(4, 900), ayah(5, 10)];
        let numbers = |start| pick(&v, start, SHORT).iter().map(|a| a.number).collect::<Vec<_>>();
        assert_eq!(numbers(1), [1, 2]);
        assert_eq!(numbers(3), [3]);
        assert_eq!(numbers(4), [4]);
        assert_eq!(numbers(5), [5]);
        assert!(numbers(6).is_empty());
    }

    #[test]
    fn at_most_five_ayat() {
        let v: Vec<_> = (1..=9).map(|n| ayah(n, 3)).collect();
        assert_eq!(pick(&v, 1, SHORT).len(), 5);
    }

    #[test]
    fn footnotes_and_tags_are_removed() {
        assert_eq!(plain("Your Lord<sup foot_note=12>1</sup> has <i>not</i>  left you &amp; me"), "Your Lord has not left you & me");
        assert_eq!(plain("a < b"), "a < b");
    }

    #[test]
    fn tafsir_blocks_keep_their_order_and_kind() {
        let b = blocks("<h2>Title</h2><div class=\"arabic uthmani\">نص</div><p>One <b>two</b></p><p> </p>tail");
        let kinds: Vec<_> = b.iter().map(|b| (b.kind, b.text.as_str())).collect();
        assert_eq!(
            kinds,
            [
                (BlockKind::Heading, "Title"),
                (BlockKind::Arabic, "نص"),
                (BlockKind::Paragraph, "One two"),
                (BlockKind::Paragraph, "tail")
            ]
        );
    }

    #[test]
    fn audio_addresses_are_completed() {
        let json = br#"{"audio_files":[{"verse_key":"93:1","url":"A/1.mp3"},{"verse_key":"93:2","url":"//m.example/2.mp3"},{"verse_key":"93:3","url":"https://x/3.mp3"}]}"#;
        let urls: Vec<_> = parse_recitation(json).unwrap().into_iter().map(|t| (t.ayah, t.url)).collect();
        assert_eq!(
            urls,
            [
                (1, "https://audio.qurancdn.com/A/1.mp3".into()),
                (2, "https://m.example/2.mp3".into()),
                (3, "https://x/3.mp3".into())
            ]
        );
    }

    #[test]
    fn word_times_are_read_whatever_they_look_like() {
        let json = br#"{"audio_files":[{"verse_key":"1:1","url":"a","segments":[[0,1,30,500],[1,3,600,900],[2,3,950,990]]},
            {"verse_key":"1:2","url":"b","segments":[["0","1","0","490"],["1"],["1","2","500","800"]]},{"verse_key":"1:3","url":"c","segments":null}]}"#;
        let words: Vec<_> = parse_recitation(json).unwrap().into_iter().map(|t| t.words).collect();
        assert_eq!(words[0], [(30, 500), (600, 600), (600, 900)]);
        assert_eq!(words[1], [(0, 490), (500, 800)]);
        assert!(words[2].is_empty());
    }

    #[test]
    fn finds_places_the_way_people_type_them() {
        let chapter = |id, name: &str, ayat, meaning: &str| Chapter {
            id,
            name: name.into(),
            arabic: "س".into(),
            ayat,
            bismillah_pre: true,
            meaning: meaning.into(),
        };
        let all = [
            chapter(2, "Al-Baqarah", 286, "The Cow"),
            chapter(18, "Al-Kahf", 110, "The Cave"),
            chapter(36, "Ya-Sin", 83, "Ya Sin"),
            chapter(94, "Ash-Sharh", 8, "The Relief"),
        ];
        assert_eq!(find(&all, "").len(), 4);
        assert_eq!(find(&all, "2:255"), [(2, 255)]);
        assert_eq!(find(&all, "18 10"), [(18, 10)]);
        assert_eq!(find(&all, "94:900"), [(94, 8)], "no further than the last ayah");
        assert_eq!(find(&all, "baqara 255"), [(2, 255)]);
        assert_eq!(find(&all, "yaseen"), [(36, 1)]);
        assert_eq!(find(&all, "the cave"), [(18, 1)]);
        assert_eq!(find(&all, "ayat al kursi"), [(2, 255)]);
        assert!(find(&all, "115").is_empty() && find(&all, "zebra").is_empty());
    }

    #[test]
    fn the_page_holds_the_ayah() {
        assert!(verses_url(2, 50, 85).ends_with("page=1"));
        assert!(verses_url(2, 51, 85).ends_with("page=2"));
        assert!(verses_url(2, 286, 85).ends_with("page=6"));
    }

    /// Reads real answers saved with curl. They are not in the repo, since the content may not be redistributed.
    /// `WIQAYA_API_SAMPLES=<dir> cargo test -- --ignored`
    #[test]
    #[ignore]
    fn real_answers_parse() {
        let dir = std::path::PathBuf::from(std::env::var("WIQAYA_API_SAMPLES").unwrap());
        let file = |n: &str| std::fs::read(dir.join(n)).unwrap();
        assert_eq!(parse_chapters(&file("c.json")).unwrap()[92].name, "Ad-Duhaa");
        let verses = parse_verses(&file("v.json")).unwrap();
        assert_eq!(verses.len(), 11);
        assert!(verses.iter().all(|a| !a.arabic.is_empty() && !a.translation.is_empty()));
        let mut at = 1;
        while at <= 11 {
            let p = pick(&verses, at, SHORT);
            println!("{:?}", p.iter().map(|a| a.number).collect::<Vec<_>>());
            at = p.last().unwrap().number + 1;
        }
        let t = parse_tafsir(&file("t.json")).unwrap();
        assert!(t.blocks.len() > 5 && t.blocks.iter().all(|b| !b.text.contains('<')));
        assert!(t.blocks.iter().any(|b| b.kind == BlockKind::Arabic));
        let times = parse_recitation(&file("ach.json")).unwrap();
        assert_eq!(times.len(), 11);
        for (ayah, t) in verses.iter().zip(&times) {
            assert_eq!(words::split(&ayah.arabic).len(), t.words.len(), "93:{}", t.ayah);
        }
        // Every reciter's words, against the text they recite.
        let long = parse_verses(&file("v2.json")).unwrap();
        for reciter in [1, 2, 3, 4, 6, 7, 9, 10] {
            let times = parse_recitation(&file(&format!("seg2-{reciter}.json"))).unwrap();
            let same = |(a, t): &(&Ayah, &Track)| words::split(&a.arabic).len() == t.words.len();
            let matching = long.iter().zip(&times).filter(same).count();
            println!("reciter {reciter}: words and times agree in {matching} of {}", times.len());
            assert!(times.len() == 50 && matching >= 45);
            assert!(times.iter().all(|t| t.words.is_sorted()), "reciter {reciter}");
        }
        let meanings = parse_words(&file("w-id.json")).unwrap();
        assert_eq!((meanings.len(), meanings[1].text.as_str()), (50, "tidak"));
        assert_eq!(find(&parse_chapters(&file("c.json")).unwrap(), "yaseen"), [(36, 1)]);
        assert!(!parse_bismillah(&file("b.json")).unwrap().is_empty());
    }
}
