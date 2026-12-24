//! The Quran.com account: signing in through the browser, staying signed in, and signing out.

use crate::web::Web;
use crate::{WM_ACCOUNT, system};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};
use std::{fs, thread};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use wiqaya_core::signin::{self, Account, Attempt, Callback};
use wiqaya_core::store;

/// Long enough to make a new Quran.com account and confirm its email.
const PATIENCE: Duration = Duration::from_secs(15 * 60);

/// A renewal token works only once, so only one thread at a time may touch the account.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

pub enum News {
    SignedIn(String),
    /// With the reason, unless it was the person's own choice.
    SignedOut(Option<String>),
}

pub struct Door {
    hwnd: isize,
    tell: Sender<News>,
    news: Receiver<News>,
    waiting: Option<Arc<AtomicBool>>,
}

#[cfg(feature = "shots")]
pub const PRETEND_SERVICE: &str = "http://127.0.0.1:8765";

fn client() -> &'static str {
    #[cfg(feature = "shots")]
    if std::env::var_os("WIQAYA_PRETEND").is_some() {
        return "pretend-client";
    }
    signin::CLIENT_ID
}

fn service() -> &'static str {
    #[cfg(feature = "shots")]
    if std::env::var_os("WIQAYA_PRETEND").is_some() {
        return PRETEND_SERVICE;
    }
    signin::SERVICE
}

/// Without a client ID there is nothing to sign in to.
pub fn offered() -> bool {
    !client().is_empty()
}

/// Who is signed in, if anyone.
pub fn name() -> Option<String> {
    load().map(|a| a.name)
}

impl Door {
    pub fn new(hwnd: HWND) -> Self {
        let (tell, news) = channel();
        Self { hwnd: hwnd.0 as isize, tell, news, waiting: None }
    }

    pub fn next(&self) -> Option<News> {
        self.news.try_recv().ok()
    }

    /// Runs on its own thread, and tells the island when there is something to say.
    fn aside(&self, work: impl FnOnce() -> Option<News> + Send + 'static) {
        let (hwnd, tell) = (self.hwnd, self.tell.clone());
        thread::spawn(move || {
            if let Some(news) = work() {
                let _ = tell.send(news);
                unsafe {
                    let _ = PostMessageW(Some(HWND(hwnd as _)), WM_ACCOUNT, WPARAM(0), LPARAM(0));
                }
            }
        });
    }

    /// Opens Quran.com in the browser and listens for it to come back. Returns whether that worked.
    pub fn sign_in(&mut self) -> bool {
        self.cancel();
        let Some((attempt, listener)) = begin() else { return false };
        let stop = Arc::new(AtomicBool::new(false));
        self.waiting = Some(stop.clone());
        self.aside(move || wait(&attempt, &listener, &stop));
        true
    }

    pub fn cancel(&mut self) {
        if let Some(stop) = self.waiting.take() {
            stop.store(true, Ordering::SeqCst);
        }
    }

    /// Forgets the account here at once, and then asks Quran.com to end it too.
    pub fn sign_out(&mut self) {
        self.cancel();
        self.aside(|| {
            let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
            let account = load();
            let _ = fs::remove_file(system::account_file());
            account.map(|a| revoke(&a)).and(None)
        });
    }

    /// Keeps the sign-in from running out. Does nothing most of the time.
    pub fn renew(&self) {
        self.aside(|| {
            let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
            let account = load().filter(|a| a.wants_renewal(now()))?;
            let (status, answer) = post("token", &signin::renew_form(client(), &account.refresh))?;
            if signin::is_over(status, &answer) {
                let _ = fs::remove_file(system::account_file());
                return Some(News::SignedOut(Some("Your Quran.com sign-in has ended. Sign in again to go on.".into())));
            }
            if status == 200 {
                save(&account.renewed(&answer, now())?);
            }
            None
        });
    }
}

fn begin() -> Option<(Attempt, TcpListener)> {
    // Only this PC can reach this address.
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).ok()?;
    listener.set_nonblocking(true).ok()?;
    let port = listener.local_addr().ok()?.port();
    let attempt = Attempt::new(port, [system::random()?, system::random()?, system::random()?]);
    system::open_site(&attempt.url(service(), client(), &system::sha256(&attempt.verifier)?));
    Some((attempt, listener))
}

fn wait(attempt: &Attempt, listener: &TcpListener, stop: &AtomicBool) -> Option<News> {
    let until = Instant::now() + PATIENCE;
    while !stop.load(Ordering::SeqCst) {
        if Instant::now() > until {
            return Some(News::SignedOut(Some("Quran.com did not come back in time. Try again.".into())));
        }
        let Ok((mut browser, _)) = listener.accept() else {
            thread::sleep(Duration::from_millis(150));
            continue;
        };
        let (result, news) = match signin::callback(&request(&mut browser), &attempt.state) {
            Callback::Stranger => {
                let _ = browser.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                continue;
            }
            Callback::Refused(why) if why == "access_denied" => ("refused", News::SignedOut(None)),
            Callback::Refused(why) => ("failed", News::SignedOut(Some(format!("Quran.com could not sign you in ({why}).")))),
            Callback::Code(code) => match finish(attempt, &code, stop) {
                Ok(name) => ("done", News::SignedIn(name)),
                Err(why) => ("failed", News::SignedOut(Some(why))),
            },
        };
        let page = signin::PAGE;
        let _ = write!(
            browser,
            "HTTP/1.1 302 Found\r\nLocation: {page}#{result}\r\nReferrer-Policy: no-referrer\r\n\
             Cache-Control: no-store\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        return (!stop.load(Ordering::SeqCst)).then_some(news);
    }
    None
}

/// The start of what the browser sent. Browsers also open connections and say nothing.
fn request(browser: &mut TcpStream) -> String {
    let _ = browser.set_nonblocking(false);
    let _ = browser.set_read_timeout(Some(Duration::from_secs(1)));
    let (mut seen, mut chunk) = (Vec::new(), [0; 2048]);
    while seen.len() < 16 * 1024 && !seen.windows(4).any(|w| w == b"\r\n\r\n") {
        match browser.read(&mut chunk) {
            Ok(n) if n > 0 => seen.extend_from_slice(&chunk[..n]),
            _ => break,
        }
    }
    String::from_utf8_lossy(&seen).into_owned()
}

fn finish(attempt: &Attempt, code: &str, stop: &AtomicBool) -> Result<String, String> {
    let form = signin::exchange_form(client(), code, &attempt.verifier);
    let (status, answer) = post("token", &form).ok_or("There is no connection to Quran.com. Try again.")?;
    if status != 200 {
        return Err(format!("Quran.com could not sign you in (error {status})."));
    }
    let account = Account::open(&answer, client(), &attempt.nonce, now())
        .ok_or("Quran.com sent something Wiqaya could not read. Try again.")?;
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    if stop.load(Ordering::SeqCst) || !save(&account) {
        revoke(&account);
        return Err("The sign-in could not be kept on this PC. Try again.".into());
    }
    Ok(account.name)
}

fn revoke(account: &Account) {
    let _ = post("revoke", &signin::revoke_form(client(), &account.refresh));
}

fn post(what: &str, form: &str) -> Option<(u32, Vec<u8>)> {
    Web::new().post(&format!("{}/oauth2/{what}", service()), form).ok()
}

fn load() -> Option<Account> {
    Account::from_bytes(&system::unlock(&fs::read(system::account_file()).ok()?)?)
}

fn save(account: &Account) -> bool {
    system::lock(&account.to_bytes()).is_some_and(|bytes| store::write(&system::account_file(), &bytes).is_ok())
}

fn now() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs()
}
