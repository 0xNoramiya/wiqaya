//! Signing in to Quran.com: authorization code with PKCE, as a public client. There is no secret.
//!
//! The browser returns to `docs/app-callback.html` on GitHub Pages. That page reads the port from
//! `state` and passes the code on to the app, which listens on 127.0.0.1 while it waits.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// From the Quran Foundation Developer Console, for an app of the type "Frontend or mobile".
/// It is not a secret. While it is empty, the app does not offer to sign in.
pub const CLIENT_ID: &str = "";
/// `https://prelive-oauth2.quran.foundation` is the test environment. It has its own client IDs.
pub const SERVICE: &str = "https://oauth2.quran.foundation";
/// Must be registered in the Developer Console, letter for letter.
pub const PAGE: &str = "https://0xnoramiya.github.io/wiqaya/app-callback.html";
/// Exactly what the client is approved for. Anything more is refused as `invalid_scope`.
const SCOPES: &str = "openid offline_access note.create note.publish post.read";

/// A sign-in lasts 30 days from its last renewal, so renewing weekly keeps it alive.
pub const RENEW_AFTER_SECS: u64 = 7 * 24 * 3600;

/// What stays on this PC while signed in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    pub name: String,
    pub access: String,
    /// Unix seconds.
    pub access_until: u64,
    /// Works once. Every renewal brings a new one.
    pub refresh: String,
    pub renewed_at: u64,
    pub scopes: String,
}

/// The secrets of one attempt to sign in.
pub struct Attempt {
    pub state: String,
    pub nonce: String,
    pub verifier: String,
}

impl Attempt {
    pub fn new(port: u16, random: [[u8; 32]; 3]) -> Self {
        let [state, nonce, verifier] = random.map(|r| base64url(&r));
        Self { state: format!("{port}.{state}"), nonce, verifier }
    }

    /// `hash` is the SHA-256 of the verifier.
    pub fn url(&self, service: &str, client: &str, hash: &[u8; 32]) -> String {
        let query = form(&[
            ("response_type", "code"),
            ("client_id", client),
            ("redirect_uri", PAGE),
            ("scope", SCOPES),
            ("state", &self.state),
            ("nonce", &self.nonce),
            ("code_challenge", &base64url(hash)),
            ("code_challenge_method", "S256"),
        ]);
        format!("{service}/oauth2/auth?{query}")
    }
}

#[derive(Debug, PartialEq)]
pub enum Callback {
    Code(String),
    /// The person said no, or the service did.
    Refused(String),
    /// Not from this attempt, so it changes nothing.
    Stranger,
}

/// Reads the first line of the browser's request, such as `GET /?code=a&state=b HTTP/1.1`.
pub fn callback(request: &str, state: &str) -> Callback {
    let mut words = request.lines().next().unwrap_or("").split(' ');
    let query = match (words.next(), words.next()) {
        (Some("GET"), Some(path)) => path.strip_prefix("/?"),
        _ => None,
    };
    let field = |name: &str| {
        let pairs = query?.split('&').filter_map(|p| p.split_once('='));
        pairs.filter(|(k, _)| *k == name).map(|(_, v)| decode(v)).next().filter(|v| !v.is_empty())
    };
    if field("state").as_deref() != Some(state) {
        return Callback::Stranger;
    }
    match (field("code"), field("error")) {
        (_, Some(error)) => Callback::Refused(error),
        (Some(code), None) => Callback::Code(code),
        _ => Callback::Stranger,
    }
}

pub fn exchange_form(client: &str, code: &str, verifier: &str) -> String {
    form(&[
        ("grant_type", "authorization_code"),
        ("client_id", client),
        ("code", code),
        ("redirect_uri", PAGE),
        ("code_verifier", verifier),
    ])
}

pub fn renew_form(client: &str, refresh: &str) -> String {
    form(&[("grant_type", "refresh_token"), ("client_id", client), ("refresh_token", refresh)])
}

pub fn revoke_form(client: &str, refresh: &str) -> String {
    form(&[("client_id", client), ("token", refresh)])
}

#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    expires_in: u64,
    #[serde(default)]
    refresh_token: String,
    #[serde(default)]
    id_token: String,
    #[serde(default)]
    scope: String,
}

impl Account {
    /// From the answer to `exchange_form`. `None` if it is not an answer to this attempt.
    pub fn open(answer: &[u8], client: &str, nonce: &str, now: u64) -> Option<Self> {
        let t: Tokens = serde_json::from_slice(answer).ok()?;
        // The ID token came straight from the service over HTTPS, so its signature adds nothing here.
        let claims: Value = serde_json::from_slice(&unbase64url(t.id_token.split('.').nth(1)?)?).ok()?;
        let ours = match &claims["aud"] {
            Value::Array(list) => list.iter().any(|a| a == client),
            one => one == client,
        };
        if !ours || claims["nonce"] != nonce {
            return None;
        }
        let part = |key: &str| claims[key].as_str().unwrap_or("").trim().to_string();
        let name = format!("{} {}", part("first_name"), part("last_name")).trim().to_string();
        Some(Self { name, renewed_at: now, ..Self::default() }.with(t, now))
    }

    /// From the answer to `renew_form`.
    pub fn renewed(&self, answer: &[u8], now: u64) -> Option<Self> {
        Some(self.clone().with(serde_json::from_slice(answer).ok()?, now))
    }

    fn with(mut self, t: Tokens, now: u64) -> Self {
        self.access = t.access_token;
        self.access_until = now + t.expires_in;
        if !t.refresh_token.is_empty() {
            self.refresh = t.refresh_token;
            self.renewed_at = now;
        }
        if !t.scope.is_empty() {
            self.scopes = t.scope;
        }
        self
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        serde_json::from_slice(bytes).ok()
    }

    pub fn wants_renewal(&self, now: u64) -> bool {
        now.saturating_sub(self.renewed_at) > RENEW_AFTER_SECS
    }
}

/// Whether the service says this sign-in is over, rather than just being unwell.
pub fn is_over(status: u32, answer: &[u8]) -> bool {
    let error = serde_json::from_slice::<Value>(answer).ok().and_then(|v| Some(v["error"].as_str()?.to_string()));
    matches!(status, 400 | 401) && matches!(error.as_deref(), Some("invalid_grant" | "invalid_client"))
}

fn form(fields: &[(&str, &str)]) -> String {
    fields.iter().map(|(k, v)| format!("{k}={}", encode(v))).collect::<Vec<_>>().join("&")
}

fn encode(text: &str) -> String {
    let safe = |b: u8| b.is_ascii_alphanumeric() || b"-._~".contains(&b);
    text.bytes().map(|b| if safe(b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < bytes.len() {
        let hex = text.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok());
        match (bytes[i], hex) {
            (b'%', Some(byte)) => {
                out.push(byte);
                i += 2;
            }
            (b'+', _) => out.push(b' '),
            (byte, _) => out.push(byte),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

pub fn base64url(bytes: &[u8]) -> String {
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().fold(0u32, |n, b| n << 8 | *b as u32) << (8 * (3 - chunk.len()));
        for i in 0..=chunk.len() {
            out.push(ALPHABET[(n >> (18 - 6 * i)) as usize & 63] as char);
        }
    }
    out
}

fn unbase64url(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    for chunk in text.trim_end_matches('=').as_bytes().chunks(4) {
        let mut n = 0u32;
        for c in chunk {
            n = n << 6 | ALPHABET.iter().position(|a| a == c)? as u32;
        }
        n <<= 6 * (4 - chunk.len());
        out.extend_from_slice(&n.to_be_bytes()[1..chunk.len()]);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(claims: &str) -> Vec<u8> {
        let id = format!("e30.{}.sig", base64url(claims.as_bytes()));
        format!(r#"{{"access_token":"A","expires_in":3600,"refresh_token":"R1","id_token":"{id}","scope":"openid note"}}"#)
            .into_bytes()
    }

    #[test]
    fn base64url_both_ways() {
        // The verifier and its bytes from RFC 7636, appendix B.
        let bytes = [
            116, 24, 223, 180, 151, 153, 224, 37, 79, 250, 96, 125, 216, 173, 187, 186, 22, 212, 37, 77, 105, 214, 191,
            240, 91, 88, 5, 88, 83, 132, 141, 121,
        ];
        assert_eq!(base64url(&bytes), "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk");
        for n in 0..=bytes.len() {
            assert_eq!(unbase64url(&base64url(&bytes[..n])).unwrap(), &bytes[..n]);
        }
        assert_eq!(unbase64url("a b"), None);
    }

    #[test]
    fn asks_for_a_code_with_everything_the_service_needs() {
        let a = Attempt::new(50123, [[1; 32], [2; 32], [3; 32]]);
        let url = a.url(SERVICE, "client 1", &[4; 32]);
        assert!(url.starts_with("https://oauth2.quran.foundation/oauth2/auth?response_type=code&client_id=client%201&"));
        assert!(url.contains("redirect_uri=https%3A%2F%2F0xnoramiya.github.io%2Fwiqaya%2Fapp-callback.html&"));
        assert!(url.contains("scope=openid%20offline_access%20note.create%20note.publish%20post.read&state=50123."));
        assert!(url.ends_with("&code_challenge_method=S256"));
        assert!(!url.contains(&a.verifier), "the verifier must stay here");
        assert_eq!(a.verifier.len(), 43);
    }

    #[test]
    fn takes_only_the_answer_to_this_attempt() {
        let read = |r| callback(r, "5000.abc");
        assert_eq!(read("GET /?code=a%2Fb&state=5000.abc HTTP/1.1\r\nHost: x"), Callback::Code("a/b".into()));
        assert_eq!(read("GET /?error=access_denied&state=5000.abc HTTP/1.1"), Callback::Refused("access_denied".into()));
        for stranger in [
            "",
            "GET /favicon.ico HTTP/1.1",
            "GET /?code=a HTTP/1.1",
            "GET /?code=a&state= HTTP/1.1",
            "GET /?code=a&state=5000.abd HTTP/1.1",
            "GET /?state=5000.abc HTTP/1.1",
            "POST /?code=a&state=5000.abc HTTP/1.1",
        ] {
            assert_eq!(read(stranger), Callback::Stranger, "{stranger}");
        }
    }

    #[test]
    fn odd_escapes_do_no_harm() {
        assert_eq!(decode("%"), "%");
        assert_eq!(decode("%4"), "%4");
        assert_eq!(decode("%zz+%C3%A9"), "%zz é");
    }

    #[test]
    fn opens_an_account() {
        let good = answer(r#"{"aud":["me"],"nonce":"N","first_name":"Test","last_name":"Reader"}"#);
        let a = Account::open(&good, "me", "N", 1000).unwrap();
        assert_eq!((a.name.as_str(), a.refresh.as_str(), a.access_until), ("Test Reader", "R1", 4600));
        assert!(Account::open(&good, "me", "other", 0).is_none(), "from another attempt");
        assert!(Account::open(&good, "you", "N", 0).is_none(), "for another app");
        assert!(Account::open(b"{}", "me", "N", 0).is_none());
        let nameless = answer(r#"{"aud":"me","nonce":"N"}"#);
        assert_eq!(Account::open(&nameless, "me", "N", 0).unwrap().name, "");
    }

    #[test]
    fn renews_with_the_newest_token() {
        let a = Account { name: "T".into(), refresh: "R1".into(), renewed_at: 0, scopes: "note".into(), ..Account::default() };
        assert!(!a.wants_renewal(RENEW_AFTER_SECS));
        assert!(a.wants_renewal(RENEW_AFTER_SECS + 1));
        let b = a.renewed(br#"{"access_token":"B","expires_in":60,"refresh_token":"R2"}"#, 500).unwrap();
        assert_eq!((b.name.as_str(), b.refresh.as_str(), b.renewed_at, b.scopes.as_str()), ("T", "R2", 500, "note"));
        assert_eq!(Account::from_bytes(&b.to_bytes()), Some(b));
        assert_eq!(Account::from_bytes(b"damaged"), None);
    }

    #[test]
    fn only_a_clear_no_ends_the_sign_in() {
        assert!(is_over(400, br#"{"error":"invalid_grant"}"#));
        assert!(!is_over(400, br#"{"error":"invalid_request"}"#));
        assert!(!is_over(503, br#"{"error":"invalid_grant"}"#));
        assert!(!is_over(502, b"<html>"));
    }
}
