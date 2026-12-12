use http_body_util::BodyExt as _;
use rustls_pki_types::pem::PemObject as _;
use std::io::Read as _;

pub const DEFAULT_SERVICE_ACCOUNT_DIR: &str = "/var/run/secrets/kubernetes.io/serviceaccount";
pub const DEFAULT_REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
const RESPONSE_BODY_MAX_BYTES: usize = 8 * 1024 * 1024;
const CA_CERT_PEM_BYTES_MAX: usize = 1024 * 1024;
const CA_CERTS_MAX: usize = 128;
const TOKEN_BYTES_MAX: usize = 64 * 1024;
const NAMESPACE_BYTES_MAX: usize = 256;

const _: () = assert!(crate::spec::LOG_READ_MAX_BYTES <= RESPONSE_BODY_MAX_BYTES);
const _: () = assert!(CA_CERTS_MAX > 0);
const _: () = assert!(TOKEN_BYTES_MAX > 0);
const _: () = assert!(NAMESPACE_BYTES_MAX > 63);
const _: () = assert!(!DEFAULT_REQUEST_TIMEOUT.is_zero());

#[derive(Clone)]
struct BearerToken(zeroize::Zeroizing<String>);

impl BearerToken {
    fn parse(raw: String) -> Result<Self, crate::error::RunnerError> {
        let wrapped = zeroize::Zeroizing::new(raw);
        if wrapped.is_empty() {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "bearer_token",
                reason: "must not be empty".to_owned(),
            });
        }
        if wrapped.len() > TOKEN_BYTES_MAX {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "bearer_token",
                reason: format!("must be at most {TOKEN_BYTES_MAX} bytes"),
            });
        }
        if wrapped.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "bearer_token",
                reason: "must not contain whitespace or control characters".to_owned(),
            });
        }
        let header = zeroize::Zeroizing::new(format!("Bearer {}", wrapped.as_str()));
        if let Err(error) = http::header::HeaderValue::from_str(header.as_str()) {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "bearer_token",
                reason: format!("invalid HTTP authorization header value: {error}"),
            });
        }
        assert!(header.starts_with("Bearer "));
        Ok(Self(header))
    }

    fn as_header_value(&self) -> &str {
        self.0.as_str()
    }
}

impl std::fmt::Debug for BearerToken {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("BearerToken([REDACTED])")
    }
}

#[derive(Clone)]
enum K8sTransport {
    Http,
    Https {
        server_name: rustls_pki_types::ServerName<'static>,
        tls: std::sync::Arc<rustls::ClientConfig>,
    },
}

#[derive(Clone)]
struct K8sEndpoint {
    authority: String,
    transport: K8sTransport,
}

impl std::fmt::Debug for K8sEndpoint {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("K8sEndpoint")
            .field("authority", &self.authority)
            .field("tls", &matches!(self.transport, K8sTransport::Https { .. }))
            .finish()
    }
}

impl K8sEndpoint {
    fn build(
        host: &str,
        port: u16,
        tls: Option<std::sync::Arc<rustls::ClientConfig>>,
    ) -> Result<Self, crate::error::RunnerError> {
        let Some(port) = std::num::NonZeroU16::new(port) else {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "port",
                reason: "must be non-zero".to_owned(),
            });
        };
        validate_host(host)?;
        let authority = format_authority(host, port);
        if let Err(error) = http::header::HeaderValue::from_str(&authority) {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "host",
                reason: format!("invalid HTTP Host header '{authority}': {error}"),
            });
        }
        let transport =
            match tls {
                Some(tls_config) => {
                    let server_name = rustls_pki_types::ServerName::try_from(host.to_owned())
                        .map_err(|error| crate::error::RunnerError::Tls {
                            message: format!("invalid server name '{host}': {error}"),
                        })?;
                    K8sTransport::Https { server_name, tls: tls_config }
                },
                None => K8sTransport::Http,
            };
        assert_ne!(authority, "");
        Ok(Self { authority, transport })
    }

    fn authority(&self) -> &str {
        self.authority.as_str()
    }
}

struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[derive(Clone, Debug)]
pub struct K8sClient {
    endpoint: K8sEndpoint,
    token: BearerToken,
    config: crate::k8s_manifest::K8sRunnerConfig,
    request_timeout: std::time::Duration,
}

impl K8sClient {
    pub fn in_cluster(
        config: crate::k8s_manifest::K8sRunnerConfig,
    ) -> Result<Self, crate::error::RunnerError> {
        let host = read_k8s_env("KUBERNETES_SERVICE_HOST")?;
        let port_raw = read_k8s_env("KUBERNETES_SERVICE_PORT")?;
        let port =
            port_raw.parse::<u16>().map_err(|error| crate::error::RunnerError::InvalidConfig {
                field: "KUBERNETES_SERVICE_PORT",
                reason: format!("invalid port '{port_raw}': {error}"),
            })?;
        Self::from_service_account_dir(
            &host,
            port,
            std::path::Path::new(DEFAULT_SERVICE_ACCOUNT_DIR),
            config,
        )
    }

    pub fn from_service_account_dir(
        host: &str,
        port: u16,
        service_account_dir: &std::path::Path,
        mut config: crate::k8s_manifest::K8sRunnerConfig,
    ) -> Result<Self, crate::error::RunnerError> {
        let token_path = service_account_dir.join("token");
        let token_bytes = zeroize::Zeroizing::new(read_bounded_file(
            &token_path,
            TOKEN_BYTES_MAX,
            "read service account token",
        )?);
        let token_text = std::str::from_utf8(token_bytes.as_slice()).map_err(|error| {
            crate::error::RunnerError::InvalidConfig {
                field: "token",
                reason: format!("service account token is not valid UTF-8: {error}"),
            }
        })?;
        let token = token_text.trim().to_owned();
        if token.is_empty() {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "token",
                reason: "service account token file is empty".to_owned(),
            });
        }

        let ca_path = service_account_dir.join("ca.crt");
        let ca_pem =
            read_bounded_file(&ca_path, CA_CERT_PEM_BYTES_MAX, "read service account ca.crt")?;

        let namespace_path = service_account_dir.join("namespace");
        match read_bounded_file(
            &namespace_path,
            NAMESPACE_BYTES_MAX,
            "read service account namespace",
        ) {
            Ok(bytes) => {
                let raw = String::from_utf8(bytes).map_err(|error| {
                    crate::error::RunnerError::InvalidConfig {
                        field: "namespace",
                        reason: format!("service account namespace is not valid UTF-8: {error}"),
                    }
                })?;
                let namespace = raw.trim().to_owned();
                if namespace.is_empty() {
                    return Err(crate::error::RunnerError::InvalidConfig {
                        field: "namespace",
                        reason: "service account namespace file is empty".to_owned(),
                    });
                }
                config.namespace = namespace;
            },
            Err(crate::error::RunnerError::Io { source, .. })
                if source.kind() == std::io::ErrorKind::NotFound => {},
            Err(error) => return Err(error),
        }

        Self::new_https(host, port, token, &ca_pem, config)
    }

    pub fn new_https(
        host: &str,
        port: u16,
        bearer_token: String,
        ca_cert_pem: &[u8],
        config: crate::k8s_manifest::K8sRunnerConfig,
    ) -> Result<Self, crate::error::RunnerError> {
        config.validate()?;
        let token = BearerToken::parse(bearer_token)?;
        let tls_config = build_tls_config(ca_cert_pem)?;
        let endpoint = K8sEndpoint::build(host, port, Some(std::sync::Arc::new(tls_config)))?;
        Ok(Self { endpoint, token, config, request_timeout: DEFAULT_REQUEST_TIMEOUT })
    }

    pub fn new_http(
        host: &str,
        port: u16,
        bearer_token: String,
        config: crate::k8s_manifest::K8sRunnerConfig,
    ) -> Result<Self, crate::error::RunnerError> {
        config.validate()?;
        let token = BearerToken::parse(bearer_token)?;
        let endpoint = K8sEndpoint::build(host, port, None)?;
        Ok(Self { endpoint, token, config, request_timeout: DEFAULT_REQUEST_TIMEOUT })
    }

    pub fn with_request_timeout(
        mut self,
        timeout: std::time::Duration,
    ) -> Result<Self, crate::error::RunnerError> {
        if timeout.is_zero() {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "request_timeout",
                reason: "must be greater than zero".to_owned(),
            });
        }
        self.request_timeout = timeout;
        Ok(self)
    }

    #[must_use]
    pub fn config(&self) -> &crate::k8s_manifest::K8sRunnerConfig {
        &self.config
    }

    async fn send_request(
        &self,
        method: http::Method,
        path_and_query: &str,
        accept: &str,
        body: Option<Vec<u8>>,
    ) -> Result<(http::StatusCode, bytes::Bytes), crate::error::RunnerError> {
        assert!(path_and_query.starts_with('/'));
        assert!(!self.request_timeout.is_zero());

        let authority = self.endpoint.authority();
        let mut builder = http::Request::builder()
            .method(method)
            .uri(path_and_query)
            .header(http::header::HOST, authority)
            .header(http::header::ACCEPT, accept)
            .header(http::header::CONNECTION, "close")
            .header(http::header::AUTHORIZATION, self.token.as_header_value());
        let body_bytes = match body {
            Some(raw) => {
                builder = builder.header(http::header::CONTENT_TYPE, "application/json");
                bytes::Bytes::from(raw)
            },
            None => bytes::Bytes::new(),
        };
        let request = builder.body(http_body_util::Full::new(body_bytes)).map_err(|error| {
            crate::error::RunnerError::Http {
                context: "build kubernetes http request",
                message: error.to_string(),
            }
        })?;

        tokio::time::timeout(self.request_timeout, self.execute_http1(authority, request))
            .await
            .map_err(|_elapsed| crate::error::RunnerError::Http {
                context: "kubernetes api request",
                message: format!("timed out after {:?}", self.request_timeout),
            })?
    }

    async fn execute_http1(
        &self,
        authority: &str,
        request: http::Request<http_body_util::Full<bytes::Bytes>>,
    ) -> Result<(http::StatusCode, bytes::Bytes), crate::error::RunnerError> {
        let tcp = tokio::net::TcpStream::connect(authority).await.map_err(|source| {
            crate::error::RunnerError::Io { context: "connect to kubernetes api server", source }
        })?;

        match &self.endpoint.transport {
            K8sTransport::Https { server_name, tls } => {
                let connector = tokio_rustls::TlsConnector::from(std::sync::Arc::clone(tls));
                let tls_stream =
                    connector.connect(server_name.clone(), tcp).await.map_err(|source| {
                        crate::error::RunnerError::Io {
                            context: "tls handshake with kubernetes api server",
                            source,
                        }
                    })?;
                send_on_stream(tls_stream, request).await
            },
            K8sTransport::Http => send_on_stream(tcp, request).await,
        }
    }

    async fn list_job_pods(
        &self,
        handle: &crate::spec::JobHandle,
    ) -> Result<Vec<K8sPod>, crate::error::RunnerError> {
        let path = format!(
            "/api/v1/namespaces/{}/pods?labelSelector=job-name%3D{}",
            self.config.namespace,
            handle.as_str(),
        );
        let (status, body) =
            self.send_request(http::Method::GET, &path, "application/json", None).await?;
        if !status.is_success() {
            return Err(parse_api_error(status, &body));
        }
        let list: K8sPodList =
            serde_json::from_slice(&body).map_err(|error| crate::error::RunnerError::Parse {
                context: "kubernetes pod list",
                message: error.to_string(),
            })?;
        Ok(list.items)
    }
}

#[async_trait::async_trait]
impl crate::spec::Runner for K8sClient {
    async fn submit(
        &self,
        spec: &crate::spec::RunSpec,
    ) -> Result<crate::spec::JobHandle, crate::error::RunnerError> {
        let expected_handle = crate::spec::JobHandle::for_run(spec.run_id);
        let manifest = crate::k8s_manifest::build_job_manifest(spec, &self.config)?;
        let payload =
            serde_json::to_vec(&manifest).map_err(|error| crate::error::RunnerError::Parse {
                context: "serialize kubernetes job manifest",
                message: error.to_string(),
            })?;

        let path = format!("/apis/batch/v1/namespaces/{}/jobs", self.config.namespace);
        let (status, body) =
            self.send_request(http::Method::POST, &path, "application/json", Some(payload)).await?;
        if status == http::StatusCode::CONFLICT {
            return Err(crate::error::RunnerError::AlreadyExists {
                handle: expected_handle.as_str().to_owned(),
            });
        }
        if !status.is_success() {
            return Err(parse_api_error(status, &body));
        }
        let created: K8sJob =
            serde_json::from_slice(&body).map_err(|error| crate::error::RunnerError::Parse {
                context: "kubernetes created job response",
                message: error.to_string(),
            })?;
        let Some(name) = created.metadata.and_then(|meta| meta.name) else {
            return Err(crate::error::RunnerError::Parse {
                context: "kubernetes created job response",
                message: "created job is missing metadata.name".to_owned(),
            });
        };
        let handle = crate::spec::JobHandle::parse(&name).map_err(|error| {
            crate::error::RunnerError::Parse {
                context: "kubernetes created job response",
                message: error.to_string(),
            }
        })?;
        if handle != expected_handle {
            return Err(crate::error::RunnerError::Parse {
                context: "kubernetes created job response",
                message: format!(
                    "expected created job name '{}', got '{}'",
                    expected_handle.as_str(),
                    handle.as_str(),
                ),
            });
        }
        Ok(handle)
    }

    async fn poll(
        &self,
        handle: &crate::spec::JobHandle,
    ) -> Result<crate::spec::JobState, crate::error::RunnerError> {
        let path = format!(
            "/apis/batch/v1/namespaces/{}/jobs/{}",
            self.config.namespace,
            handle.as_str(),
        );
        let (status, body) =
            self.send_request(http::Method::GET, &path, "application/json", None).await?;
        if status == http::StatusCode::NOT_FOUND {
            return Err(crate::error::RunnerError::NotFound { handle: handle.as_str().to_owned() });
        }
        if !status.is_success() {
            return Err(parse_api_error(status, &body));
        }

        let job: K8sJob =
            serde_json::from_slice(&body).map_err(|error| crate::error::RunnerError::Parse {
                context: "kubernetes job status",
                message: error.to_string(),
            })?;

        let job_status = job.status.unwrap_or_default();
        for condition in &job_status.conditions {
            if condition.status != "True" {
                continue;
            }
            match condition.condition_type.as_str() {
                "Complete" => return Ok(crate::spec::JobState::Succeeded),
                "Failed" => {
                    if condition.reason.as_deref() == Some("DeadlineExceeded") {
                        return Ok(crate::spec::JobState::TimedOut);
                    }
                    let pods = self.list_job_pods(handle).await?;
                    let (exit_code, pod_reason) = extract_pod_failure(&pods);
                    let reason = pod_reason
                        .or_else(|| condition.reason.clone())
                        .or_else(|| condition.message.clone())
                        .unwrap_or_else(|| "JobFailed".to_owned());
                    return Ok(crate::spec::JobState::Failed { exit_code, reason });
                },
                _ => {},
            }
        }

        if job_status.succeeded.unwrap_or(0) > 0 {
            return Ok(crate::spec::JobState::Succeeded);
        }
        if job_status.failed.unwrap_or(0) > 0 {
            let pods = self.list_job_pods(handle).await?;
            let (exit_code, pod_reason) = extract_pod_failure(&pods);
            return Ok(crate::spec::JobState::Failed {
                exit_code,
                reason: pod_reason.unwrap_or_else(|| "JobFailed".to_owned()),
            });
        }
        if job_status.active.unwrap_or(0) > 0 {
            let pods = self.list_job_pods(handle).await?;
            let running = pods.iter().any(|pod| {
                pod.status.as_ref().and_then(|pod_status| pod_status.phase.as_deref())
                    == Some("Running")
            });
            return Ok(if running {
                crate::spec::JobState::Running
            } else {
                crate::spec::JobState::Pending
            });
        }

        Ok(crate::spec::JobState::Pending)
    }

    async fn cancel(
        &self,
        handle: &crate::spec::JobHandle,
    ) -> Result<(), crate::error::RunnerError> {
        let path = format!(
            "/apis/batch/v1/namespaces/{}/jobs/{}?propagationPolicy=Background",
            self.config.namespace,
            handle.as_str(),
        );
        let (status, body) =
            self.send_request(http::Method::DELETE, &path, "application/json", None).await?;
        if status.is_success() || status == http::StatusCode::NOT_FOUND {
            return Ok(());
        }
        Err(parse_api_error(status, &body))
    }

    async fn read_logs(
        &self,
        handle: &crate::spec::JobHandle,
        offset: u64,
        max_bytes: usize,
    ) -> Result<crate::spec::LogChunk, crate::error::RunnerError> {
        let capped = max_bytes.min(crate::spec::LOG_READ_MAX_BYTES);
        let pods = self.list_job_pods(handle).await?;
        let Some(pod) = pods.first() else {
            return Ok(crate::spec::LogChunk {
                bytes: Vec::new(),
                next_offset: offset,
                complete: false,
            });
        };
        let Some(pod_name) = pod.metadata.as_ref().and_then(|meta| meta.name.as_deref()) else {
            return Err(crate::error::RunnerError::Parse {
                context: "kubernetes pod metadata",
                message: "pod entry is missing metadata.name".to_owned(),
            });
        };
        if let Err(reason) = crate::spec::validate_dns_subdomain(pod_name) {
            return Err(crate::error::RunnerError::Parse {
                context: "kubernetes pod metadata",
                message: format!("invalid pod name '{pod_name}': {reason}"),
            });
        }
        let phase = pod.status.as_ref().and_then(|pod_status| pod_status.phase.as_deref());
        let pod_terminal = matches!(phase, Some("Succeeded" | "Failed"));

        let path = format!(
            "/api/v1/namespaces/{}/pods/{pod_name}/log?container={}",
            self.config.namespace,
            crate::k8s_manifest::RUNNER_CONTAINER_NAME,
        );
        let (status, body) =
            self.send_request(http::Method::GET, &path, "text/plain", None).await?;
        if status == http::StatusCode::BAD_REQUEST && !pod_terminal {
            return Ok(crate::spec::LogChunk {
                bytes: Vec::new(),
                next_offset: offset,
                complete: false,
            });
        }
        if status == http::StatusCode::NOT_FOUND {
            return Err(crate::error::RunnerError::NotFound { handle: handle.as_str().to_owned() });
        }
        if !status.is_success() {
            return Err(parse_api_error(status, &body));
        }

        let total_len = body.len();
        let start = usize::try_from(offset).unwrap_or(total_len).min(total_len);
        let end = start.saturating_add(capped).min(total_len);
        assert!(start <= end);
        assert!(end <= total_len);
        let chunk = body.slice(start..end).to_vec();
        assert!(chunk.len() <= capped);
        let delta = u64::try_from(chunk.len()).unwrap_or(u64::MAX);
        let next_offset = offset.saturating_add(delta);
        assert!(next_offset >= offset);
        let complete = pod_terminal && end >= total_len;
        Ok(crate::spec::LogChunk { bytes: chunk, next_offset, complete })
    }
}

async fn send_on_stream<S>(
    stream: S,
    request: http::Request<http_body_util::Full<bytes::Bytes>>,
) -> Result<(http::StatusCode, bytes::Bytes), crate::error::RunnerError>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let io = hyper_util::rt::TokioIo::new(stream);
    let (mut sender, connection) =
        hyper::client::conn::http1::handshake(io).await.map_err(|error| {
            crate::error::RunnerError::Http {
                context: "kubernetes http/1.1 handshake",
                message: error.to_string(),
            }
        })?;

    let driver = AbortOnDrop(tokio::spawn(async move {
        if let Err(error) = connection.await {
            tracing::debug!(%error, "kubernetes http connection ended");
        }
    }));

    let response =
        sender.send_request(request).await.map_err(|error| crate::error::RunnerError::Http {
            context: "send kubernetes api request",
            message: error.to_string(),
        })?;
    let status = response.status();
    let limited = http_body_util::Limited::new(response.into_body(), RESPONSE_BODY_MAX_BYTES);
    let collected = limited.collect().await.map_err(|error| crate::error::RunnerError::Http {
        context: "read kubernetes api response body",
        message: error.to_string(),
    })?;
    let body = collected.to_bytes();
    assert!(body.len() <= RESPONSE_BODY_MAX_BYTES);
    drop(driver);
    Ok((status, body))
}

fn read_bounded_file(
    path: &std::path::Path,
    max_bytes: usize,
    context: &'static str,
) -> Result<Vec<u8>, crate::error::RunnerError> {
    assert!(max_bytes > 0);
    let file = std::fs::File::open(path)
        .map_err(|source| crate::error::RunnerError::Io { context, source })?;
    let limit = u64::try_from(max_bytes).unwrap_or(u64::MAX).saturating_add(1);
    let mut bytes = Vec::new();
    let read_bytes = file
        .take(limit)
        .read_to_end(&mut bytes)
        .map_err(|source| crate::error::RunnerError::Io { context, source })?;
    assert_eq!(read_bytes, bytes.len());
    if bytes.len() > max_bytes {
        return Err(crate::error::RunnerError::InvalidConfig {
            field: context,
            reason: format!("file exceeds maximum size of {max_bytes} bytes"),
        });
    }
    Ok(bytes)
}

fn build_tls_config(ca_cert_pem: &[u8]) -> Result<rustls::ClientConfig, crate::error::RunnerError> {
    if ca_cert_pem.len() > CA_CERT_PEM_BYTES_MAX {
        return Err(crate::error::RunnerError::Tls {
            message: format!("ca.crt exceeds maximum size of {CA_CERT_PEM_BYTES_MAX} bytes"),
        });
    }
    let mut root_store = rustls::RootCertStore::empty();
    let mut added = 0usize;
    for parsed in rustls_pki_types::CertificateDer::pem_slice_iter(ca_cert_pem) {
        if added >= CA_CERTS_MAX {
            return Err(crate::error::RunnerError::Tls {
                message: format!("ca.crt exceeds maximum of {CA_CERTS_MAX} certificates"),
            });
        }
        let cert = parsed.map_err(|error| crate::error::RunnerError::Tls {
            message: format!("invalid PEM certificate in ca.crt: {error}"),
        })?;
        root_store.add(cert).map_err(|error| crate::error::RunnerError::Tls {
            message: format!("failed to add CA certificate to root store: {error}"),
        })?;
        added = added.saturating_add(1);
    }
    if added == 0 {
        return Err(crate::error::RunnerError::Tls {
            message: "ca.crt contained no PEM certificates".to_owned(),
        });
    }
    assert!(added <= CA_CERTS_MAX);
    #[expect(deprecated, reason = "ring builds with stdenv.cc in Nix without cmake")]
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    let tls_config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|error| crate::error::RunnerError::Tls { message: error.to_string() })?
        .with_root_certificates(root_store)
        .with_no_client_auth();
    Ok(tls_config)
}

fn validate_host(host: &str) -> Result<(), crate::error::RunnerError> {
    if host.parse::<std::net::IpAddr>().is_ok() {
        return Ok(());
    }
    let lowered = host.to_ascii_lowercase();
    if let Err(reason) = crate::spec::validate_dns_subdomain(&lowered) {
        return Err(crate::error::RunnerError::InvalidConfig {
            field: "host",
            reason: format!("invalid hostname or IP address '{host}': {reason}"),
        });
    }
    Ok(())
}

fn format_authority(host: &str, port: std::num::NonZeroU16) -> String {
    if host.contains(':') { format!("[{host}]:{port}") } else { format!("{host}:{port}") }
}

fn read_k8s_env(name: &'static str) -> Result<String, crate::error::RunnerError> {
    #[expect(
        clippy::disallowed_methods,
        reason = "Kubernetes injects API service endpoint exclusively via pod environment"
    )]
    let raw = std::env::var(name).map_err(|error| crate::error::RunnerError::InvalidConfig {
        field: name,
        reason: error.to_string(),
    })?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(crate::error::RunnerError::InvalidConfig {
            field: name,
            reason: "environment variable is empty".to_owned(),
        });
    }
    Ok(trimmed.to_owned())
}

fn parse_api_error(status: http::StatusCode, body: &[u8]) -> crate::error::RunnerError {
    if let Ok(parsed) = serde_json::from_slice::<K8sStatusResponse>(body) {
        return crate::error::RunnerError::KubernetesApi {
            status: status.as_u16(),
            reason: parsed.reason.unwrap_or_else(|| status.to_string()),
            message: parsed.message.unwrap_or_default(),
        };
    }
    crate::error::RunnerError::KubernetesApi {
        status: status.as_u16(),
        reason: status.canonical_reason().unwrap_or("Unknown").to_owned(),
        message: String::from_utf8_lossy(body).into_owned(),
    }
}

fn extract_pod_failure(pods: &[K8sPod]) -> (Option<i32>, Option<String>) {
    let mut fallback_terminated: Option<(Option<i32>, Option<String>)> = None;
    let mut fallback_pod_reason: Option<String> = None;

    for pod in pods {
        let Some(status) = &pod.status else {
            continue;
        };
        for container in &status.container_statuses {
            if let Some(terminated) =
                container.state.as_ref().and_then(|state| state.terminated.as_ref())
            {
                let reason = terminated.reason.clone().or_else(|| terminated.message.clone());
                if container.name.as_deref() == Some(crate::k8s_manifest::RUNNER_CONTAINER_NAME) {
                    return (terminated.exit_code, reason);
                }
                if fallback_terminated.is_none() {
                    fallback_terminated = Some((terminated.exit_code, reason));
                }
            }
        }
        if fallback_pod_reason.is_none()
            && let Some(reason) = &status.reason
        {
            fallback_pod_reason = Some(reason.clone());
        }
    }

    if let Some(found) = fallback_terminated {
        return found;
    }
    (None, fallback_pod_reason)
}

#[derive(serde::Deserialize)]
struct K8sStatusResponse {
    reason: Option<String>,
    message: Option<String>,
}

#[derive(serde::Deserialize)]
struct K8sMetadata {
    name: Option<String>,
}

#[derive(serde::Deserialize)]
struct K8sJob {
    metadata: Option<K8sMetadata>,
    status: Option<K8sJobStatus>,
}

#[derive(Default, serde::Deserialize)]
struct K8sJobStatus {
    active: Option<u32>,
    succeeded: Option<u32>,
    failed: Option<u32>,
    #[serde(default)]
    conditions: Vec<K8sJobCondition>,
}

#[derive(serde::Deserialize)]
struct K8sJobCondition {
    #[serde(rename = "type")]
    condition_type: String,
    status: String,
    reason: Option<String>,
    message: Option<String>,
}

#[derive(serde::Deserialize)]
struct K8sPodList {
    #[serde(default)]
    items: Vec<K8sPod>,
}

#[derive(serde::Deserialize)]
struct K8sPod {
    metadata: Option<K8sMetadata>,
    status: Option<K8sPodStatus>,
}

#[derive(serde::Deserialize)]
struct K8sPodStatus {
    phase: Option<String>,
    reason: Option<String>,
    #[serde(default, rename = "containerStatuses")]
    container_statuses: Vec<K8sContainerStatus>,
}

#[derive(serde::Deserialize)]
struct K8sContainerStatus {
    name: Option<String>,
    state: Option<K8sContainerState>,
}

#[derive(serde::Deserialize)]
struct K8sContainerState {
    terminated: Option<K8sContainerTerminated>,
}

#[derive(serde::Deserialize)]
struct K8sContainerTerminated {
    #[serde(rename = "exitCode")]
    exit_code: Option<i32>,
    reason: Option<String>,
    message: Option<String>,
}

#[cfg(test)]
mod tests {
    const TEST_CA_PEM: &str = concat!(
        "-----BEGIN CERTIFICATE-----\n",
        "MIIBiTCCAS+gAwIBAgIUQpaTt9TtPNB1OEMp5BNFKQkzlcowCgYIKoZIzj0EAwIw\n",
        "GjEYMBYGA1UEAwwPZ2FyaW1wby10ZXN0LWNhMB4XDTI2MTIxMjE1NDc1NloXDTM2\n",
        "MTIwOTE1NDc1NlowGjEYMBYGA1UEAwwPZ2FyaW1wby10ZXN0LWNhMFkwEwYHKoZI\n",
        "zj0CAQYIKoZIzj0DAQcDQgAEDKXkDR0v9/V+91OrAgUbqpSqpA6UBZDu2yz49Va+\n",
        "0v+6EkCMQdro+vT9eco7iylo3Xsd3GAav0hXnTM21Gc8g6NTMFEwHQYDVR0OBBYE\n",
        "FLCMlJFxcYXq7qADxvPhcIFaXXpZMB8GA1UdIwQYMBaAFLCMlJFxcYXq7qADxvPh\n",
        "cIFaXXpZMA8GA1UdEwEB/wQFMAMBAf8wCgYIKoZIzj0EAwIDSAAwRQIhAJLkJv+b\n",
        "7n2PUkEs2C0la5CNwEjXxWzlUacw9jegx/NLAiAJ+FUNoA4LvXi4WRkSbmtsEcbo\n",
        "FcoNOwCtfTyGz3oCiw==\n",
        "-----END CERTIFICATE-----\n",
    );

    #[test]
    fn bearer_token_debug_is_redacted_and_rejects_invalid_values() {
        let token =
            crate::k8s_client::BearerToken::parse("super-secret-sa-jwt".to_owned()).unwrap();
        let formatted = format!("{token:?}");
        assert!(!formatted.contains("super-secret-sa-jwt"));
        assert!(formatted.contains("REDACTED"));

        let max_token = "a".repeat(64 * 1024);
        assert!(crate::k8s_client::BearerToken::parse(max_token).is_ok());
        assert!(crate::k8s_client::BearerToken::parse("a".repeat(64 * 1024 + 1)).is_err());

        for bad in ["", "bad token", "line1\r\nX-Evil: 1", "has\0nul"] {
            assert!(crate::k8s_client::BearerToken::parse(bad.to_owned()).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn endpoint_formats_ipv6_and_ipv4_authorities_and_rejects_bad_hosts() {
        let ipv4 = crate::k8s_client::K8sEndpoint::build("10.96.0.1", 443, None).unwrap();
        assert_eq!(ipv4.authority(), "10.96.0.1:443");
        let ipv4_debug = format!("{ipv4:?}");
        assert!(ipv4_debug.contains("10.96.0.1:443"));
        assert!(ipv4_debug.contains("tls: false"));

        let ipv6 = crate::k8s_client::K8sEndpoint::build("fd00::1", 6443, None).unwrap();
        assert_eq!(ipv6.authority(), "[fd00::1]:6443");

        let dns =
            crate::k8s_client::K8sEndpoint::build("kubernetes.default.svc", 443, None).unwrap();
        assert_eq!(dns.authority(), "kubernetes.default.svc:443");

        for bad in ["", "[::1]", "bad/host", "evil@host", "host:443", "host\r\n"] {
            assert!(crate::k8s_client::K8sEndpoint::build(bad, 443, None).is_err(), "{bad:?}");
        }
        assert!(crate::k8s_client::K8sEndpoint::build("127.0.0.1", 0, None).is_err());
    }

    #[test]
    fn build_tls_config_enforces_pem_presence_and_size_limit() {
        let err = crate::k8s_client::build_tls_config(b"").unwrap_err();
        assert!(matches!(err, crate::error::RunnerError::Tls { .. }));

        let max_bytes = 1024 * 1024;
        let pad_len = max_bytes - TEST_CA_PEM.len();
        let mut exact_pem = vec![b'\n'; pad_len];
        exact_pem.extend_from_slice(TEST_CA_PEM.as_bytes());
        assert_eq!(exact_pem.len(), max_bytes);
        assert!(crate::k8s_client::build_tls_config(&exact_pem).is_ok());

        exact_pem.push(b'\n');
        let oversized = crate::k8s_client::build_tls_config(&exact_pem).unwrap_err();
        assert!(matches!(oversized, crate::error::RunnerError::Tls { .. }));
    }

    #[tokio::test]
    async fn abort_on_drop_cancels_pending_task() {
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let handle = tokio::spawn(async move {
            std::future::pending::<()>().await;
            drop(tx);
        });
        let guard = crate::k8s_client::AbortOnDrop(handle);
        drop(guard);
        assert!(rx.await.is_err());
    }

    #[test]
    fn read_bounded_file_enforces_exact_byte_limit() {
        let path = std::env::temp_dir()
            .join(format!("garimpo-bounded-file-{}", uuid::Uuid::new_v4().simple()));
        std::fs::write(&path, b"12345678").unwrap();

        let exact = crate::k8s_client::read_bounded_file(&path, 8, "test").unwrap();
        assert_eq!(exact, b"12345678");

        let over_by_one = crate::k8s_client::read_bounded_file(&path, 7, "test").unwrap_err();
        assert!(matches!(over_by_one, crate::error::RunnerError::InvalidConfig { .. }));

        let removed = std::fs::remove_file(&path);
        drop(removed);
    }

    #[test]
    fn read_k8s_env_rejects_unset_variable() {
        let err =
            crate::k8s_client::read_k8s_env("GARIMPO_TEST_UNSET_K8S_ENDPOINT_VAR").unwrap_err();
        assert!(matches!(
            err,
            crate::error::RunnerError::InvalidConfig {
                field: "GARIMPO_TEST_UNSET_K8S_ENDPOINT_VAR",
                ..
            }
        ));
    }

    #[test]
    fn extract_pod_failure_prefers_runner_container_over_sidecars() {
        let pods = vec![crate::k8s_client::K8sPod {
            metadata: None,
            status: Some(crate::k8s_client::K8sPodStatus {
                phase: Some("Failed".to_owned()),
                reason: None,
                container_statuses: vec![
                    crate::k8s_client::K8sContainerStatus {
                        name: Some("sidecar".to_owned()),
                        state: Some(crate::k8s_client::K8sContainerState {
                            terminated: Some(crate::k8s_client::K8sContainerTerminated {
                                exit_code: Some(0),
                                reason: Some("Completed".to_owned()),
                                message: None,
                            }),
                        }),
                    },
                    crate::k8s_client::K8sContainerStatus {
                        name: Some("runner".to_owned()),
                        state: Some(crate::k8s_client::K8sContainerState {
                            terminated: Some(crate::k8s_client::K8sContainerTerminated {
                                exit_code: Some(137),
                                reason: Some("OOMKilled".to_owned()),
                                message: None,
                            }),
                        }),
                    },
                ],
            }),
        }];
        assert_eq!(
            crate::k8s_client::extract_pod_failure(&pods),
            (Some(137), Some("OOMKilled".to_owned())),
        );
    }
}
