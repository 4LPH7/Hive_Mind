//! Who may talk to the page. Any website open in the browser can send requests to a local port, so being on this PC proves
//! nothing: every route but the static page needs a token that only the browser tab hive opened can get.

use super::http::Request;
use crate::common::sha256;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The code in the address hive opens: one use, within this time and this many wrong guesses.
const CODE_LIFETIME: Duration = Duration::from_secs(60);
const CODE_GUESSES: u32 = 5;

struct Code {
    hash: String,
    made: Instant,
    guesses: u32,
}

pub struct Access {
    host: String,
    code: Mutex<Option<Code>>,
    token: String,
}

/// 256 random bits as hex.
fn random() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| format!("no random numbers from the system: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

impl Access {
    /// The rules for one run of the page on `port`, and the one-time code for the browser.
    pub fn new(port: u16) -> Result<(Self, String), String> {
        let code = random()?;
        let access = Self {
            host: format!("127.0.0.1:{port}"),
            code: Mutex::new(Some(Code {
                hash: sha256(code.as_bytes()),
                made: Instant::now(),
                guesses: 0,
            })),
            token: random()?,
        };
        Ok((access, code))
    }

    /// The request was made by this page or by no page at all. A name that was pointed at 127.0.0.1 (DNS rebinding) shows
    /// in Host, another website in Origin.
    pub fn is_our_page(&self, req: &Request) -> bool {
        req.host == self.host
            && req
                .origin
                .as_ref()
                .is_none_or(|o| *o == format!("http://{}", self.host))
    }

    /// The token for a valid code, which is then used up.
    pub fn swap(&self, code: &str, now: Instant) -> Option<String> {
        let mut slot = self.code.lock().unwrap_or_else(|e| e.into_inner());
        let waiting = slot.as_mut()?;
        if now.duration_since(waiting.made) > CODE_LIFETIME {
            *slot = None;
            return None;
        }
        if sha256(code.as_bytes()) == waiting.hash {
            *slot = None;
            return Some(self.token.clone());
        }
        waiting.guesses += 1;
        if waiting.guesses >= CODE_GUESSES {
            *slot = None;
        }
        None
    }

    /// Compared as hashes, so the time it takes says nothing about the token.
    pub fn allows(&self, req: &Request) -> bool {
        req.token
            .as_ref()
            .is_some_and(|t| sha256(t.as_bytes()) == sha256(self.token.as_bytes()))
    }
}
