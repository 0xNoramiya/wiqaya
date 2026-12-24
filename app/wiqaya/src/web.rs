//! HTTPS requests, through the client that comes with Windows. Each call waits, so keep it off the main thread.

use std::ptr;
use windows::Win32::Networking::WinHttp::*;
use windows::core::{HSTRING, PCWSTR, Result, w};

pub struct Web(Handle);

impl Web {
    pub fn new() -> Self {
        unsafe {
            let s = WinHttpOpen(w!("desktop-app/0.1"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0);
            let _ = WinHttpSetTimeouts(s, 8_000, 8_000, 10_000, 15_000);
            Self(Handle(s))
        }
    }

    /// The status and the body. An error means there was no answer at all.
    pub fn get(&self, url: &str) -> Result<(u32, Vec<u8>)> {
        self.ask(w!("GET"), url, None)
    }

    /// Sends the fields of a form, already encoded.
    pub fn post(&self, url: &str, form: &str) -> Result<(u32, Vec<u8>)> {
        self.ask(w!("POST"), url, Some(form))
    }

    fn ask(&self, verb: PCWSTR, url: &str, form: Option<&str>) -> Result<(u32, Vec<u8>)> {
        let (host, port, path, secure) = split(url);
        let headers: Vec<u16> = "Content-Type: application/x-www-form-urlencoded".encode_utf16().collect();
        unsafe {
            let connection = Handle(WinHttpConnect(self.0.0, &host, port, 0));
            let none = PCWSTR::null();
            let request = Handle(WinHttpOpenRequest(connection.0, verb, &path, none, none, ptr::null(), secure));
            let size = form.map_or(0, |f| f.len() as u32);
            let body = form.map(|f| f.as_ptr().cast());
            WinHttpSendRequest(request.0, form.map(|_| headers.as_slice()), body, size, size, 0)?;
            WinHttpReceiveResponse(request.0, ptr::null_mut())?;

            let (mut status, mut len) = (0u32, 4u32);
            WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(ptr::from_mut(&mut status).cast()),
                &mut len,
                ptr::null_mut(),
            )?;

            let mut body = Vec::new();
            let mut chunk = [0u8; 16 * 1024];
            loop {
                let mut n = 0;
                WinHttpReadData(request.0, chunk.as_mut_ptr().cast(), chunk.len() as u32, &mut n)?;
                if n == 0 {
                    return Ok((status, body));
                }
                body.extend_from_slice(&chunk[..n as usize]);
            }
        }
    }
}

fn split(url: &str) -> (HSTRING, u16, HSTRING, WINHTTP_OPEN_REQUEST_FLAGS) {
    // Only the review build may talk without encryption, and only to a pretend service on this PC.
    #[cfg(feature = "shots")]
    if let Some(path) = url.strip_prefix(crate::account::PRETEND_SERVICE) {
        return ("127.0.0.1".into(), 8765, path.into(), Default::default());
    }
    // Any other kind of address leaves the host empty, and the request fails.
    let rest = url.strip_prefix("https://").unwrap_or_default();
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    (host.into(), 443, path.into(), WINHTTP_FLAG_SECURE)
}

struct Handle(*mut core::ffi::c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}
