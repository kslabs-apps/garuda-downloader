use std::time::Duration;

use reqwest::StatusCode;
use reqwest::header::{CONTENT_DISPOSITION, CONTENT_RANGE, CONTENT_TYPE, ETAG, HeaderMap, IF_NONE_MATCH, LAST_MODIFIED, LOCATION, RANGE};

use ks_utility::content_disposition::{content_disposition_filename, percent_decode};
use ks_utility::file_name::sanitize_file_name;

use crate::error::EngineError;
use crate::http::{ContentRange, RequestHeaders, client, get, get_following_redirects, parse_content_range, parse_url};

/// What the server says about a file before downloading it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProbeInfo {
    /// The URL after redirects; ranges are fetched from here.
    pub final_url: String,
    /// Total size in bytes, or `None` when the server does not say.
    pub size: Option<u64>,
    /// True when the server answered a byte range request with 206 (or 416 for an empty file).
    pub ranges: bool,
    /// ETag, else Last-Modified, used to make sure every range comes from the same file.
    pub validator: Option<Validator>,
    /// From Content-Disposition, else the last part of the URL path, made safe as a file name.
    pub file_name: String,
    /// The media type from `Content-Type`, lower case, without parameters (`text/html`).
    pub content_type: Option<String>,
}

impl ProbeInfo {
    /// True when the link answers with a web page rather than a file.
    pub fn is_web_page(&self) -> bool {
        matches!(self.content_type.as_deref(), Some("text/html" | "application/xhtml+xml"))
    }

    /// True when a download of this file can be paused and resumed: the server supports
    /// ranges, the size is known and not zero, and it gave a strong validator (an ETag that
    /// is not weak, or Last-Modified). Otherwise stopping the download loses what it has.
    pub fn resumable(&self) -> bool {
        self.ranges && self.size.is_some_and(|s| s > 0) && self.validator.as_ref().is_some_and(Validator::is_strong)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Validator {
    ETag(String),
    LastModified(String),
}

impl Validator {
    /// Strong enough to prove a partial file belongs to this version (usable in `If-Range`).
    pub fn is_strong(&self) -> bool {
        self.if_range().is_some()
    }

    /// The value to send in `If-Range`. Weak ETags are not allowed there (RFC 9110, 13.1.5).
    pub(crate) fn if_range(&self) -> Option<&str> {
        match self {
            Self::ETag(e) if e.starts_with("W/") => None,
            Self::ETag(e) | Self::LastModified(e) => Some(e),
        }
    }
}

/// Learns size, range support, validator and file name with one ranged GET (`bytes=0-0`).
/// HEAD is not used: many servers reject it or answer it differently from GET.
pub async fn probe(url: &str) -> Result<ProbeInfo, EngineError> {
    probe_with(url, &RequestHeaders::default()).await
}

/// [`probe`] with the browser's headers for a download handed over from it.
pub async fn probe_with(url: &str, headers: &RequestHeaders) -> Result<ProbeInfo, EngineError> {
    let url = parse_url(url)?;
    let client = client(&url)?;
    let t = std::time::Instant::now();
    crate::http::trace(|| format!("engine probe: asking {}", url.host_str().unwrap_or("?")));
    let (resp, final_url) = get_following_redirects(&client, &url, headers, |req| req.header(RANGE, "bytes=0-0")).await?;
    let status = resp.status();
    crate::http::trace(|| format!("engine probe: {status} from {} (after redirects) in {:?}", final_url.host_str().unwrap_or("?"), t.elapsed()));
    let headers = resp.headers().clone();
    let content_length = resp.content_length();
    // Dropping the response closes the connection without reading a large 200 body.
    drop(resp);

    let range_header = headers.get(CONTENT_RANGE).and_then(|v| v.to_str().ok()).and_then(parse_content_range);
    let (size, ranges) = match status {
        StatusCode::PARTIAL_CONTENT => match range_header {
            Some(ContentRange::Bytes { first: 0, complete, .. }) => (complete, true),
            // A 206 without a usable Content-Range cannot be trusted for ranges.
            _ => (None, false),
        },
        StatusCode::RANGE_NOT_SATISFIABLE => match range_header {
            // `bytes */0`: an empty file on a range-capable server.
            Some(ContentRange::Unsatisfied { complete }) => (Some(complete), true),
            _ => return Err(EngineError::HttpStatus(status.as_u16())),
        },
        s if s.is_success() => (content_length, false),
        s => return Err(EngineError::HttpStatus(s.as_u16())),
    };

    Ok(ProbeInfo {
        file_name: file_name(&headers, &final_url),
        final_url: final_url.to_string(),
        size,
        ranges,
        validator: validator(&headers),
        content_type: media_type(&headers),
    })
}

fn media_type(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(CONTENT_TYPE)?.to_str().ok()?;
    let t = value.split(';').next()?.trim().to_ascii_lowercase();
    (!t.is_empty()).then_some(t)
}

pub(crate) fn is_web_page(headers: &HeaderMap) -> bool {
    matches!(media_type(headers).as_deref(), Some("text/html" | "application/xhtml+xml"))
}

/// Requests `url` without following redirects and returns the `Location` header from a `3xx`
/// response. Used for release tag checks (e.g. GitHub `/releases/latest`) without hitting the
/// rate-limited JSON API.
pub async fn redirect_location(url: &str) -> Result<String, EngineError> {
    let url = parse_url(url)?;
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(30))
        .connect_timeout(Duration::from_secs(15))
        .user_agent(concat!("KS-Download-Manager/", env!("CARGO_PKG_VERSION")))
        .build()?;
    let resp = get(&client, &url).send().await?;
    let status = resp.status();
    if !status.is_redirection() {
        return Err(EngineError::HttpStatus(status.as_u16()));
    }
    resp.headers()
        .get(LOCATION)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| EngineError::Network("redirect reply has no Location header".into()))
}

/// Fetches a small text resource (at most `max` bytes), for the few non-download requests
/// the user starts, such as checking for a newer video component.
pub async fn fetch_text(url: &str, max: usize) -> Result<String, EngineError> {
    let body = fetch_bytes(url, max).await?;
    String::from_utf8(body).map_err(|_| EngineError::Network("the reply is not text".into()))
}

/// Fetches a small resource (at most `max` bytes) into memory, following redirects (GitHub
/// serves release files through one). Fails with `TooMuchData` as
/// soon as the reply passes `max`, so a large reply is never read whole.
async fn fetch_bytes(url: &str, max: usize) -> Result<Vec<u8>, EngineError> {
    let url = parse_url(url)?;
    let client = client(&url)?;
    let (resp, _) = get_following_redirects(&client, &url, &RequestHeaders::default(), |req| req).await?;
    if !resp.status().is_success() {
        return Err(EngineError::HttpStatus(resp.status().as_u16()));
    }
    read_body(resp, max).await
}

/// What [`fetch_text_if_changed`] got.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fetched {
    /// `304`: the resource is still the one `etag` was given for.
    NotModified,
    Text { body: String, etag: Option<String> },
}

/// [`fetch_text`] that asks only for a change since `etag` (`If-None-Match`).
pub async fn fetch_text_if_changed(url: &str, max: usize, etag: Option<&str>) -> Result<Fetched, EngineError> {
    let url = parse_url(url)?;
    let client = client(&url)?;
    let (resp, _) = get_following_redirects(&client, &url, &RequestHeaders::default(), |req| match etag {
        Some(etag) => req.header(IF_NONE_MATCH, etag),
        None => req,
    })
    .await?;
    match resp.status() {
        StatusCode::NOT_MODIFIED if etag.is_some() => return Ok(Fetched::NotModified),
        StatusCode::OK => {}
        s => return Err(EngineError::HttpStatus(s.as_u16())),
    }
    let etag = resp.headers().get(ETAG).and_then(|v| v.to_str().ok()).map(str::to_owned);
    let body = String::from_utf8(read_body(resp, max).await?).map_err(|_| EngineError::Network("the reply is not text".into()))?;
    Ok(Fetched::Text { body, etag })
}

async fn read_body(mut resp: reqwest::Response, max: usize) -> Result<Vec<u8>, EngineError> {
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await? {
        if body.len() + chunk.len() > max {
            return Err(EngineError::TooMuchData);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// A client for small fetches that must stay where they were sent, such as a playlist's
/// thumbnails: it never follows a redirect (a 3xx reply is an error), and every request,
/// body included, must finish within `timeout`. Build one and share it: it keeps one
/// connection pool.
#[derive(Clone)]
pub struct SmallClient(reqwest::Client);

impl SmallClient {
    pub fn new(timeout: Duration) -> Result<Self, EngineError> {
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(timeout)
            .connect_timeout(timeout)
            .user_agent(concat!("KS-Download-Manager/", env!("CARGO_PKG_VERSION")))
            .build()
            .map(Self)
            .map_err(EngineError::from)
    }

    /// The body of `url` (at most `max` bytes). A redirect fails with its status.
    pub async fn get(&self, url: &str, max: usize) -> Result<Vec<u8>, EngineError> {
        let url = parse_url(url)?;
        let mut resp = get(&self.0, &url).send().await?;
        if !resp.status().is_success() {
            return Err(EngineError::HttpStatus(resp.status().as_u16()));
        }
        let mut body = Vec::new();
        while let Some(chunk) = resp.chunk().await? {
            if body.len() + chunk.len() > max {
                return Err(EngineError::TooMuchData);
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    }
}

pub(crate) fn validator(headers: &HeaderMap) -> Option<Validator> {
    let text = |name| headers.get(name).and_then(|v| v.to_str().ok()).map(str::trim).filter(|s| !s.is_empty());
    text(ETAG)
        .map(|e| Validator::ETag(e.to_owned()))
        .or_else(|| text(LAST_MODIFIED).map(|m| Validator::LastModified(m.to_owned())))
}

fn file_name(headers: &HeaderMap, url: &reqwest::Url) -> String {
    let from_header =
        headers.get(CONTENT_DISPOSITION).and_then(|v| v.to_str().ok()).and_then(content_disposition_filename);
    let from_url = || {
        url.path_segments()
            .and_then(|mut s| s.next_back().map(str::to_owned))
            .filter(|s| !s.is_empty())
            .map(|s| percent_decode(&s))
    };
    from_header.or_else(from_url).map(|n| sanitize(&n)).filter(|n| !n.is_empty()).unwrap_or_else(|| "download".into())
}

/// Keeps only the last path component, then makes it a safe file name.
fn sanitize(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or(name);
    sanitize_file_name(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_made_safe() {
        assert_eq!(sanitize("../../etc/passwd"), "passwd");
        assert_eq!(sanitize("a:b?.txt"), "a_b_.txt");
        assert_eq!(sanitize(".."), "download");
    }

    #[test]
    fn media_type_drops_parameters() {
        let mut h = HeaderMap::new();
        h.insert(CONTENT_TYPE, "Text/HTML; charset=utf-8".parse().unwrap());
        assert_eq!(media_type(&h).as_deref(), Some("text/html"));
        assert_eq!(media_type(&HeaderMap::new()), None);
    }

    #[test]
    fn weak_etag_is_not_used_for_if_range() {
        assert_eq!(Validator::ETag("W/\"x\"".into()).if_range(), None);
        assert_eq!(Validator::ETag("\"x\"".into()).if_range(), Some("\"x\""));
    }

    #[tokio::test]
    async fn redirect_location_returns_location_without_following() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            for _ in 0..3 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 1024];
                let n = socket.read(&mut buf).await.unwrap();
                let req = String::from_utf8_lossy(&buf[..n]);
                let resp = if req.starts_with("GET /latest ") {
                    "HTTP/1.1 302 Found\r\nLocation: https://github.com/yt-dlp/yt-dlp/releases/tag/2026.11.02\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                } else if req.starts_with("GET /no-loc ") {
                    "HTTP/1.1 302 Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                } else {
                    "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok"
                };
                socket.write_all(resp.as_bytes()).await.unwrap();
            }
        });
        assert_eq!(
            redirect_location(&format!("http://{addr}/latest")).await.unwrap(),
            "https://github.com/yt-dlp/yt-dlp/releases/tag/2026.11.02"
        );
        assert!(redirect_location(&format!("http://{addr}/no-loc")).await.is_err());
        assert!(matches!(redirect_location(&format!("http://{addr}/ok")).await, Err(EngineError::HttpStatus(200))));
        server.await.unwrap();
    }
}
