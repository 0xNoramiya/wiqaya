//! Plays the recitation ayah by ayah, telling the window which one is being recited, and rings alarms.

use crate::WM_AUDIO;
use windows::Foundation::{TypedEventHandler, Uri};
use windows::Media::Core::MediaSource;
use windows::Media::Playback::*;
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::{HSTRING, Result, h};
use wiqaya_core::settings::{Chime, Volume};
use wiqaya_core::words::Track;

/// What `WM_AUDIO` carries in its first value. The second is the ayah's place in the passage.
pub const RECITING: usize = 0;
pub const ENDED: usize = 1;
pub const FAILED: usize = 2;

pub struct Player {
    player: MediaPlayer,
    list: MediaPlaybackList,
}

impl Player {
    pub fn play(hwnd: HWND, tracks: &[Track]) -> Result<Self> {
        let hwnd = hwnd.0 as isize;
        let tell = move |what: usize, at: u32| unsafe {
            let _ = PostMessageW(Some(HWND(hwnd as _)), WM_AUDIO, WPARAM(what), LPARAM(at as isize));
        };

        let list = MediaPlaybackList::new()?;
        for track in tracks {
            let source = MediaSource::CreateFromUri(&Uri::CreateUri(&HSTRING::from(&track.url))?)?;
            list.Items()?.Append(&MediaPlaybackItem::Create(&source)?)?;
        }
        list.CurrentItemChanged(&TypedEventHandler::<MediaPlaybackList, CurrentMediaPlaybackItemChangedEventArgs>::new(
            move |list, args| {
                if let (Some(list), Some(args)) = (list.as_ref(), args.as_ref()) {
                    if args.NewItem().is_ok() {
                        tell(RECITING, list.CurrentItemIndex()?);
                    } else if args.Reason()? == MediaPlaybackItemChangedReason::EndOfStream {
                        tell(ENDED, 0);
                    }
                }
                Ok(())
            },
        ))?;
        list.ItemFailed(&TypedEventHandler::new(move |_, _| {
            tell(FAILED, 0);
            Ok(())
        }))?;

        let player = MediaPlayer::new()?;
        // The media keys stay with whatever else is playing.
        player.CommandManager()?.SetIsEnabled(false)?;
        // The review build is driven by scripts, so it stays silent.
        #[cfg(feature = "shots")]
        player.SetIsMuted(true)?;
        player.SetSource(&list)?;
        player.Play()?;
        Ok(Self { player, list })
    }

    /// The ayah being recited, and how many milliseconds into it.
    pub fn at(&self) -> Result<(usize, u32)> {
        let position = self.player.PlaybackSession()?.Position()?.duration / 10_000;
        Ok((self.list.CurrentItemIndex()? as usize, position.max(0) as u32))
    }

    pub fn pause(&self) {
        let _ = self.player.Pause();
    }

    pub fn resume(&self) {
        let _ = self.player.Play();
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.player.Pause();
        let _ = self.player.Close();
    }
}

/// A chime, played once or over and over.
pub struct Ringer {
    player: MediaPlayer,
    full: f64,
    level: f64,
}

impl Ringer {
    pub fn play(chime: Chime, volume: Volume, again: bool) -> Result<Self> {
        let mp3: &[u8] = match chime {
            Chime::Drops => include_bytes!("../../assets/sounds/drops.mp3"),
            Chime::Birds => include_bytes!("../../assets/sounds/birds.mp3"),
            Chime::Knock => include_bytes!("../../assets/sounds/knock.mp3"),
        };
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream)?;
        writer.WriteBytes(mp3)?;
        writer.StoreAsync()?.join()?;
        writer.DetachStream()?;
        stream.Seek(0)?;

        let full = match volume {
            Volume::Quiet => 0.3,
            Volume::Medium => 0.6,
            Volume::Loud => 1.0,
        };
        let player = MediaPlayer::new()?;
        player.CommandManager()?.SetIsEnabled(false)?;
        #[cfg(feature = "shots")]
        player.SetIsMuted(true)?;
        player.SetIsLoopingEnabled(again)?;
        // An alarm starts softly.
        let level = if again { 0.4 } else { 1.0 };
        player.SetVolume(full * level)?;
        player.SetSource(&MediaSource::CreateFromStream(&stream, h!("audio/mpeg"))?)?;
        player.Play()?;
        Ok(Self { player, full, level })
    }

    pub fn louder(&mut self) {
        self.level = (self.level + 0.15).min(1.0);
        let _ = self.player.SetVolume(self.full * self.level);
    }

    /// Seconds played and in all.
    #[cfg(feature = "shots")]
    pub fn at(&self) -> Result<(f32, f32)> {
        let session = self.player.PlaybackSession()?;
        Ok((session.Position()?.duration as f32 / 1e7, session.NaturalDuration()?.duration as f32 / 1e7))
    }
}

impl Drop for Ringer {
    fn drop(&mut self) {
        let _ = self.player.Pause();
        let _ = self.player.Close();
    }
}
