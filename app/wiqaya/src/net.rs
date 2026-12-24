//! Fetches content on its own thread, so the island never waits for the network.

use crate::web::Web;
use crate::{WM_ANSWER, system};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;
use std::{fs, thread};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use wiqaya_core::content::{self, Chapter, KEEP_CONTENT_SECS, Parsed, Passage, Tafsir};
use wiqaya_core::settings::Take;
use wiqaya_core::words::{Meaning, Track};

#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Chapters,
    Passage { chapter: u16, ayah: u16, translation: u32, take: Take },
    Tafsir { chapter: u16, ayah: u16 },
    Words { chapter: u16, ayah: u16, language: &'static str },
    Audio { reciter: u32, chapter: u16, from: u16, to: u16 },
}

pub enum Got {
    Chapters(Vec<Chapter>),
    Passage(Passage),
    Tafsir(Tafsir),
    Words(Vec<Meaning>),
    Audio(Vec<Track>),
}

pub struct Answer {
    pub ask: Ask,
    pub got: Result<Got, String>,
}

pub struct Net {
    ask: Sender<Ask>,
    answers: Receiver<Answer>,
}

impl Net {
    pub fn start(hwnd: HWND) -> Self {
        let (ask, asks) = channel::<Ask>();
        let (tell, answers) = channel();
        let hwnd = hwnd.0 as isize;
        thread::spawn(move || {
            let source = Source::new();
            for ask in asks {
                let got = source.answer(&ask);
                if tell.send(Answer { ask, got }).is_err() {
                    return;
                }
                unsafe {
                    let _ = PostMessageW(Some(HWND(hwnd as _)), WM_ANSWER, WPARAM(0), LPARAM(0));
                }
            }
        });
        Self { ask, answers }
    }

    pub fn ask(&self, ask: Ask) {
        let _ = self.ask.send(ask);
    }

    pub fn next(&self) -> Option<Answer> {
        self.answers.try_recv().ok()
    }
}

pub struct Source {
    web: Web,
    cache: PathBuf,
}

const UNREADABLE: &str = "The Quran service sent something Wiqaya could not read.";

impl Source {
    pub fn new() -> Self {
        let cache = system::cache_dir();
        let _ = fs::create_dir_all(&cache);
        forget_old(&cache);
        Self { web: Web::new(), cache }
    }

    pub fn answer(&self, ask: &Ask) -> Result<Got, String> {
        match *ask {
            Ask::Chapters => self.read(&content::chapters_url(), content::parse_chapters).map(Got::Chapters),
            Ask::Passage { chapter, ayah, translation, take } => {
                let chapters = self.read(&content::chapters_url(), content::parse_chapters)?;
                let about = &chapters[chapter.clamp(1, 114) as usize - 1];
                let ayah = if ayah > about.ayat { 1 } else { ayah };
                let verses = self.read(&content::verses_url(chapter, ayah, translation), content::parse_verses)?;
                let ayat = content::pick(&verses, ayah, take);
                if ayat.is_empty() {
                    return Err(UNREADABLE.into());
                }
                let bismillah = if ayah == 1 && about.bismillah_pre {
                    Some(self.read(&content::bismillah_url(), content::parse_bismillah)?)
                } else {
                    None
                };
                Ok(Got::Passage(Passage { chapter, surah: about.name.clone(), bismillah, ayat }))
            }
            Ask::Tafsir { chapter, ayah } => {
                self.read(&content::tafsir_url(chapter, ayah), content::parse_tafsir).map(Got::Tafsir)
            }
            Ask::Words { chapter, ayah, language } => {
                self.read(&content::words_url(chapter, ayah, language), content::parse_words).map(Got::Words)
            }
            Ask::Audio { reciter, chapter, from, to } => {
                let mut tracks = self.read(&content::recitation_url(reciter, chapter, from), content::parse_recitation)?;
                tracks.retain(|t| (from..=to).contains(&t.ayah));
                // A gap would light up the wrong ayah.
                if tracks.len() == (to - from + 1) as usize { Ok(Got::Audio(tracks)) } else { Err(UNREADABLE.into()) }
            }
        }
    }

    fn read<T>(&self, url: &str, parse: fn(&[u8]) -> Parsed<T>) -> Result<T, String> {
        let file = self.cache.join(cache_name(url));
        if fresh(&file)
            && let Ok(bytes) = fs::read(&file)
            && let Ok(value) = parse(&bytes)
        {
            return Ok(value);
        }
        let bytes = self.get(url)?;
        let value = parse(&bytes).map_err(|_| UNREADABLE.to_string())?;
        let _ = fs::write(&file, &bytes);
        Ok(value)
    }

    fn get(&self, url: &str) -> Result<Vec<u8>, String> {
        match self.web.get(url) {
            Ok((200, body)) => Ok(body),
            Ok((status, _)) => Err(format!("The Quran service answered with error {status}.")),
            Err(_) => Err("There is no connection to the Quran service.".into()),
        }
    }
}

fn cache_name(url: &str) -> String {
    let tail = url.split("/api/v4/").last().unwrap_or(url);
    let safe: String = tail.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    format!("{safe}.json")
}

fn age(file: &Path) -> Option<Duration> {
    fs::metadata(file).ok()?.modified().ok()?.elapsed().ok()
}

fn fresh(file: &Path) -> bool {
    age(file).is_some_and(|a| a.as_secs() < KEEP_CONTENT_SECS)
}

fn forget_old(cache: &Path) {
    let Ok(files) = fs::read_dir(cache) else { return };
    for file in files.flatten().map(|f| f.path()).filter(|f| f.extension().is_some_and(|e| e == "json")) {
        if !fresh(&file) {
            let _ = fs::remove_file(file);
        }
    }
}
