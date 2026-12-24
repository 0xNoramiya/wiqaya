//! Small questions and requests to Windows.

use crate::gfx::Rect;
use std::mem::size_of;
use std::path::PathBuf;
use std::{env, ptr};
use windows::Globalization::{Calendar as WinCalendar, CalendarIdentifiers};
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::{GetTimeFormatEx, GetUserDefaultGeoName, TIME_NOSECONDS};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Security::Cryptography::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::{GetLocalTime, GetTickCount};
use windows::Win32::System::Time::TzSpecificLocalTimeToSystemTime;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PCWSTR, w};
use wiqaya_core::alarm::{self, Moment};
use wiqaya_core::date::{self, Day};
use wiqaya_core::prayer::Calendar;
use wiqaya_core::timer::Phase;

/// `WIQAYA_DIR` keeps test runs away from someone's real journal.
fn dir(var: &str, inside: &str) -> PathBuf {
    match env::var_os("WIQAYA_DIR") {
        Some(d) => PathBuf::from(d).join(inside),
        None => PathBuf::from(env::var_os(var).unwrap_or_default()).join("Wiqaya").join(inside),
    }
}

pub fn data_dir() -> PathBuf {
    dir("APPDATA", "")
}

pub fn cache_dir() -> PathBuf {
    dir("LOCALAPPDATA", "cache")
}

/// Encrypted, so it stays on this PC and out of the roaming profile.
pub fn account_file() -> PathBuf {
    dir("LOCALAPPDATA", "account.dat")
}

pub fn today() -> String {
    let t = unsafe { GetLocalTime() };
    date::key(t.wYear, t.wMonth, t.wDay)
}

pub fn now() -> Moment {
    let t = unsafe { GetLocalTime() };
    alarm::moment(t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute)
}

/// A time of day the way this person set Windows to write it.
pub fn clock(minute: u16) -> String {
    // Any valid date does. Only the time is written.
    let t = SYSTEMTIME { wYear: 2026, wMonth: 1, wDay: 1, wHour: minute / 60, wMinute: minute % 60, ..Default::default() };
    let mut out = [0; 40];
    let n = unsafe { GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, Some(&t), PCWSTR::null(), Some(&mut out)) };
    if n > 1 {
        String::from_utf16_lossy(&out[..n as usize - 1])
    } else {
        format!("{:02}:{:02}", minute / 60, minute % 60)
    }
}

/// How this PC's clock and the Umm al-Qura calendar see a day.
pub const CALENDAR: Calendar = Calendar { ahead, ramadan: |day| hijri(day).is_some_and(|(month, _)| month == 9) };

fn noon(day: Day) -> SYSTEMTIME {
    let (y, m, d) = date::parts(day);
    SYSTEMTIME { wYear: y, wMonth: m, wDay: d, wHour: 12, ..Default::default() }
}

/// Minutes ahead of UTC, with summer time where it applies that day.
fn ahead(day: Day) -> i64 {
    let mut utc = SYSTEMTIME::default();
    if unsafe { TzSpecificLocalTimeToSystemTime(None, &noon(day), &mut utc) }.is_err() {
        return 0;
    }
    day * 1440 + 720 - alarm::moment(utc.wYear, utc.wMonth, utc.wDay, utc.wHour, utc.wMinute)
}

/// Month and day in the Umm al-Qura calendar.
fn hijri(day: Day) -> Option<(i32, i32)> {
    let read = || {
        let calendar = WinCalendar::new()?;
        calendar.ChangeCalendarSystem(&CalendarIdentifiers::UmAlQura()?)?;
        // Counted in tenths of a microsecond from 1601.
        let ticks = ((day + 134_774) * 1440 + 720 - ahead(day)) * 600_000_000;
        calendar.SetDateTime(windows::Foundation::DateTime { universal_time: ticks })?;
        windows::core::Result::Ok((calendar.Month()?, calendar.Day()?))
    };
    read().ok()
}

/// The next time a day of the Islamic year comes, after today.
pub fn next_hijri(month: i32, of_month: i32, today: Day) -> Option<Day> {
    (today + 1..today + 390).find(|d| hijri(*d) == Some((month, of_month)))
}

/// The country Windows is set to, in two letters.
pub fn country() -> String {
    let mut code = [0u16; 8];
    let n = unsafe { GetUserDefaultGeoName(&mut code) };
    if n == 3 { String::from_utf16_lossy(&code[..2]) } else { String::new() }
}

pub fn idle_ms() -> u64 {
    // Lets a script play someone who is typing, without touching the real keyboard.
    #[cfg(feature = "shots")]
    if let Some(ms) = std::fs::read_to_string(data_dir().join("idle.txt")).ok().and_then(|t| t.trim().parse().ok()) {
        return ms;
    }
    let mut info = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe {
        if GetLastInputInfo(&mut info).as_bool() { GetTickCount().wrapping_sub(info.dwTime) as u64 } else { 0 }
    }
}

pub fn key_down(key: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(key.0 as i32) < 0 }
}

/// Whether the person turned animations off in Windows.
pub fn animations_off() -> bool {
    let mut on = BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(ptr::from_mut(&mut on).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    !on.as_bool()
}

/// What the window in front means for the island.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cover {
    Clear,
    /// A window reaches the top edge, so the island would sit on its tabs or title bar.
    Under,
    /// A film, a game or a presentation. The island stays out of sight.
    FullScreen,
}

pub fn cover(own: HWND, monitor: &RECT, island: (i32, i32)) -> Cover {
    unsafe {
        if let Ok(QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE) = SHQueryUserNotificationState() {
            return Cover::FullScreen;
        }
        let front = GetForegroundWindow();
        if front.is_invalid() || front == own || !IsWindowVisible(front).as_bool() {
            return Cover::Clear;
        }
        let mut name = [0u16; 64];
        let n = GetClassNameW(front, &mut name).max(0) as usize;
        let shell = ["Progman", "WorkerW", "Shell_TrayWnd", "XamlExplorerHostIslandWindow", "Windows.UI.Core.CoreWindow"];
        if shell.contains(&String::from_utf16_lossy(&name[..n]).as_str()) {
            return Cover::Clear;
        }
        let mut r = RECT::default();
        let bounds = DwmGetWindowAttribute(
            front,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            ptr::from_mut(&mut r).cast(),
            size_of::<RECT>() as u32,
        );
        if bounds.is_err() {
            return Cover::Clear;
        }
        let whole = r.left <= monitor.left && r.top <= monitor.top && r.right >= monitor.right && r.bottom >= monitor.bottom;
        let framed = GetWindowLongW(front, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0;
        if whole && !framed {
            return Cover::FullScreen;
        }
        let (left, right) = island;
        if r.top < monitor.top + 24 && r.bottom > monitor.top && r.left < right && r.right > left {
            return Cover::Under;
        }
        Cover::Clear
    }
}

/// The main monitor: all of it, and the part the taskbar leaves free.
pub fn main_monitor() -> (HMONITOR, RECT, RECT) {
    unsafe {
        let m = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(m, &mut info);
        (m, info.rcMonitor, info.rcWork)
    }
}

/// Only this part of the window takes clicks. The rest belongs to whatever is behind it.
pub fn set_region(hwnd: HWND, r: Rect, scale: f32) {
    let px = |v: f32| (v * scale).round() as i32;
    unsafe {
        let region = CreateRectRgn(px(r.x), px(r.y), px(r.x + r.w), px(r.y + r.h));
        SetWindowRgn(hwnd, Some(region), false);
    }
}

// --- The shortcut ---

/// Ctrl+Alt+W, from anywhere. Returns false when another app has it.
pub fn set_shortcut(hwnd: HWND, on: bool) -> bool {
    unsafe {
        let _ = UnregisterHotKey(Some(hwnd), 1);
        !on || RegisterHotKey(Some(hwnd), 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 'W' as u32).is_ok()
    }
}

// --- Starting with Windows ---

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: PCWSTR = w!("Wiqaya");

pub fn starts_with_windows() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, NAME, RRF_RT_REG_SZ, None, None, None).is_ok() }
}

pub fn set_starts_with_windows(on: bool) {
    unsafe {
        if !on {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME);
        } else if let Ok(exe) = env::current_exe() {
            let command: Vec<u16> = format!("\"{}\"\0", exe.display()).encode_utf16().collect();
            let _ = RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                NAME,
                REG_SZ.0,
                Some(command.as_ptr().cast()),
                (command.len() * 2) as u32,
            );
        }
    }
}

// --- Clipboard ---

pub fn copy(hwnd: HWND, text: &str) {
    let units: Vec<u16> = text.replace('\n', "\r\n").encode_utf16().chain([0]).collect();
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        if let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2) {
            let to = GlobalLock(memory).cast::<u16>();
            if !to.is_null() {
                ptr::copy_nonoverlapping(units.as_ptr(), to, units.len());
                let _ = GlobalUnlock(memory);
                // Windows owns the memory once this succeeds.
                let _ = SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(memory.0)));
            }
        }
        let _ = CloseClipboard();
    }
}

pub fn paste(hwnd: HWND) -> Option<String> {
    unsafe {
        OpenClipboard(Some(hwnd)).ok()?;
        let text = GetClipboardData(CF_UNICODETEXT.0 as u32).ok().and_then(|h| {
            let memory = HGLOBAL(h.0);
            let from = GlobalLock(memory).cast::<u16>();
            if from.is_null() {
                return None;
            }
            let units = std::slice::from_raw_parts(from, GlobalSize(memory) / 2);
            let end = units.iter().position(|u| *u == 0).unwrap_or(units.len());
            let text = String::from_utf16_lossy(&units[..end]);
            let _ = GlobalUnlock(memory);
            Some(text)
        });
        let _ = CloseClipboard();
        text
    }
}

// --- Secrets ---

pub fn random() -> Option<[u8; 32]> {
    let mut bytes = [0; 32];
    unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG).is_ok().then_some(bytes) }
}

pub fn sha256(text: &str) -> Option<[u8; 32]> {
    let mut hash = [0; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, text.as_bytes(), &mut hash).is_ok().then_some(hash) }
}

/// Encrypts so that only this Windows user, on this PC, can read it again.
pub fn lock(plain: &[u8]) -> Option<Vec<u8>> {
    convert(plain, |from, to| unsafe {
        CryptProtectData(from, PCWSTR::null(), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, to)
    })
}

pub fn unlock(locked: &[u8]) -> Option<Vec<u8>> {
    convert(locked, |from, to| unsafe { CryptUnprotectData(from, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, to) })
}

type Blob = CRYPT_INTEGER_BLOB;

fn convert(bytes: &[u8], how: impl Fn(&Blob, &mut Blob) -> windows::core::Result<()>) -> Option<Vec<u8>> {
    let from = Blob { cbData: bytes.len() as u32, pbData: bytes.as_ptr().cast_mut() };
    let mut to = Blob::default();
    how(&from, &mut to).ok()?;
    unsafe {
        let out = std::slice::from_raw_parts(to.pbData, to.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(to.pbData.cast())));
        Some(out)
    }
}

// --- The browser ---

#[cfg(not(feature = "shots"))]
pub fn open_site(url: &str) {
    unsafe {
        ShellExecuteW(None, w!("open"), &windows::core::HSTRING::from(url), None, None, SW_SHOWNORMAL);
    }
}

/// Scripts play the browser themselves, so the review build only notes the address.
#[cfg(feature = "shots")]
pub fn open_site(url: &str) {
    let _ = std::fs::write(data_dir().join("opened.txt"), url);
}

// --- The icon by the clock ---

fn icon(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, ..Default::default() }
}

pub fn show_icon(hwnd: HWND) {
    // Asked for by size, because Windows would otherwise shrink a larger one.
    let image = unsafe {
        let module: Option<HINSTANCE> = GetModuleHandleW(None).ok().map(Into::into);
        let (w, h) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
        LoadImageW(module, PCWSTR(1 as _), IMAGE_ICON, w, h, LR_SHARED).map(|i| HICON(i.0)).unwrap_or_default()
    };
    let mut data = icon(hwnd);
    data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    data.uCallbackMessage = crate::WM_ICON;
    data.hIcon = image;
    for (to, from) in data.szTip.iter_mut().zip("Wiqaya".encode_utf16()) {
        *to = from;
    }
    unsafe {
        let _ = Shell_NotifyIconW(NIM_ADD, &data);
    }
}

pub fn hide_icon(hwnd: HWND) {
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &icon(hwnd));
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Menu {
    Open,
    Read,
    Pause,
    Quit,
}

/// Runs its own message loop until something is chosen, so nothing may be borrowed while it is open.
pub fn menu(hwnd: HWND, phase: Phase) -> Option<Menu> {
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        let items = [
            (Menu::Open, w!("Open Wiqaya")),
            (Menu::Read, w!("Read now")),
            (Menu::Pause, if phase == Phase::Paused { w!("Resume timer") } else { w!("Pause timer") }),
            (Menu::Quit, w!("Quit")),
        ];
        for (i, (_, label)) in items.iter().enumerate() {
            let _ = AppendMenuW(menu, MF_STRING, i + 1, *label);
        }
        if !matches!(phase, Phase::Running | Phase::Paused) {
            let _ = EnableMenuItem(menu, 3, MF_BYCOMMAND | MF_GRAYED);
        }
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        // Without this the menu would not close when clicking elsewhere.
        let _ = SetForegroundWindow(hwnd);
        let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_BOTTOMALIGN, at.x, at.y, None, hwnd, None);
        let _ = DestroyMenu(menu);
        items.get((chosen.0 as usize).wrapping_sub(1)).map(|(m, _)| *m)
    }
}
