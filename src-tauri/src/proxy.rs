//! In-process bearer auth proxy (issue #3 — "the lock").
//!
//! Listens on `127.0.0.1:PROXY_PORT`, requires `Authorization: Bearer <token>`,
//! and stream-forwards authorized requests to Ollama at `127.0.0.1:11434`
//! (or wherever `OLLAMA_HOST` / the `ollama_host` setting points, see `upstream`).
//! Unauthorized → 401. Loopback-only: `tailscale serve` is the sole external
//! path in (see the pairing proof — loopback is tighter than binding the
//! Tailscale interface, the endpoint is unreachable on the LAN without the mesh).
//!
//! This is a direct port of `handrun/auth_proxy.py`, which we validated
//! end-to-end against the live iOS app.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::{
    body::Body,
    extract::{Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::any,
    Router,
};
use tokio::sync::RwLock;

/// Preferred port; if something else holds it we try the next few.
pub const PROXY_PORT: u16 = 11435;
const PORT_ATTEMPTS: u16 = 10;
const DEFAULT_UPSTREAM: &str = "http://127.0.0.1:11434";

/// Ollama's base URL: the `ollama_host` setting, else the `OLLAMA_HOST`
/// environment variable, else `127.0.0.1:11434`. Read once at launch.
/// (Plain http only: this build has no TLS client for an https Ollama.)
pub fn upstream() -> &'static str {
    static UPSTREAM: OnceLock<String> = OnceLock::new();
    UPSTREAM.get_or_init(|| {
        let setting = crate::settings::load().ollama_host;
        let env = std::env::var("OLLAMA_HOST").ok();
        ollama_base_url(setting.as_deref().or(env.as_deref()))
    })
}

/// Turn an `OLLAMA_HOST`-style value into a base URL, following Ollama's own
/// parsing (scheme optional, port defaults to 11434; 80/443 when a scheme is
/// given). A bind-everything address (`0.0.0.0`, `::`) means "reach it on
/// this machine", so we connect over loopback instead.
fn ollama_base_url(raw: Option<&str>) -> String {
    let s = raw.map(str::trim).unwrap_or("");
    if s.is_empty() {
        return DEFAULT_UPSTREAM.into();
    }
    let (scheme, rest, default_port) = match s.split_once("://") {
        Some(("https", r)) => ("https", r, 443),
        Some(("http", r)) => ("http", r, 80),
        Some((_, r)) => ("http", r, 11434),
        None => ("http", s, 11434),
    };
    let hostport = rest.split('/').next().unwrap_or("");
    let (host, port) = split_host_port(hostport).unwrap_or((hostport, default_port));
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let host = match host {
        "" | "0.0.0.0" | "::" => "127.0.0.1",
        h => h,
    };
    if host.contains(':') {
        format!("{scheme}://[{host}]:{port}")
    } else {
        format!("{scheme}://{host}:{port}")
    }
}

/// Ollama is configured on this machine (not another computer), so starting
/// it ourselves makes sense.
pub fn upstream_is_local() -> bool {
    let u = upstream();
    u.contains("://127.0.0.1:") || u.contains("://localhost:") || u.contains("://[::1]:")
}

/// `host:port` / `[v6]:port` / `:port` → (host, port); None when there is no
/// usable port (a bare host, or a bare IPv6 address).
fn split_host_port(s: &str) -> Option<(&str, u16)> {
    let (host, port) = if let Some(rest) = s.strip_prefix('[') {
        let (h, after) = rest.split_once(']')?;
        (h, after.strip_prefix(':')?)
    } else {
        let (h, p) = s.rsplit_once(':')?;
        if h.contains(':') {
            return None;
        }
        (h, p)
    };
    Some((host, port.parse().ok()?))
}

/// Largest request body we accept. Chat requests with a few photos are well
/// under this; anything bigger is refused with 413 instead of held in memory.
pub const MAX_BODY_BYTES: usize = 100 * 1024 * 1024;

/// Shared token; swappable at runtime for rotation.
#[derive(Clone)]
pub struct ProxyState {
    pub token: Arc<RwLock<String>>,
    client: reqwest::Client,
    /// Unix seconds of the last request the phone made with the right key
    /// (0 = none since launch). Our own link checks don't count.
    last_used: Arc<AtomicU64>,
}

/// Marks the app's own link self-check, so it isn't mistaken for the phone.
pub const PROBE_HEADER: &str = "x-myllm-connect-probe";

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl ProxyState {
    pub fn new(token: String) -> Self {
        Self {
            token: Arc::new(RwLock::new(token)),
            // Connect timeout only: chat responses stream for as long as the
            // model generates, so an overall timeout would cut them off.
            client: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(5))
                .build()
                .unwrap_or_default(),
            last_used: Arc::new(AtomicU64::new(0)),
        }
    }

    /// Seconds since the phone last used the link; None if not since launch.
    pub fn last_used_secs_ago(&self) -> Option<u64> {
        match self.last_used.load(Ordering::Relaxed) {
            0 => None,
            t => Some(now_secs().saturating_sub(t)),
        }
    }
}

/// Bind the loopback listener synchronously, so the caller knows the real port
/// (and any failure) before the UI offers to share. Falls back to the next few
/// ports when the preferred one is taken.
pub fn bind() -> Result<(std::net::TcpListener, u16), String> {
    let mut last_err = None;
    for port in PROXY_PORT..PROXY_PORT + PORT_ATTEMPTS {
        match std::net::TcpListener::bind(("127.0.0.1", port)) {
            Ok(l) => return Ok((l, port)),
            Err(e) => last_err = Some(e),
        }
    }
    Err(format!(
        "ports {}–{} are all in use ({})",
        PROXY_PORT,
        PROXY_PORT + PORT_ATTEMPTS - 1,
        last_err.map(|e| e.to_string()).unwrap_or_default()
    ))
}

/// Run the proxy on an already-bound listener (call from inside a tokio runtime).
pub async fn serve(listener: std::net::TcpListener, state: ProxyState) -> std::io::Result<()> {
    let app = Router::new()
        .route("/", any(forward))
        .route("/*path", any(forward))
        .with_state(state);
    listener.set_nonblocking(true)?;
    let listener = tokio::net::TcpListener::from_std(listener)?;
    axum::serve(listener, app).await
}

/// Compare without short-circuiting on the first differing byte, so response
/// timing doesn't leak how much of a guessed token was right.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn authorized(headers: &HeaderMap, token: &str) -> bool {
    headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(|got| constant_time_eq(got.as_bytes(), token.as_bytes()))
        .unwrap_or(false)
}

async fn forward(State(state): State<ProxyState>, req: Request) -> Response {
    {
        let token = state.token.read().await;
        if !authorized(req.headers(), &token) {
            return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
        }
    }

    // Rebuild the upstream URL: same path + query, pointed at Ollama.
    let path_q = req
        .uri()
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or("/");
    let url = format!("{}{path_q}", upstream());

    let method = req.method().clone();
    let mut headers = req.headers().clone();
    headers.remove(axum::http::header::AUTHORIZATION);
    headers.remove(axum::http::header::HOST);
    if headers.remove(PROBE_HEADER).is_none() {
        state.last_used.store(now_secs(), Ordering::Relaxed);
    }

    // Refuse a declared oversize body before reading any of it; a chunked
    // body with no length is cut off once it passes the same limit.
    if declared_too_large(&headers, MAX_BODY_BYTES) {
        return (StatusCode::PAYLOAD_TOO_LARGE, "request too large").into_response();
    }
    let body_bytes = match read_body(req.into_body(), MAX_BODY_BYTES).await {
        Ok(b) => b,
        Err(status) => return (status, "request too large or unreadable").into_response(),
    };

    let upstream = state
        .client
        .request(method, &url)
        .headers(headers)
        .body(body_bytes)
        .send()
        .await;

    match upstream {
        Ok(resp) => {
            let status = resp.status();
            let mut builder = Response::builder().status(status);
            for (k, v) in resp.headers() {
                // skip hop-by-hop; reqwest already de-chunks, let axum re-frame
                if k == axum::http::header::TRANSFER_ENCODING {
                    continue;
                }
                builder = builder.header(k, v);
            }
            // Stream the body through so NDJSON chat streaming stays incremental.
            let stream = resp.bytes_stream();
            builder
                .body(Body::from_stream(stream))
                .unwrap_or_else(|_| StatusCode::BAD_GATEWAY.into_response())
        }
        Err(_) => (StatusCode::BAD_GATEWAY, "upstream unreachable").into_response(),
    }
}

/// The request says up front that its body is bigger than `limit`.
fn declared_too_large(headers: &HeaderMap, limit: usize) -> bool {
    headers
        .get(axum::http::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok())
        .is_some_and(|len| len > limit as u64)
}

/// Read the whole body, but stop as soon as it passes `limit`:
/// 413 when it is too big, 400 when the client's body breaks off.
async fn read_body(body: Body, limit: usize) -> Result<axum::body::Bytes, StatusCode> {
    use futures_util::StreamExt;
    let mut stream = body.into_data_stream();
    let mut buf = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| StatusCode::BAD_REQUEST)?;
        if buf.len() + chunk.len() > limit {
            return Err(StatusCode::PAYLOAD_TOO_LARGE);
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf.into())
}

/// Shared client for quick local probes; short timeout so a hung Ollama shows
/// up as "not running" instead of freezing the UI.
fn probe_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap_or_default()
    })
}

/// Quick check that Ollama is reachable (used by the UI before sharing).
pub async fn ollama_up() -> bool {
    probe_client()
        .get(format!("{}/api/tags", upstream()))
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}

/// Names of the models Ollama has loaded in memory right now (`/api/ps`).
pub async fn loaded_models() -> Vec<String> {
    async fn fetch() -> Option<Vec<String>> {
        let v: serde_json::Value = probe_client()
            .get(format!("{}/api/ps", upstream()))
            .send()
            .await
            .ok()?
            .json()
            .await
            .ok()?;
        Some(
            v.get("models")?
                .as_array()?
                .iter()
                .filter_map(|m| m.get("name")?.as_str().map(String::from))
                .collect(),
        )
    }
    fetch().await.unwrap_or_default()
}

/// Does the phone's address actually reach us? Calls the secure link from
/// this machine, with the key, the way the phone would; marked as a probe so
/// it doesn't count as the phone using it.
pub async fn link_works(https_url: &str, token: &str) -> bool {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    let client = CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap_or_default()
    });
    client
        .get(format!("{}/api/version", https_url.trim_end_matches('/')))
        .bearer_auth(token)
        .header(PROBE_HEADER, "1")
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}

/// Every model id Ollama has, in its order; None if Ollama didn't answer.
pub async fn models() -> Option<Vec<String>> {
    let v: serde_json::Value = probe_client()
        .get(format!("{}/api/tags", upstream()))
        .send()
        .await
        .ok()?
        .json()
        .await
        .ok()?;
    Some(
        v.get("models")?
            .as_array()?
            .iter()
            .filter_map(|m| m.get("name")?.as_str().map(String::from))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_compare() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"ab"));
    }

    #[test]
    fn ollama_host_forms() {
        let u = |s| ollama_base_url(Some(s));
        assert_eq!(ollama_base_url(None), "http://127.0.0.1:11434");
        assert_eq!(u("  "), "http://127.0.0.1:11434");
        assert_eq!(u("0.0.0.0"), "http://127.0.0.1:11434");
        assert_eq!(u("0.0.0.0:11500"), "http://127.0.0.1:11500");
        assert_eq!(u(":11500"), "http://127.0.0.1:11500");
        assert_eq!(u("localhost"), "http://localhost:11434");
        assert_eq!(u("192.168.1.5:8080"), "http://192.168.1.5:8080");
        assert_eq!(u("http://example.lan"), "http://example.lan:80");
        assert_eq!(u("http://example.lan:9000/"), "http://example.lan:9000");
        assert_eq!(u("https://example.lan"), "https://example.lan:443");
        assert_eq!(u("[::]:11500"), "http://127.0.0.1:11500");
        assert_eq!(u("::1"), "http://[::1]:11434");
        assert_eq!(u("[::1]:11500"), "http://[::1]:11500");
    }

    #[test]
    fn content_length_over_limit_is_refused() {
        let mut h = HeaderMap::new();
        assert!(!declared_too_large(&h, 10));
        h.insert(axum::http::header::CONTENT_LENGTH, "10".parse().unwrap());
        assert!(!declared_too_large(&h, 10));
        h.insert(axum::http::header::CONTENT_LENGTH, "11".parse().unwrap());
        assert!(declared_too_large(&h, 10));
        h.insert(
            axum::http::header::CONTENT_LENGTH,
            "99999999999999999999".parse().unwrap(),
        );
        assert!(
            !declared_too_large(&h, 10),
            "unparseable: left to read_body"
        );
    }

    #[tokio::test]
    async fn body_read_stops_at_limit() {
        let ok = read_body(Body::from(vec![0u8; 10]), 10).await;
        assert_eq!(ok.map(|b| b.len()), Ok(10));
        let big = read_body(Body::from(vec![0u8; 11]), 10).await;
        assert_eq!(big, Err(StatusCode::PAYLOAD_TOO_LARGE));
    }

    #[test]
    fn bind_falls_back_when_port_taken() {
        let (first, p1) = bind().expect("first bind");
        let (_second, p2) = bind().expect("second bind");
        assert_ne!(p1, p2);
        drop(first);
    }
}
