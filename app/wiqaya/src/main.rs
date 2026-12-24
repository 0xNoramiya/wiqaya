//! Wiqaya for Windows: an island at the top of the screen that opens the Quran when your time is up.

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {
    eprintln!("Wiqaya runs on Windows. Build it with `cargo win`.");
}

#[cfg(windows)]
mod account;
#[cfg(windows)]
mod app;
#[cfg(windows)]
mod audio;
#[cfg(windows)]
mod gfx;
#[cfg(windows)]
mod net;
#[cfg(windows)]
mod pages;
#[cfg(all(windows, feature = "shots"))]
mod shots;
#[cfg(windows)]
mod system;
#[cfg(windows)]
mod ui;
#[cfg(windows)]
mod web;

#[cfg(windows)]
pub use island::*;

#[cfg(windows)]
fn main() -> windows::core::Result<()> {
    island::run()
}

#[cfg(windows)]
mod island {
    use crate::app::{App, WINDOW_H, WINDOW_W};
    use crate::system;
    use std::cell::RefCell;
    use windows::Win32::Foundation::*;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::RemoteDesktop::{NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
    use windows::Win32::UI::Controls::WM_MOUSELEAVE;
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY;
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::{PCWSTR, Result, w};
    use wiqaya_core::settings::Place;
    use wiqaya_core::timer::Phase;

    pub const WM_ANSWER: u32 = WM_APP + 1;
    pub const WM_AUDIO: u32 = WM_APP + 2;
    pub const WM_ICON: u32 = WM_APP + 3;
    const WM_FRONT: u32 = WM_APP + 4;
    const WM_OPEN: u32 = WM_APP + 5;
    pub const WM_ACCOUNT: u32 = WM_APP + 6;

    const CLASS: PCWSTR = w!("WiqayaIsland");

    thread_local! {
        static APP: RefCell<Option<App>> = const { RefCell::new(None) };
        static WINDOW: RefCell<HWND> = RefCell::new(HWND::default());
        static TASKBAR_MADE: u32 = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    }

    /// Runs `f` on the app. Windows sends some messages from inside our own calls, while the app is
    /// already in use. None of those matter to it, so they are left to the default handling.
    fn with<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
        APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
    }

    pub fn run() -> Result<()> {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;

            #[cfg(feature = "shots")]
            if let Some(dir) = std::env::args().skip_while(|a| a != "--shots").nth(1) {
                return crate::shots::take(dir.into());
            }

            let _only_one = CreateMutexW(None, false, w!("Local\\WiqayaIsland"))?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                if let Ok(other) = FindWindowW(CLASS, None) {
                    let mut process = 0;
                    GetWindowThreadProcessId(other, Some(&mut process));
                    let _ = AllowSetForegroundWindow(process);
                    let _ = PostMessageW(Some(other), WM_OPEN, WPARAM(0), LPARAM(0));
                }
                return Ok(());
            }

            let module: HINSTANCE = GetModuleHandleW(None)?.into();
            let icon = LoadIconW(Some(module), PCWSTR(1 as _)).unwrap_or_default();
            let class = WNDCLASSW {
                style: CS_DBLCLKS,
                lpfnWndProc: Some(on_message),
                hInstance: module,
                hIcon: icon,
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassW(&class);
            // Clicking the island does not take the keyboard. Only writing does.
            let hwnd = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                CLASS,
                w!("Wiqaya"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(module),
                None,
            )?;
            let app = App::new(hwnd)?;
            APP.with(|a| *a.borrow_mut() = Some(app));
            WINDOW.with(|w| *w.borrow_mut() = hwnd);
            with(App::frame);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            system::show_icon(hwnd, icon);
            let _ = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
            for event in [EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MINIMIZEEND] {
                SetWinEventHook(event, event, None, Some(on_front), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
            }

            until_quit();
            // The graphics have to go before the program's libraries do.
            drop(APP.with(|a| a.borrow_mut().take()));
            Ok(())
        }
    }

    /// Sleeps until something happens. Only while something moves, draws frame after frame.
    unsafe fn until_quit() {
        let mut msg = MSG::default();
        let mut moving = true;
        unsafe {
            loop {
                while moving && PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT {
                        return;
                    }
                    pass_on(&msg);
                }
                if !moving {
                    if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
                        return;
                    }
                    pass_on(&msg);
                }
                moving = with(App::frame).unwrap_or(false);
            }
        }
    }

    unsafe fn pass_on(msg: &MSG) {
        unsafe {
            let _ = TranslateMessage(msg);
            DispatchMessageW(msg);
        }
    }

    /// Where the window ended up.
    pub struct Spot {
        pub scale: f32,
        pub monitor: RECT,
        /// The island's middle on the screen.
        pub center: i32,
        /// The tallest page that fits.
        pub max_h: f32,
    }

    /// Hangs the window from the top edge of the main screen.
    pub fn hang(hwnd: HWND, place: Place) -> Spot {
        let (_, screen, free) = system::main_monitor();
        unsafe {
            // Moving there first gives the window that screen's scale.
            let flags = SWP_NOACTIVATE | SWP_NOZORDER;
            let _ = SetWindowPos(hwnd, None, screen.left, screen.top, 1, 1, flags);
            let scale = GetDpiForWindow(hwnd) as f32 / 96.0;
            let (w, h) = ((WINDOW_W * scale).ceil() as i32, (WINDOW_H * scale).ceil() as i32);
            let x = match place {
                Place::Left => free.left,
                Place::Middle => (free.left + free.right - w) / 2,
                Place::Right => free.right - w,
            };
            let _ = SetWindowPos(hwnd, None, x, free.top, w, h, flags);
            let max_h = ((free.bottom - free.top) as f32 / scale - 40.0).clamp(320.0, 640.0);
            Spot { scale, monitor: screen, center: x + w / 2, max_h }
        }
    }

    unsafe extern "system" fn on_front(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
        let hwnd = WINDOW.with(|w| *w.borrow());
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_FRONT, WPARAM(0), LPARAM(0));
        }
    }

    unsafe extern "system" fn on_message(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        let (x, y) = (lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32);
        let done = match msg {
            WM_TIMER => with(|a| a.timer(wp.0)).is_some(),
            WM_MOUSEMOVE => with(|a| a.mouse_move(x, y)).is_some(),
            WM_MOUSELEAVE => with(App::mouse_leave).is_some(),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => with(|a| a.mouse_down(x, y, msg == WM_LBUTTONDBLCLK)).is_some(),
            WM_LBUTTONUP => with(|a| a.mouse_up(x, y)).is_some(),
            WM_MOUSEWHEEL => with(|a| a.wheel((wp.0 >> 16) as i16 as i32)).is_some(),
            WM_KEYDOWN => with(|a| a.key(VIRTUAL_KEY(wp.0 as u16))).unwrap_or(false),
            WM_CHAR => with(|a| a.letter(wp.0 as u16)).is_some(),
            WM_KILLFOCUS => with(App::lost_keyboard).is_some(),
            WM_ANSWER => with(App::answers).is_some(),
            WM_AUDIO => with(|a| a.audio(wp.0, lp.0 as usize)).is_some(),
            WM_ACCOUNT => with(App::account_news).is_some(),
            WM_FRONT => with(App::look_around).is_some(),
            WM_OPEN => with(App::open_from_outside).is_some(),
            WM_HOTKEY => with(App::shortcut).is_some(),
            WM_IME_STARTCOMPOSITION => {
                with(|a| a.place_input_method());
                false
            }
            WM_WTSSESSION_CHANGE => match wp.0 as u32 {
                WTS_SESSION_LOCK => with(|a| a.lock(true)).is_some(),
                WTS_SESSION_UNLOCK => with(|a| a.lock(false)).is_some(),
                _ => false,
            },
            WM_SETCURSOR => match with(|a| a.cursor()) {
                Some(shape) => unsafe {
                    SetCursor(LoadCursorW(None, shape).ok());
                    return LRESULT(1);
                },
                None => false,
            },
            WM_ICON => {
                match lp.0 as u32 {
                    WM_LBUTTONUP => {
                        with(App::open_from_outside);
                    }
                    WM_RBUTTONUP => {
                        let phase = with(|a| a.phase()).unwrap_or(Phase::Off);
                        if let Some(chosen) = system::menu(hwnd, phase) {
                            with(|a| a.menu(chosen));
                        }
                    }
                    _ => {}
                }
                true
            }
            WM_DPICHANGED | WM_DISPLAYCHANGE => {
                let place = with(|a| a.place()).unwrap_or_default();
                let spot = hang(hwnd, place);
                with(|a| a.moved_to(spot)).is_some()
            }
            WM_ENDSESSION => with(App::close).is_some(),
            WM_CLOSE => unsafe {
                with(App::close);
                let _ = DestroyWindow(hwnd);
                true
            },
            WM_DESTROY => unsafe {
                system::hide_icon(hwnd);
                PostQuitMessage(0);
                true
            },
            // Explorer restarted, and the icon went with it.
            _ if msg == TASKBAR_MADE.with(|m| *m) => unsafe {
                let module: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
                system::show_icon(hwnd, LoadIconW(Some(module), PCWSTR(1 as _)).unwrap_or_default());
                true
            },
            _ => false,
        };
        if done { LRESULT(0) } else { unsafe { DefWindowProcW(hwnd, msg, wp, lp) } }
    }
}
