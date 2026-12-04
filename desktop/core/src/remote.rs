//! Talking to a Monterrey server: a small blocking HTTP(S) client and the rules
//! for server addresses (the same as the iPad app's, app/lib/data/api.dart).

use std::io::Write;
use std::net::IpAddr;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use serde_json::Value;
use ureq::Agent;

/// Why a request failed: the network, or the server's answer.
#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// The server couldn't be reached (offline, refused, timed out, bad TLS).
    Network(String),
    /// The server answered with an error status and message.
    Status(u16, String),
}

impl Error {
    pub fn message(&self) -> String {
        match self {
            Error::Network(e) => format!("The server can't be reached ({e})."),
            Error::Status(_, m) => m.clone(),
        }
    }
    /// The server no longer accepts the token (revoked, or the user was removed).
    pub fn signed_out(&self) -> bool {
        matches!(self, Error::Status(401, _))
    }
}

/// A response passed on as it is (book resources, comic pages, covers).
pub struct Reply {
    pub status: u16,
    pub mime: String,
    pub cache: Option<String>,
    pub body: Vec<u8>,
}

fn agent() -> &'static Agent {
    static AGENT: OnceLock<Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        Agent::config_builder()
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(5)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .user_agent(concat!("MonterreyDesktop/", env!("CARGO_PKG_VERSION")))
            .build()
            .into()
    })
}

/// Largest response read into memory (a big comic page or an EPUB resource).
const MAX_BODY: u64 = 256 << 20;

#[derive(Clone)]
pub struct Client {
    base: String,
    token: Option<String>,
}

impl Client {
    /// `base` is a normalized address from [`server_address`].
    pub fn new(base: &str, token: Option<String>) -> Self {
        Self { base: base.trim_end_matches('/').to_string(), token }
    }

    fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<ureq::http::Response<ureq::Body>, Error> {
        let mut builder = ureq::http::Request::builder().method(method).uri(format!("{}{path}", self.base));
        if let Some(t) = &self.token {
            builder = builder.header("Authorization", format!("Bearer {t}"));
        }
        let result = match body {
            Some(b) => {
                let bytes = serde_json::to_vec(b).unwrap_or_default();
                let req = builder
                    .header("Content-Type", "application/json")
                    .body(bytes)
                    .map_err(|e| Error::Network(e.to_string()))?;
                agent().run(req)
            }
            None => {
                let req = builder.body(()).map_err(|e| Error::Network(e.to_string()))?;
                agent().run(req)
            }
        };
        result.map_err(|e| Error::Network(short(&e.to_string())))
    }

    /// Sends a JSON request and returns the JSON answer (Null for 204).
    /// Error statuses become [`Error::Status`] with the server's message.
    pub fn json(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, Error> {
        let mut res = self.request(method, path, body)?;
        let status = res.status().as_u16();
        let bytes = res
            .body_mut()
            .with_config()
            .limit(MAX_BODY)
            .read_to_vec()
            .map_err(|e| Error::Network(short(&e.to_string())))?;
        let value: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        if (200..300).contains(&status) {
            return Ok(value);
        }
        let message =
            value["error"].as_str().map(String::from).unwrap_or_else(|| format!("The server answered {status}."));
        Err(Error::Status(status, message))
    }

    /// GETs a resource and returns it whatever the status, except 401.
    pub fn get(&self, path: &str) -> Result<Reply, Error> {
        let mut res = self.request("GET", path, None)?;
        let status = res.status().as_u16();
        let header = |name: &str| res.headers().get(name).and_then(|v| v.to_str().ok()).map(String::from);
        let mime = header("content-type").unwrap_or_else(|| "application/octet-stream".into());
        let cache = header("cache-control");
        let body = res
            .body_mut()
            .with_config()
            .limit(MAX_BODY)
            .read_to_vec()
            .map_err(|e| Error::Network(short(&e.to_string())))?;
        if status == 401 {
            return Err(Error::Status(401, "sign in required".into()));
        }
        Ok(Reply { status, mime, cache, body })
    }

    /// Streams a file to `dest`. Returns the file name the server suggests and
    /// its ETag (the server's content fingerprint), if any.
    pub fn download(&self, path: &str, dest: &Path) -> Result<(Option<String>, Option<String>), Error> {
        let mut res = self.request("GET", path, None)?;
        let status = res.status().as_u16();
        if !(200..300).contains(&status) {
            let bytes = res.body_mut().read_to_vec().unwrap_or_default();
            let value: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            let message =
                value["error"].as_str().map(String::from).unwrap_or_else(|| format!("The server answered {status}."));
            return Err(Error::Status(status, message));
        }
        let name =
            res.headers().get("content-disposition").and_then(|v| v.to_str().ok()).and_then(disposition_filename);
        let etag = res.headers().get("etag").and_then(|v| v.to_str().ok()).map(|v| v.trim_matches('"').to_string());
        let mut write = || -> std::io::Result<()> {
            let mut file = std::fs::File::create(dest)?;
            let mut reader = res.body_mut().with_config().limit(u64::MAX).reader();
            std::io::copy(&mut reader, &mut file)?;
            file.flush()?;
            file.sync_all()
        };
        write().map_err(|e| {
            let _ = std::fs::remove_file(dest);
            Error::Network(short(&e.to_string()))
        })?;
        Ok((name, etag))
    }
}

fn short(message: &str) -> String {
    message.chars().take(160).collect()
}

/// The `filename` of a Content-Disposition header, reduced to a plain file name.
fn disposition_filename(header: &str) -> Option<String> {
    let mut name = None;
    for part in header.split(';').map(str::trim) {
        if let Some(v) = part.strip_prefix("filename*=") {
            // RFC 5987: charset''percent-encoded
            let v = v.splitn(3, '\'').nth(2).unwrap_or(v);
            name = Some(crate::util::percent_decode(v));
        } else if let Some(v) = part.strip_prefix("filename=")
            && name.is_none()
        {
            name = Some(v.trim_matches('"').replace("\\\"", "\""));
        }
    }
    let name = name?;
    let base = name.rsplit(['/', '\\']).next().unwrap_or("").trim();
    (!base.is_empty() && base != "." && base != ".." && !base.starts_with('.')).then(|| base.to_string())
}

const ADDRESS_HELP: &str = "Enter a server address such as 192.168.1.10:8080.";

/// Normalizes a typed server address to `scheme://host[:port]`.
///
/// Plain HTTP is allowed only on the local network (private and link-local
/// addresses, `.local` names, and this computer); anything else needs HTTPS.
/// Without a scheme, local hosts get `http` and others `https`.
pub fn server_address(input: &str) -> Result<String, String> {
    let value = input.trim();
    let (explicit, scheme, rest) = match value.split_once("://") {
        Some((s, rest)) => (true, s.to_ascii_lowercase(), rest),
        None => (false, "https".to_string(), value),
    };
    if scheme != "http" && scheme != "https" {
        return Err(ADDRESS_HELP.into());
    }
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    if rest.is_empty() || rest.contains(['/', '?', '#', '@', ' ']) {
        return Err(ADDRESS_HELP.into());
    }
    let (host, port) = if let Some(inner) = rest.strip_prefix('[') {
        let (h, after) = inner.split_once(']').ok_or(ADDRESS_HELP)?;
        let port = match after {
            "" => None,
            p => Some(p.strip_prefix(':').ok_or(ADDRESS_HELP)?),
        };
        (h.to_string(), port)
    } else {
        match rest.rsplit_once(':') {
            Some((h, p)) if !h.contains(':') => (h.to_string(), Some(p)),
            Some(_) => return Err(ADDRESS_HELP.into()), // bare IPv6 needs brackets
            None => (rest.to_string(), None),
        }
    };
    let host = host.to_ascii_lowercase();
    if host.is_empty()
        || (host.parse::<IpAddr>().is_err() && !host.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.'))
    {
        return Err(ADDRESS_HELP.into());
    }
    let port = match port {
        None => None,
        Some(p) => match p.parse::<u16>() {
            Ok(n) if n > 0 => Some(n),
            _ => return Err(ADDRESS_HELP.into()),
        },
    };
    let local = local_host(&host);
    if scheme == "http" && explicit && !local {
        return Err("Use HTTPS for servers outside your local network.".into());
    }
    let scheme = if !explicit && local { "http" } else { scheme.as_str() };
    let host = if host.contains(':') { format!("[{host}]") } else { host };
    Ok(match port {
        Some(p) => format!("{scheme}://{host}:{p}"),
        None => format!("{scheme}://{host}"),
    })
}

/// Private, link-local, carrier-grade NAT (Tailscale) and loopback addresses,
/// `.local` names and `localhost`.
pub fn local_host(host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(a)) => {
            let o = a.octets();
            a.is_private() || a.is_loopback() || a.is_link_local() || (o[0] == 100 && (64..128).contains(&o[1]))
        }
        Ok(IpAddr::V6(a)) => {
            let s = a.segments();
            a.is_loopback() || (s[0] & 0xfe00) == 0xfc00 || (s[0] & 0xffc0) == 0xfe80
        }
        Err(_) => host == "localhost" || host.ends_with(".local"),
    }
}

/// The host part of a normalized address, for showing ("192.168.1.10:8080").
pub fn address_label(address: &str) -> String {
    address.split_once("://").map_or(address, |(_, rest)| rest).to_string()
}

/// What this computer is called on the server's device list.
pub fn device_name() -> String {
    let name = std::fs::read_to_string("/etc/hostname")
        .or_else(|_| std::fs::read_to_string("/proc/sys/kernel/hostname"))
        .ok()
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .or_else(|| std::env::var("HOSTNAME").ok())
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty());
    match name {
        Some(n) => n.chars().take(64).collect(),
        None => "Desktop".into(),
    }
}

/// The platform the server shows next to the device ("linux", "macos", "windows").
pub fn platform() -> &'static str {
    std::env::consts::OS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        assert_eq!(server_address("192.168.1.10:8080").unwrap(), "http://192.168.1.10:8080");
        assert_eq!(server_address(" freya.local:8080/ ").unwrap(), "http://freya.local:8080");
        assert_eq!(server_address("localhost:8080").unwrap(), "http://localhost:8080");
        assert_eq!(server_address("http://127.0.0.1:8080").unwrap(), "http://127.0.0.1:8080");
        assert_eq!(server_address("books.example.com").unwrap(), "https://books.example.com");
        assert_eq!(server_address("https://192.168.1.10").unwrap(), "https://192.168.1.10");
        assert_eq!(server_address("[fd00::1]:8080").unwrap(), "http://[fd00::1]:8080");
        assert_eq!(server_address("100.101.1.2:80").unwrap(), "http://100.101.1.2:80");
        assert!(server_address("http://books.example.com").is_err());
        assert!(server_address("ftp://192.168.1.10").is_err());
        assert!(server_address("192.168.1.10:0").is_err());
        assert!(server_address("192.168.1.10/books").is_err());
        assert!(server_address("user@192.168.1.10").is_err());
        assert!(server_address("fd00::1").is_err());
        assert!(server_address("").is_err());
    }

    #[test]
    fn content_disposition() {
        assert_eq!(disposition_filename("attachment; filename=\"Middlemarch.epub\""), Some("Middlemarch.epub".into()));
        assert_eq!(disposition_filename("attachment; filename*=utf-8''Caf%C3%A9.epub"), Some("Café.epub".into()));
        assert_eq!(disposition_filename("attachment; filename=\"../../etc/passwd\""), Some("passwd".into()));
        assert_eq!(disposition_filename("attachment; filename=\"..\""), None);
        assert_eq!(disposition_filename("attachment"), None);
    }
}
