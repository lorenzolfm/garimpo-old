use http_body_util::BodyExt as _;
use rustls_pki_types::pem::PemObject as _;

pub const DEFAULT_SERVICE_ACCOUNT_DIR: &str = "/var/run/secrets/kubernetes.io/serviceaccount";
pub const DEFAULT_REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
const RESPONSE_BODY_MAX_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone)]
struct BearerToken(zeroize::Zeroizing<String>);

impl BearerToken {
    fn new(raw: String) -> Self {
        Self(zeroize::Zeroizing::new(raw))
    }

    fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

impl std::fmt::Debug for BearerToken {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("BearerToken([REDACTED])")
    }
}

#[derive(Clone)]
struct K8sEndpoint {
    host: String,
    port: u16,
    tls: Option<std::sync::Arc<rustls::ClientConfig>>,
}

impl std::fmt::Debug for K8sEndpoint {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("K8sEndpoint")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("tls", &self.tls.is_some())
            .finish()
    }
}

impl K8sEndpoint {
    fn authority(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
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
            host,
            port,
            std::path::Path::new(DEFAULT_SERVICE_ACCOUNT_DIR),
            config,
        )
    }

    pub fn from_service_account_dir(
        host: String,
        port: u16,
        service_account_dir: &std::path::Path,
        mut config: crate::k8s_manifest::K8sRunnerConfig,
    ) -> Result<Self, crate::error::RunnerError> {
        let token_path = service_account_dir.join("token");
        let token = std::fs::read_to_string(&token_path)
            .map_err(|source| crate::error::RunnerError::Io {
                context: "read service account token",
                source,
            })?
            .trim()
            .to_owned();
        if token.is_empty() {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "token",
                reason: "service account token file is empty".to_owned(),
            });
        }

        let ca_path = service_account_dir.join("ca.crt");
        let ca_pem = std::fs::read(&ca_path).map_err(|source| crate::error::RunnerError::Io {
            context: "read service account ca.crt",
            source,
        })?;

        let namespace_path = service_account_dir.join("namespace");
        if namespace_path.exists() {
            let namespace = std::fs::read_to_string(&namespace_path)
                .map_err(|source| crate::error::RunnerError::Io {
                    context: "read service account namespace",
                    source,
                })?
                .trim()
                .to_owned();
            if !namespace.is_empty() {
                config.namespace = namespace;
            }
        }

        Self::new_https(host, port, token, &ca_pem, config)
    }

    pub fn new_https(
        host: String,
        port: u16,
        bearer_token: String,
        ca_cert_pem: &[u8],
        config: crate::k8s_manifest::K8sRunnerConfig,
    ) -> Result<Self, crate::error::RunnerError> {
        validate_endpoint(&host, port)?;
        config.validate()?;
        let tls_config = build_tls_config(ca_cert_pem)?;
        Ok(Self {
            endpoint: K8sEndpoint { host, port, tls: Some(std::sync::Arc::new(tls_config)) },
            token: BearerToken::new(bearer_token),
            config,
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
        })
    }

    pub fn new_http(
        host: String,
        port: u16,
        bearer_token: String,
        config: crate::k8s_manifest::K8sRunnerConfig,
    ) -> Result<Self, crate::error::RunnerError> {
        validate_endpoint(&host, port)?;
        config.validate()?;
        Ok(Self {
            endpoint: K8sEndpoint { host, port, tls: None },
            token: BearerToken::new(bearer_token),
            config,
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
        })
    }

    #[must_use]
    pub fn with_request_timeout(mut self, timeout: std::time::Duration) -> Self {
        self.request_timeout = timeout;
        self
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
        let authority = self.endpoint.authority();
        let mut builder = http::Request::builder()
            .method(method)
            .uri(path_and_query)
            .header(http::header::HOST, &authority)
            .header(http::header::ACCEPT, accept);
        if !self.token.as_str().is_empty() {
            builder = builder
                .header(http::header::AUTHORIZATION, format!("Bearer {}", self.token.as_str()));
        }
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

        tokio::time::timeout(self.request_timeout, self.execute_http1(&authority, request))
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

        if let Some(tls_config) = &self.endpoint.tls {
            let server_name = rustls_pki_types::ServerName::try_from(self.endpoint.host.clone())
                .map_err(|error| crate::error::RunnerError::Tls {
                    message: format!("invalid server name '{}': {error}", self.endpoint.host),
                })?;
            let connector = tokio_rustls::TlsConnector::from(std::sync::Arc::clone(tls_config));
            let tls_stream = connector.connect(server_name, tcp).await.map_err(|source| {
                crate::error::RunnerError::Io {
                    context: "tls handshake with kubernetes api server",
                    source,
                }
            })?;
            send_on_stream(tls_stream, request).await
        } else {
            send_on_stream(tcp, request).await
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
        self.config.validate()?;
        spec.validate_for_k8s(&self.config.budget)?;

        let expected_handle = crate::spec::JobHandle::for_run(spec.run_id);
        let manifest = crate::k8s_manifest::build_job_manifest(spec, &self.config);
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
        if let Ok(created) = serde_json::from_slice::<K8sJob>(&body)
            && let Some(name) = created.metadata.and_then(|meta| meta.name)
            && let Ok(handle) = crate::spec::JobHandle::parse(&name)
        {
            return Ok(handle);
        }
        Ok(expected_handle)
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
            if condition.status == "True" && condition.condition_type == "Complete" {
                return Ok(crate::spec::JobState::Succeeded);
            }
            if condition.status == "True" && condition.condition_type == "Failed" {
                if condition.reason.as_deref() == Some("DeadlineExceeded") {
                    return Ok(crate::spec::JobState::TimedOut);
                }
                let pods = self.list_job_pods(handle).await.unwrap_or_default();
                let (exit_code, pod_reason) = extract_pod_failure(&pods);
                let reason = pod_reason
                    .or_else(|| condition.reason.clone())
                    .or_else(|| condition.message.clone())
                    .unwrap_or_else(|| "JobFailed".to_owned());
                return Ok(crate::spec::JobState::Failed { exit_code, reason });
            }
        }

        if job_status.succeeded.unwrap_or(0) > 0 {
            return Ok(crate::spec::JobState::Succeeded);
        }
        if job_status.failed.unwrap_or(0) > 0 {
            let pods = self.list_job_pods(handle).await.unwrap_or_default();
            let (exit_code, pod_reason) = extract_pod_failure(&pods);
            return Ok(crate::spec::JobState::Failed {
                exit_code,
                reason: pod_reason.unwrap_or_else(|| "JobFailed".to_owned()),
            });
        }
        if job_status.active.unwrap_or(0) > 0 {
            let pods = self.list_job_pods(handle).await.unwrap_or_default();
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
        let chunk = body.slice(start..end).to_vec();
        let delta = u64::try_from(chunk.len()).unwrap_or(u64::MAX);
        let next_offset = offset.saturating_add(delta);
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

    let driver = tokio::spawn(async move {
        if let Err(error) = connection.await {
            tracing::debug!(%error, "kubernetes http connection ended");
        }
    });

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
    drop(driver);
    Ok((status, collected.to_bytes()))
}

fn build_tls_config(ca_cert_pem: &[u8]) -> Result<rustls::ClientConfig, crate::error::RunnerError> {
    let mut root_store = rustls::RootCertStore::empty();
    let mut added = 0usize;
    for parsed in rustls_pki_types::CertificateDer::pem_slice_iter(ca_cert_pem) {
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
    #[expect(deprecated, reason = "ring builds with stdenv.cc in Nix without cmake")]
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    let tls_config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|error| crate::error::RunnerError::Tls { message: error.to_string() })?
        .with_root_certificates(root_store)
        .with_no_client_auth();
    Ok(tls_config)
}

fn validate_endpoint(host: &str, port: u16) -> Result<(), crate::error::RunnerError> {
    if host.trim().is_empty() || host.chars().any(char::is_whitespace) {
        return Err(crate::error::RunnerError::InvalidConfig {
            field: "host",
            reason: "must be a non-empty host or IP without whitespace".to_owned(),
        });
    }
    if port == 0 {
        return Err(crate::error::RunnerError::InvalidConfig {
            field: "port",
            reason: "must be non-zero".to_owned(),
        });
    }
    Ok(())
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
    for pod in pods {
        let Some(status) = &pod.status else {
            continue;
        };
        for container in &status.container_statuses {
            if let Some(terminated) =
                container.state.as_ref().and_then(|state| state.terminated.as_ref())
            {
                let reason = terminated.reason.clone().or_else(|| terminated.message.clone());
                return (terminated.exit_code, reason);
            }
        }
        if let Some(reason) = &status.reason {
            return (None, Some(reason.clone()));
        }
    }
    (None, None)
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
    #[test]
    fn bearer_token_debug_is_redacted() {
        let token = crate::k8s_client::BearerToken::new("super-secret-sa-jwt".to_owned());
        let formatted = format!("{token:?}");
        assert!(!formatted.contains("super-secret-sa-jwt"));
        assert!(formatted.contains("REDACTED"));
    }

    #[test]
    fn endpoint_formats_ipv6_and_ipv4_authorities() {
        let ipv4 =
            crate::k8s_client::K8sEndpoint { host: "10.96.0.1".to_owned(), port: 443, tls: None };
        assert_eq!(ipv4.authority(), "10.96.0.1:443");

        let ipv6 =
            crate::k8s_client::K8sEndpoint { host: "fd00::1".to_owned(), port: 6443, tls: None };
        assert_eq!(ipv6.authority(), "[fd00::1]:6443");
    }

    #[test]
    fn build_tls_config_rejects_empty_pem() {
        let err = crate::k8s_client::build_tls_config(b"").unwrap_err();
        assert!(matches!(err, crate::error::RunnerError::Tls { .. }));
    }
}
