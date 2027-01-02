use std::time::Duration;

use reqwest::header::{ACCEPT_ENCODING, COOKIE, HeaderValue, LOCATION, REFERER, USER_AGENT};
use reqwest::{Client, RequestBuilder, Response, StatusCode, Url};

use crate::error::EngineError;

/// A read that brings nothing for this long fails and is retried (Final review: 60 s made
/// a dead server keep a row "Downloading" for 6 to 7 minutes).
pub(crate) const READ_TIMEOUT: Duration = Duration::from_secs(25);

/// Maximum redirect hops followed manually so `RequestHeaders::apply` runs on every hop.
pub(crate) const MAX_REDIRECTS: usize = 10;

/// One client per connection. Each `Client` has its own pool, so every range really
/// gets its own TCP connection (specs/engine.md: per-connection limits, no HTTP/2 multiplexing).
/// The crate is built without reqwest's `http2` feature, so this is always HTTP/1.1.
/// Redirects are disabled here and followed manually by [`get_following_redirects`] so
/// cookies are re-evaluated against `(scheme, host, port)` on every hop.
pub(crate) fn client(url: &Url) -> Result<Client, EngineError> {
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        // The address that answers first goes first, so one unreachable address does not hold every connection (DM-009).
        .dns_resolver(std::sync::Arc::new(crate::dns::ReachableFirst { port: url.port_or_known_default().unwrap_or(443) }))
        .connect_timeout(Duration::from_secs(30))
        .read_timeout(READ_TIMEOUT)
        .user_agent(concat!("KS-Download-Manager/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(EngineError::from)
}

/// Parses the `(scheme, host, port)` origin of an `http`/`https` URL for cookie pinning.
/// Returns `None` for invalid URLs or unsupported schemes.
pub fn cookie_origin(url: &str) -> Option<(String, String, u16)> {
    let parsed = parse_url(url).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    let port = parsed.port_or_known_default()?;
    Some((parsed.scheme().to_ascii_lowercase(), host, port))
}

/// Request headers a download started in a browser carries over from it (specs/extension.md,
/// "Browser downloads"): the site's cookies, the page that linked to the file and the
/// browser's own identification, so a server that serves the file only to that browser
/// session serves it to us too. Kept in memory for that one download, never saved.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RequestHeaders {
    /// `Cookie` value, sent only when scheme, host, and effective port match the pinned origin.
    pub cookie: Option<String>,
    /// The host the cookies belong to (the host of the link the browser downloaded).
    pub cookie_host: Option<String>,
    /// The scheme the cookies belong to (`http` or `https`). When `None`, defaults to `https`.
    pub cookie_scheme: Option<String>,
    /// The effective port (`port_or_known_default`) the cookies belong to.
    /// When both `cookie_scheme` and `cookie_port` are `None`, defaults to port `443`.
    pub cookie_port: Option<u16>,
    pub referer: Option<String>,
    pub user_agent: Option<String>,
}

impl RequestHeaders {
    pub fn is_empty(&self) -> bool {
        self.cookie.is_none() && self.referer.is_none() && self.user_agent.is_none()
    }

    fn apply(&self, url: &Url, mut request: RequestBuilder) -> RequestBuilder {
        // A value that is not a valid header value (a line break, for one) is never sent.
        let value = |v: &Option<String>| v.as_deref().and_then(|v| HeaderValue::from_str(v).ok());
        if let Some(v) = value(&self.user_agent) {
            request = request.header(USER_AGENT, v);
        }
        if let Some(v) = value(&self.referer) {
            request = request.header(REFERER, v);
        }
        let scheme_ok = match self.cookie_scheme.as_deref() {
            Some(scheme) => url.scheme().eq_ignore_ascii_case(scheme),
            None => url.scheme().eq_ignore_ascii_case("https"),
        };
        let port_ok = match self.cookie_port {
            Some(port) => url.port_or_known_default() == Some(port),
            None => self.cookie_scheme.is_some() || url.port_or_known_default() == Some(443),
        };
        if let (Some(v), Some(host)) = (value(&self.cookie), self.cookie_host.as_deref())
            && url.host_str().is_some_and(|h| h.eq_ignore_ascii_case(host))
            && scheme_ok
            && port_ok
        {
            request = request.header(COOKIE, v);
        }
        request
    }
}

/// A GET with `Accept-Encoding: identity`, so the server sends the file's own bytes and
/// every offset matches the file on disk.
pub(crate) fn get(client: &Client, url: &Url) -> RequestBuilder {
    client.get(url.clone()).header(ACCEPT_ENCODING, HeaderValue::from_static("identity"))
}

/// [`get`] with the browser's headers for a download handed over from it.
pub(crate) fn get_with(client: &Client, url: &Url, headers: &RequestHeaders) -> RequestBuilder {
    headers.apply(url, get(client, url))
}

/// Sends a GET request, following up to [`MAX_REDIRECTS`] redirects (`301`, `302`, `303`,
/// `307`, `308`) manually with `Policy::none()` so `headers.apply` re-evaluates the
/// cookie origin `(scheme, host, port)` on every hop.
pub(crate) async fn get_following_redirects(
    initial_client: &Client,
    start_url: &Url,
    headers: &RequestHeaders,
    customize: impl Fn(RequestBuilder) -> RequestBuilder,
) -> Result<(Response, Url), EngineError> {
    let mut current_url = start_url.clone();
    let mut active_client = initial_client.clone();
    let mut active_port = start_url.port_or_known_default().unwrap_or(443);
    let mut visited = vec![current_url.clone()];

    for hop in 0..=MAX_REDIRECTS {
        let req = customize(get_with(&active_client, &current_url, headers));
        let resp = req.send().await.map_err(EngineError::from)?;
        let status = resp.status();
        let is_redirect = matches!(
            status,
            StatusCode::MOVED_PERMANENTLY
                | StatusCode::FOUND
                | StatusCode::SEE_OTHER
                | StatusCode::TEMPORARY_REDIRECT
                | StatusCode::PERMANENT_REDIRECT
        );
        if !is_redirect {
            return Ok((resp, current_url));
        }
        let Some(location) = resp
            .headers()
            .get(LOCATION)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return Ok((resp, current_url));
        };
        if hop >= MAX_REDIRECTS {
            return Err(EngineError::Network("too many redirects".into()));
        }
        let next_url = current_url
            .join(location)
            .map_err(|e| EngineError::InvalidUrl(format!("{location}: {e}")))?;
        let next_url = parse_url(next_url.as_str())?;
        if visited.contains(&next_url) {
            return Err(EngineError::Network("redirect loop".into()));
        }
        drop(resp);
        let next_port = next_url.port_or_known_default().unwrap_or(443);
        if next_port != active_port {
            active_client = client(&next_url)?;
            active_port = next_port;
        }
        visited.push(next_url.clone());
        current_url = next_url;
    }
    Err(EngineError::Network("too many redirects".into()))
}

pub(crate) fn parse_url(url: &str) -> Result<Url, EngineError> {
    let parsed = Url::parse(url).map_err(|e| EngineError::InvalidUrl(format!("{url}: {e}")))?;
    match parsed.scheme() {
        "http" | "https" => Ok(parsed),
        other => Err(EngineError::InvalidUrl(format!("{url}: unsupported scheme {other}"))),
    }
}

// `Content-Range` parsing is generic: it lives in ks-utility.
pub(crate) use ks_utility::content_range::{ContentRange, parse_content_range};

/// An optional listener for what the engine does and how long each step takes (the DEV build's log file and the
/// Windows diagnostic, DM-009). Nothing is called when none is set.
static TRACE: std::sync::OnceLock<fn(&str)> = std::sync::OnceLock::new();

/// Sets the listener; only the first call counts.
pub fn set_trace(listener: fn(&str)) {
    let _ = TRACE.set(listener);
}

pub(crate) fn trace(message: impl FnOnce() -> String) {
    if let Some(listener) = TRACE.get() {
        listener(&message());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cookies_go_only_to_their_own_host() {
        let h = RequestHeaders {
            cookie: Some("a=1".into()),
            cookie_host: Some("files.example.com".into()),
            cookie_scheme: None,
            cookie_port: None,
            referer: Some("https://example.com/page".into()),
            user_agent: Some("Browser/1".into()),
        };
        let client = Client::new();
        let own = get_with(&client, &Url::parse("https://files.example.com/x").unwrap(), &h).build().unwrap();
        assert_eq!(own.headers().get(COOKIE).unwrap(), "a=1");
        assert_eq!(own.headers().get(REFERER).unwrap(), "https://example.com/page");
        assert_eq!(own.headers().get(USER_AGENT).unwrap(), "Browser/1");
        let other = get_with(&client, &Url::parse("https://cdn.example.net/x").unwrap(), &h).build().unwrap();
        assert!(other.headers().get(COOKIE).is_none(), "never to another host");
        let bad = RequestHeaders { cookie: Some("a=1\r\nX: y".into()), cookie_host: Some("files.example.com".into()), ..RequestHeaders::default() };
        let r = get_with(&client, &Url::parse("https://files.example.com/x").unwrap(), &bad).build().unwrap();
        assert!(r.headers().get(COOKIE).is_none(), "a value with a line break is dropped");
    }

    // issue: DM-034
    #[test]
    fn cookies_are_pinned_to_scheme_host_and_port() {
        let (scheme, host, port) = cookie_origin("https://files.example.com/a").unwrap();
        let pinned = RequestHeaders {
            cookie: Some("sid=xyz".into()),
            cookie_scheme: Some(scheme),
            cookie_host: Some(host),
            cookie_port: Some(port),
            ..RequestHeaders::default()
        };
        let legacy = RequestHeaders {
            cookie: Some("sid=xyz".into()),
            cookie_host: Some("files.example.com".into()),
            ..RequestHeaders::default()
        };
        let client = Client::new();

        for h in [&pinned, &legacy] {
            let same_default_port = get_with(&client, &Url::parse("https://files.example.com:443/b").unwrap(), h).build().unwrap();
            assert_eq!(same_default_port.headers().get(COOKIE).unwrap(), "sid=xyz");

            let same_case = get_with(&client, &Url::parse("HTTPS://Files.Example.COM/b").unwrap(), h).build().unwrap();
            assert_eq!(same_case.headers().get(COOKIE).unwrap(), "sid=xyz");

            let downgraded = get_with(&client, &Url::parse("http://files.example.com/b").unwrap(), h).build().unwrap();
            assert!(downgraded.headers().get(COOKIE).is_none(), "never downgrade https cookie to http");

            let other_port = get_with(&client, &Url::parse("https://files.example.com:8443/b").unwrap(), h).build().unwrap();
            assert!(other_port.headers().get(COOKIE).is_none(), "never send cookie to a different port");
        }

        // Explicit http + port pin only matches that exact origin.
        let (s2, h2, p2) = cookie_origin("http://127.0.0.1:8080/a").unwrap();
        let http_pin = RequestHeaders {
            cookie: Some("sid=local".into()),
            cookie_scheme: Some(s2),
            cookie_host: Some(h2),
            cookie_port: Some(p2),
            ..RequestHeaders::default()
        };
        let ok = get_with(&client, &Url::parse("http://127.0.0.1:8080/b").unwrap(), &http_pin).build().unwrap();
        assert_eq!(ok.headers().get(COOKIE).unwrap(), "sid=local");
        let wrong_port = get_with(&client, &Url::parse("http://127.0.0.1:8081/b").unwrap(), &http_pin).build().unwrap();
        assert!(wrong_port.headers().get(COOKIE).is_none());
        let wrong_scheme = get_with(&client, &Url::parse("https://127.0.0.1:8080/b").unwrap(), &http_pin).build().unwrap();
        assert!(wrong_scheme.headers().get(COOKIE).is_none());

        assert_eq!(cookie_origin("https://Files.Example.com:8443/a?b"), Some(("https".into(), "files.example.com".into(), 8443)));
        assert_eq!(cookie_origin("http://u@h.example/x"), Some(("http".into(), "h.example".into(), 80)));
        assert_eq!(cookie_origin("https://[::1]:8080/x"), Some(("https".into(), "[::1]".into(), 8080)));
        assert_eq!(cookie_origin("ftp://example.com/a"), None);
        assert_eq!(cookie_origin("nonsense"), None);
    }

    #[test]
    fn url_schemes() {
        assert!(parse_url("https://example.com/a").is_ok());
        assert!(matches!(parse_url("ftp://example.com/a"), Err(EngineError::InvalidUrl(_))));
        assert!(matches!(parse_url("not a url"), Err(EngineError::InvalidUrl(_))));
    }
}
