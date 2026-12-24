//! The little HTTP the page needs: one request per connection, no bodies. `httparse` reads the head, and what a click carries
//! is in there too.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

const MAX_HEAD: usize = 16 * 1024;
const MAX_HEADERS: usize = 64;
/// For the whole head, so that nobody keeps a thread busy one byte at a time.
const HEAD_TIME: Duration = Duration::from_secs(5);

#[derive(Debug, Default, Clone)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub host: String,
    pub origin: Option<String>,
    /// `Authorization: Bearer <token>`
    pub token: Option<String>,
    /// `X-Hive-Code: <one-time code>`
    pub code: Option<String>,
    /// `X-Hive-Data: <JSON, percent-encoded>`
    pub data: Option<String>,
}

impl Request {
    /// What the page sent along, an object, or nothing in particular. None: it cannot be read.
    pub fn wish<T: serde::de::DeserializeOwned + Default>(&self) -> Option<T> {
        match &self.data {
            Some(data) => {
                let json = percent_decoded(data)?;
                // serde also fills a struct from a list
                json.starts_with(b"{")
                    .then(|| serde_json::from_slice(&json).ok())?
            }
            None => Some(T::default()),
        }
    }
}

fn percent_decoded(text: &str) -> Option<Vec<u8>> {
    let mut parts = text.split('%');
    let mut bytes = parts.next()?.as_bytes().to_vec();
    for part in parts {
        bytes.push(u8::from_str_radix(part.get(..2)?, 16).ok()?);
        bytes.extend_from_slice(&part.as_bytes()[2..]);
    }
    Some(bytes)
}

#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub kind: &'static str,
    pub body: Vec<u8>,
}

impl Response {
    pub fn new(status: u16, kind: &'static str, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            kind,
            body: body.into(),
        }
    }

    pub fn json(status: u16, value: &impl serde::Serialize) -> Self {
        let body = serde_json::to_vec(value).unwrap_or_else(|_| b"{}".to_vec());
        Self::new(status, "application/json; charset=utf-8", body)
    }

    pub fn error(status: u16, message: &str) -> Self {
        Self::json(status, &serde_json::json!({ "error": message }))
    }
}

/// None: the head is not complete yet. A repeated Host, or any body, is refused: two readers could disagree on it.
pub fn parse(bytes: &[u8]) -> Result<Option<Request>, u16> {
    let mut headers = [httparse::EMPTY_HEADER; MAX_HEADERS];
    let mut head = httparse::Request::new(&mut headers);
    match head.parse(bytes) {
        Ok(httparse::Status::Complete(_)) => {}
        Ok(httparse::Status::Partial) => return Ok(None),
        Err(_) => return Err(400),
    }
    let mut req = Request {
        method: head.method.unwrap_or_default().into(),
        path: head.path.unwrap_or_default().into(),
        ..Request::default()
    };
    for h in head.headers.iter() {
        let value = std::str::from_utf8(h.value).map_err(|_| 400u16)?.trim();
        match h.name.to_ascii_lowercase().as_str() {
            "host" if req.host.is_empty() => req.host = value.into(),
            "origin" if req.origin.is_none() => req.origin = Some(value.into()),
            "host" | "origin" | "transfer-encoding" => return Err(400),
            "content-length" if value != "0" => return Err(413),
            "authorization" => req.token = value.strip_prefix("Bearer ").map(Into::into),
            "x-hive-code" => req.code = Some(value.into()),
            "x-hive-data" => req.data = Some(value.into()),
            _ => {}
        }
    }
    Ok(Some(req))
}

pub fn read(stream: &mut TcpStream) -> Result<Request, u16> {
    let start = Instant::now();
    let (mut head, mut part) = (Vec::new(), [0u8; 2048]);
    loop {
        let left = HEAD_TIME.checked_sub(start.elapsed()).ok_or(408u16)?;
        let left = left.max(Duration::from_millis(1));
        stream.set_read_timeout(Some(left)).map_err(|_| 408u16)?;
        match stream.read(&mut part) {
            Ok(0) | Err(_) => return Err(408),
            Ok(n) => head.extend_from_slice(&part[..n]),
        }
        if let Some(req) = parse(&head)? {
            return Ok(req);
        }
        if head.len() > MAX_HEAD {
            return Err(431);
        }
    }
}

/// Only files of this page, no inline script or style, no frame around it, nothing kept on disk.
const HEADERS: &str = "Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self'; \
connect-src 'self'; img-src 'self'; font-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'\r\n\
X-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nCross-Origin-Resource-Policy: same-origin\r\n\
Cross-Origin-Opener-Policy: same-origin\r\nCache-Control: no-store\r\nConnection: close\r\n";

pub fn write(stream: &mut TcpStream, res: &Response) -> io::Result<()> {
    let head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\n{HEADERS}\r\n",
        res.status,
        if res.status == 200 { "OK" } else { "Refused" },
        res.kind,
        res.body.len()
    );
    stream.set_write_timeout(Some(Duration::from_secs(10)))?;
    stream.write_all(head.as_bytes())?;
    stream.write_all(&res.body)?;
    stream.flush()
}

/// The head of an answer that never comes to its end.
pub fn write_open(stream: &mut TcpStream) -> io::Result<()> {
    let head = format!("HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\n{HEADERS}\r\n");
    stream.write_all(head.as_bytes())?;
    stream.flush()
}
