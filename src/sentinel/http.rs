use http_body_util::BodyExt as _;
use std::io::Read as _;

pub const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
pub const RESPONSE_BYTES_MAX: usize = sentinel::sources::BODY_BYTES_MAX;
pub const TOKEN_FILE_BYTES_MAX: usize = 64 * 1024;
pub const ERROR_EXCERPT_CHARS: usize = 512;
pub const USER_AGENT: &str = concat!("garimpo-sentinel/", env!("CARGO_PKG_VERSION"));

const URL_MAX_LEN: usize = 2_048;

const _: () = assert!(!TIMEOUT.is_zero());

#[derive(Debug)]
pub enum Error {
    Url { url: String, reason: &'static str },
    Token { reason: String },
    Connect { authority: String, message: String },
    Tls { message: String },
    Protocol { message: String },
    Timeout { after: std::time::Duration },
    Status { status: http::StatusCode, path: String, excerpt: String },
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Url { url, reason } => write!(formatter, "{url:?}: {reason}"),
            Self::Token { reason } => write!(formatter, "token: {reason}"),
            Self::Connect { authority, message } => {
                write!(formatter, "connect to {authority}: {message}")
            },
            Self::Tls { message } => write!(formatter, "tls: {message}"),
            Self::Protocol { message } => write!(formatter, "http: {message}"),
            Self::Timeout { after } => write!(formatter, "no answer within {after:?}"),
            Self::Status { status, path, excerpt } => {
                write!(formatter, "{path}: {status}: {excerpt}")
            },
        }
    }
}

impl std::error::Error for Error {}

pub struct Token(zeroize::Zeroizing<String>);

impl Token {
    pub fn read(path: &std::path::Path) -> Result<Self, Error> {
        let file = std::fs::File::open(path)
            .map_err(|error| Error::Token { reason: format!("{}: {error}", path.display()) })?;
        let mut bytes = zeroize::Zeroizing::new(Vec::with_capacity(TOKEN_FILE_BYTES_MAX + 1));
        let limit = u64::try_from(TOKEN_FILE_BYTES_MAX + 1).unwrap_or(u64::MAX);
        file.take(limit)
            .read_to_end(&mut bytes)
            .map_err(|error| Error::Token { reason: format!("{}: {error}", path.display()) })?;
        if bytes.len() > TOKEN_FILE_BYTES_MAX {
            return Err(Error::Token {
                reason: format!("{}: over {TOKEN_FILE_BYTES_MAX} bytes", path.display()),
            });
        }
        let text = std::str::from_utf8(&bytes)
            .map_err(|_| Error::Token { reason: format!("{}: not UTF-8", path.display()) })?;
        Self::new(text.trim())
    }

    pub fn new(value: &str) -> Result<Self, Error> {
        if value.is_empty() {
            return Err(Error::Token { reason: "empty".to_owned() });
        }
        if value.chars().any(|character| character.is_whitespace() || character.is_control()) {
            return Err(Error::Token {
                reason: "holds whitespace or control characters".to_owned(),
            });
        }
        let header = zeroize::Zeroizing::new(format!("Bearer {value}"));
        if http::HeaderValue::from_str(&header).is_err() {
            return Err(Error::Token { reason: "is not a valid header value".to_owned() });
        }
        Ok(Self(header))
    }

    fn header(&self) -> Result<http::HeaderValue, Error> {
        let mut value = http::HeaderValue::from_str(&self.0)
            .map_err(|_| Error::Token { reason: "is not a valid header value".to_owned() })?;
        value.set_sensitive(true);
        Ok(value)
    }
}

impl std::fmt::Debug for Token {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Token([REDACTED])")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    https: bool,
    host: String,
    port: u16,
    base_path: String,
}

impl Endpoint {
    pub fn parse(url: &str) -> Result<Self, Error> {
        let invalid = |reason| Error::Url { url: url.to_owned(), reason };
        if url.len() > URL_MAX_LEN {
            return Err(invalid("longer than 2048 bytes"));
        }
        let (https, rest) = if let Some(rest) = url.strip_prefix("https://") {
            (true, rest)
        } else if let Some(rest) = url.strip_prefix("http://") {
            (false, rest)
        } else {
            return Err(invalid("starts with https:// or http://"));
        };
        if rest.contains(['?', '#', '@', ' ', '\\']) || rest.chars().any(char::is_control) {
            return Err(invalid("holds no query, fragment, credentials or spaces"));
        }
        let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
        if authority.starts_with('[') {
            return Err(invalid("names a host by DNS name or IPv4 address"));
        }
        let (host, port) = match authority.split_once(':') {
            Some((host, port)) => {
                (host, port.parse::<u16>().map_err(|_| invalid("has a bad port"))?)
            },
            None => (authority, if https { 443 } else { 80 }),
        };
        if host.is_empty() || port == 0 {
            return Err(invalid("names a host and a non-zero port"));
        }
        let base_path = format!("/{}", path.trim_matches('/'));
        let base_path = if base_path == "/" { String::new() } else { base_path };
        Ok(Self { https, host: host.to_owned(), port, base_path })
    }

    #[must_use]
    pub fn authority(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }

    #[must_use]
    pub fn host_header(&self) -> String {
        let default = if self.https { 443 } else { 80 };
        if self.port == default { self.host.clone() } else { self.authority() }
    }
}

pub struct Response {
    pub status: http::StatusCode,
    pub body: bytes::Bytes,
}

pub struct Client {
    endpoint: Endpoint,
    token: Token,
    accept: &'static str,
    extra: Vec<(http::HeaderName, http::HeaderValue)>,
    tls: std::sync::Arc<rustls::ClientConfig>,
    timeout: std::time::Duration,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Client")
            .field("endpoint", &self.endpoint)
            .field("token", &self.token)
            .finish_non_exhaustive()
    }
}

impl Client {
    pub fn new(endpoint: Endpoint, token: Token, accept: &'static str) -> Result<Self, Error> {
        Ok(Self {
            endpoint,
            token,
            accept,
            extra: Vec::new(),
            tls: std::sync::Arc::new(tls_config()?),
            timeout: TIMEOUT,
        })
    }

    #[must_use]
    pub fn with_header(mut self, name: &'static str, value: &'static str) -> Self {
        self.extra
            .push((http::HeaderName::from_static(name), http::HeaderValue::from_static(value)));
        self
    }

    #[must_use]
    pub const fn with_timeout(mut self, timeout: std::time::Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub async fn get(&self, path_and_query: &str) -> Result<Response, Error> {
        self.send(http::Method::GET, path_and_query, None).await
    }

    pub async fn json(
        &self,
        method: http::Method,
        path: &str,
        body: &serde_json::Value,
    ) -> Result<Response, Error> {
        let bytes = serde_json::to_vec(body)
            .map_err(|error| Error::Protocol { message: error.to_string() })?;
        self.send(method, path, Some(bytes)).await
    }

    pub async fn send(
        &self,
        method: http::Method,
        path_and_query: &str,
        body: Option<Vec<u8>>,
    ) -> Result<Response, Error> {
        assert!(path_and_query.starts_with('/'));
        let target = format!("{}{path_and_query}", self.endpoint.base_path);
        let mut builder = http::Request::builder()
            .method(method)
            .uri(&target)
            .header(http::header::HOST, self.endpoint.host_header())
            .header(http::header::ACCEPT, self.accept)
            .header(http::header::USER_AGENT, USER_AGENT)
            .header(http::header::CONNECTION, "close")
            .header(http::header::AUTHORIZATION, self.token.header()?);
        for (name, value) in &self.extra {
            builder = builder.header(name, value);
        }
        let payload = match body {
            Some(bytes) => {
                builder = builder.header(http::header::CONTENT_TYPE, "application/json");
                bytes::Bytes::from(bytes)
            },
            None => bytes::Bytes::new(),
        };
        let request = builder
            .body(http_body_util::Full::new(payload))
            .map_err(|error| Error::Protocol { message: error.to_string() })?;
        let response = tokio::time::timeout(self.timeout, self.exchange(request))
            .await
            .map_err(|_| Error::Timeout { after: self.timeout })??;
        if !response.status.is_success() {
            let text = String::from_utf8_lossy(&response.body);
            return Err(Error::Status {
                status: response.status,
                path: path_only(path_and_query).to_owned(),
                excerpt: sentinel::finding::one_line(&text, ERROR_EXCERPT_CHARS),
            });
        }
        Ok(response)
    }

    async fn exchange(
        &self,
        request: http::Request<http_body_util::Full<bytes::Bytes>>,
    ) -> Result<Response, Error> {
        let authority = self.endpoint.authority();
        let tcp = tokio::net::TcpStream::connect(&authority).await.map_err(|error| {
            Error::Connect { authority: authority.clone(), message: error.to_string() }
        })?;
        if !self.endpoint.https {
            return on_stream(tcp, request).await;
        }
        let server_name = rustls::pki_types::ServerName::try_from(self.endpoint.host.clone())
            .map_err(|error| Error::Tls { message: error.to_string() })?;
        let connector = tokio_rustls::TlsConnector::from(std::sync::Arc::clone(&self.tls));
        let stream = connector
            .connect(server_name, tcp)
            .await
            .map_err(|error| Error::Tls { message: error.to_string() })?;
        on_stream(stream, request).await
    }
}

fn path_only(path_and_query: &str) -> &str {
    path_and_query.split_once('?').map_or(path_and_query, |(path, _)| path)
}

fn tls_config() -> Result<rustls::ClientConfig, Error> {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    assert!(!roots.is_empty());
    #[expect(deprecated, reason = "ring builds with stdenv.cc in Nix without cmake")]
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    Ok(rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|error| Error::Tls { message: error.to_string() })?
        .with_root_certificates(roots)
        .with_no_client_auth())
}

struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn on_stream<S>(
    stream: S,
    request: http::Request<http_body_util::Full<bytes::Bytes>>,
) -> Result<Response, Error>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let io = hyper_util::rt::TokioIo::new(stream);
    let (mut sender, connection) = hyper::client::conn::http1::handshake(io)
        .await
        .map_err(|error| Error::Protocol { message: error.to_string() })?;
    let driver = AbortOnDrop(tokio::spawn(async move {
        if let Err(error) = connection.await {
            tracing::debug!(%error, "a sentinel http connection ended");
        }
    }));
    let response = sender
        .send_request(request)
        .await
        .map_err(|error| Error::Protocol { message: error.to_string() })?;
    let status = response.status();
    let limited = http_body_util::Limited::new(response.into_body(), RESPONSE_BYTES_MAX);
    let collected =
        limited.collect().await.map_err(|error| Error::Protocol { message: error.to_string() })?;
    let body = collected.to_bytes();
    assert!(body.len() <= RESPONSE_BYTES_MAX);
    drop(driver);
    Ok(Response { status, body })
}

#[must_use]
pub fn query(pairs: &[(&str, &str)]) -> String {
    let encoded: Vec<String> = pairs
        .iter()
        .map(|(key, value)| {
            format!(
                "{}={}",
                sentinel::render::percent_encode(key),
                sentinel::render::percent_encode(value)
            )
        })
        .collect();
    encoded.join("&")
}
