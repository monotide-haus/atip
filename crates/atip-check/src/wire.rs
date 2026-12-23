//! HTTP/1.1 on the wire, as the HTTP driver needs it (approaches/checker.md 3.4): one request per connection
//! (`Connection: close`), its bytes exactly as a check gives them (a method other than `POST`, a query string, a body that
//! is not JSON, a `Content-Length` with no body behind it), and the response read as it arrives: the status line, the
//! headers, a body by `Content-Length`, chunked or to the end of the connection, and an event stream up to its first
//! event when that is all a check needs. No HTTP library: the checks send requests a client library would refuse to make.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

/// Where a server listens: `host:port`, and the base path its routes hang under (`""` at the root).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    pub authority: String,
    pub base: String,
}

impl Origin {
    /// The origin of `http://host:port/base`; `None` for anything else.
    pub fn parse(url: &str) -> Option<Origin> {
        let rest = url.strip_prefix("http://")?;
        let (authority, path) = rest.find('/').map_or((rest, ""), |at| rest.split_at(at));
        if authority.is_empty() {
            return None;
        }
        let base = path
            .split(['?', '#'])
            .next()
            .unwrap_or_default()
            .trim_end_matches('/');
        Some(Origin {
            authority: authority.to_string(),
            base: base.to_string(),
        })
    }

    /// The origin of the first `http://` URL in `text` (the line a server prints when it is ready).
    pub fn find(text: &str) -> Option<Origin> {
        let at = text.find("http://")?;
        let url: String = text[at..]
            .chars()
            .take_while(|c| !c.is_whitespace() && !matches!(c, '"' | '\'' | '<' | '>' | ',' | ')'))
            .collect();
        Origin::parse(&url)
    }

    /// `http://host:port/base`.
    pub fn url(&self) -> String {
        format!("http://{}{}", self.authority, self.base)
    }
}

/// One request as it goes on the wire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outgoing {
    pub method: String,
    /// The request target: the path, with the origin's base, and a query string.
    pub target: String,
    /// The headers besides `Host`, `Connection` and `Content-Length`.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// A `Content-Length` sent with no body behind it: the body is not sent (ATIP-0038 Table T10 step 9, the bound judged before
    /// the body is read).
    pub declared: Option<u64>,
    /// The body goes as one `Transfer-Encoding: chunked` request body (a chunk when it is not empty, then the last chunk)
    /// and no `Content-Length`: a body of no declared length.
    pub chunked: bool,
}

impl Outgoing {
    /// The value of the header `name` the request carries.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(header, _)| header.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

/// How much of a response to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Until {
    /// The whole body.
    End,
    /// An event stream up to the end of its first event; any other body whole.
    FirstEvent,
}

/// A response, as far as it was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    /// The headers, names in lower case, in order.
    pub headers: Vec<(String, String)>,
    /// The body, chunked transfer decoded.
    pub body: Vec<u8>,
    /// Whether the body ended as its framing says (for one read to the end of the connection, the server closed it);
    /// `false` when the reading stopped first: the time limit, or the first event of a stream that was all a check needed.
    pub complete: bool,
}

impl Response {
    /// The value of the header `name` (lower case).
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(header, _)| header == name)
            .map(|(_, value)| value.as_str())
    }

    /// The media type of `Content-Type`, without parameters, in lower case.
    pub fn media_type(&self) -> Option<String> {
        self.header("content-type").map(|value| {
            value
                .split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase()
        })
    }

    /// Whether the body is an event stream (`text/event-stream`).
    pub fn is_event_stream(&self) -> bool {
        self.media_type().as_deref() == Some(atip::http::EVENT_STREAM)
    }
}

/// One Server-Sent Event: its lines, as sent, without the blank line that ends it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub lines: Vec<String>,
}

impl Event {
    /// The values of the field `name` (`event`, `data`, `id`, `retry`), one leading space removed.
    pub fn field(&self, name: &str) -> Vec<&str> {
        self.lines
            .iter()
            .filter_map(|line| {
                let (field, value) = line.split_once(':').unwrap_or((line.as_str(), ""));
                (field == name).then(|| value.strip_prefix(' ').unwrap_or(value))
            })
            .collect()
    }

    /// The `data` of the event: its `data:` lines joined by `\n`, `None` without one.
    pub fn data(&self) -> Option<String> {
        let data = self.field("data");
        (!data.is_empty()).then(|| data.join("\n"))
    }
}

/// The events of an event-stream body (WHATWG HTML, Server-Sent Events): blocks of lines, each ended by a blank line, a
/// `\r\n` read as `\n`. A last block without its blank line is kept, and `false` says it was cut.
pub fn events(body: &[u8]) -> (Vec<Event>, bool) {
    let text = String::from_utf8_lossy(body).replace("\r\n", "\n");
    let mut out = Vec::new();
    let mut lines: Vec<String> = Vec::new();
    let ended = text.is_empty() || text.ends_with("\n\n");
    for line in text.split('\n') {
        if line.is_empty() {
            if !lines.is_empty() {
                out.push(Event {
                    lines: std::mem::take(&mut lines),
                });
            }
        } else {
            lines.push(line.to_string());
        }
    }
    if !lines.is_empty() {
        out.push(Event { lines });
    }
    (out, ended)
}

/// The headers of a response, names in lower case, in order.
type Headers = Vec<(String, String)>;

/// A response's head once it is all there: the status, the headers, where the body starts, and its framing.
struct Parsed {
    status: u16,
    headers: Headers,
    at: usize,
    framing: Framing,
}

/// What a response's head says of its body.
enum Framing {
    Length(usize),
    Chunked,
    ToClose,
}

/// The body read so far, by its framing; `Some(complete)` once nothing more belongs to it.
fn decode(framing: &Framing, raw: &[u8], body: &mut Vec<u8>) -> Option<bool> {
    match framing {
        Framing::Length(length) => {
            body.clear();
            body.extend_from_slice(&raw[..raw.len().min(*length)]);
            (raw.len() >= *length).then_some(true)
        }
        Framing::ToClose => {
            body.clear();
            body.extend_from_slice(raw);
            None
        }
        Framing::Chunked => {
            body.clear();
            let mut at = 0;
            loop {
                let line_end = raw[at..].windows(2).position(|pair| pair == b"\r\n")? + at;
                let size_text = String::from_utf8_lossy(&raw[at..line_end]);
                let size = usize::from_str_radix(size_text.split(';').next()?.trim(), 16).ok()?;
                let start = line_end + 2;
                if size == 0 {
                    return Some(true);
                }
                if raw.len() < start + size {
                    body.extend_from_slice(&raw[start..]);
                    return None;
                }
                body.extend_from_slice(&raw[start..start + size]);
                at = start + size + 2;
                if raw.len() < at {
                    return None;
                }
            }
        }
    }
}

/// The status, the headers and the length of the head of a response in `raw`, once it is all there.
fn head(raw: &[u8]) -> Option<Result<(u16, Headers, usize), String>> {
    let end = raw.windows(4).position(|four| four == b"\r\n\r\n")?;
    let text = String::from_utf8_lossy(&raw[..end]);
    let mut lines = text.split("\r\n");
    let status_line = lines.next().unwrap_or_default();
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok());
    let Some(status) = status.filter(|_| status_line.starts_with("HTTP/1.")) else {
        return Some(Err(format!(
            "the response does not start with a status line: {status_line:?}"
        )));
    };
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_string()))
        .collect();
    Some(Ok((status, headers, end + 4)))
}

/// Sends `request` to `origin` and reads its response within `limit`: the body whole, or up to the first event of a
/// stream with [`Until::FirstEvent`]. A write the server cut short (it answered before the body was sent) is no error.
///
/// # Errors
/// When no connection is made or no response head arrives within `limit`.
pub fn send(
    origin: &Origin,
    request: &Outgoing,
    limit: Duration,
    until: Until,
) -> Result<Response, String> {
    let started = Instant::now();
    let addresses: Vec<_> = origin
        .authority
        .to_socket_addrs()
        .map_err(|error| format!("{}: {error}", origin.authority))?
        .collect();
    let mut stream = None;
    let mut last = format!("{} resolves to no address", origin.authority);
    for address in &addresses {
        match TcpStream::connect_timeout(address, limit) {
            Ok(connected) => {
                stream = Some(connected);
                break;
            }
            Err(error) => last = format!("{address}: {error}"),
        }
    }
    let mut stream = stream.ok_or(last)?;
    let length = request
        .declared
        .unwrap_or(u64::try_from(request.body.len()).unwrap_or(u64::MAX));
    let framing_header = if request.chunked {
        "Transfer-Encoding: chunked".to_string()
    } else {
        format!("Content-Length: {length}")
    };
    let mut bytes = format!(
        "{} {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n{framing_header}\r\n",
        request.method, request.target, origin.authority
    )
    .into_bytes();
    for (name, value) in &request.headers {
        bytes.extend_from_slice(format!("{name}: {value}\r\n").as_bytes());
    }
    bytes.extend_from_slice(b"\r\n");
    if request.chunked {
        if !request.body.is_empty() {
            bytes.extend_from_slice(format!("{:x}\r\n", request.body.len()).as_bytes());
            bytes.extend_from_slice(&request.body);
            bytes.extend_from_slice(b"\r\n");
        }
        bytes.extend_from_slice(b"0\r\n\r\n");
    } else if request.declared.is_none() {
        bytes.extend_from_slice(&request.body);
    }
    // A server may answer and close before it reads the body (a refusal of the head): what it answered is still read.
    let _written = stream.write_all(&bytes).and_then(|()| stream.flush());
    let mut raw = Vec::new();
    let mut parsed: Option<Parsed> = None;
    let mut body = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    let mut complete = false;
    loop {
        if parsed.is_none() && let Some(found) = head(&raw) {
            let (status, headers, at) = found?;
            let value = |name: &str| {
                headers
                    .iter()
                    .find(|(header, _)| header == name)
                    .map(|(_, value)| value.to_ascii_lowercase())
            };
            let framing = if request.method == "HEAD" {
                // The answer to a HEAD carries the headers of a GET and no body (RFC 9110 9.3.2).
                Framing::Length(0)
            } else if value("transfer-encoding")
                .is_some_and(|coding| coding.contains("chunked"))
            {
                Framing::Chunked
            } else if let Some(length) =
                value("content-length").and_then(|length| length.trim().parse().ok())
            {
                Framing::Length(length)
            } else {
                Framing::ToClose
            };
            parsed = Some(Parsed {
                status,
                headers,
                at,
                framing,
            });
        }
        if let Some(Parsed {
            headers,
            at,
            framing,
            ..
        }) = &parsed
        {
            if let Some(done) = decode(framing, &raw[*at..], &mut body) {
                complete = done;
                break;
            }
            let stream_type = headers.iter().any(|(name, value)| {
                name == "content-type"
                    && value
                        .to_ascii_lowercase()
                        .starts_with(atip::http::EVENT_STREAM)
            });
            if until == Until::FirstEvent && stream_type {
                let text = String::from_utf8_lossy(&body).replace("\r\n", "\n");
                if text.contains("\n\n") {
                    break;
                }
            }
        }
        let left = limit.saturating_sub(started.elapsed());
        if left.is_zero() {
            break;
        }
        stream
            .set_read_timeout(Some(left))
            .map_err(|error| error.to_string())?;
        match stream.read(&mut chunk) {
            Ok(0) => {
                if let Some(Parsed { at, framing, .. }) = &parsed {
                    complete = matches!(framing, Framing::ToClose);
                    if !complete {
                        decode(framing, &raw[*at..], &mut body);
                    }
                }
                break;
            }
            Ok(read) => raw.extend_from_slice(&chunk[..read]),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            // A reset after the server answered and closed, or the time limit: what arrived is the answer.
            Err(_) => break,
        }
    }
    match parsed {
        Some(Parsed {
            status, headers, ..
        }) => Ok(Response {
            status,
            headers,
            body,
            complete,
        }),
        None => Err(if raw.is_empty() {
            format!(
                "no response within {:.1} s",
                started.elapsed().as_secs_f64()
            )
        } else {
            format!(
                "an incomplete response head: {:?}",
                String::from_utf8_lossy(&raw)
            )
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::{decode, events, Framing, Origin};

    #[test]
    fn a_ready_line_names_the_origin_and_its_base() {
        let origin = Origin::find(r#"{"ok":true,"data":{"url":"http://127.0.0.1:5123/api"}}"#);
        assert_eq!(
            origin,
            Some(Origin {
                authority: "127.0.0.1:5123".into(),
                base: "/api".into()
            })
        );
        assert_eq!(
            Origin::parse("http://localhost:3000/").map(|origin| origin.base),
            Some(String::new())
        );
        assert_eq!(Origin::parse("https://x"), None);
    }

    #[test]
    fn a_chunked_body_is_decoded_and_ends_at_the_last_chunk() {
        let mut body = Vec::new();
        assert_eq!(
            decode(&Framing::Chunked, b"3\r\nabc\r\n2\r\nde", &mut body),
            None
        );
        assert_eq!(body, b"abcde");
        assert_eq!(
            decode(&Framing::Chunked, b"3\r\nabc\r\n0\r\n\r\n", &mut body),
            Some(true)
        );
        assert_eq!(body, b"abc");
    }

    #[test]
    fn an_event_stream_reads_as_blocks_and_a_cut_one_says_so() {
        let (all, ended) = events(b"event: start\ndata: {}\n\nevent: end\ndata: {}\n\n");
        assert_eq!((all.len(), ended), (2, true));
        assert_eq!(all[0].field("event"), ["start"]);
        assert_eq!(all[1].data().as_deref(), Some("{}"));
        let (cut, ended) = events(b"event: start\r\ndata: {}\r\n\r\nevent: event\ndata: {");
        assert_eq!((cut.len(), ended), (2, false));
    }
}
