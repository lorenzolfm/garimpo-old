use runner::Runner as _;
use tokio::io::AsyncReadExt as _;
use tokio::io::AsyncWriteExt as _;

type TestError = Box<dyn std::error::Error + Send + Sync>;

const HEADER_BYTES_MAX: usize = 64 * 1024;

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

struct RecordedRequest {
    method: String,
    path: String,
    headers: std::collections::BTreeMap<String, String>,
    body: Vec<u8>,
}

struct MockReply {
    status: u16,
    content_type: &'static str,
    body: String,
}

async fn read_http_request(
    stream: &mut tokio::net::TcpStream,
) -> Result<RecordedRequest, TestError> {
    let mut raw = Vec::new();
    let mut byte = [0u8; 1];
    while !raw.ends_with(b"\r\n\r\n") {
        if raw.len() >= HEADER_BYTES_MAX {
            return Err("HTTP request headers exceeded limit".into());
        }
        let count = stream.read_exact(&mut byte).await?;
        assert_eq!(count, 1);
        raw.push(byte[0]);
    }
    let header_text = String::from_utf8(raw)?;
    let mut lines = header_text.split("\r\n");
    let request_line = lines.next().ok_or("missing HTTP request line")?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next().ok_or("missing HTTP method")?.to_owned();
    let path = parts.next().ok_or("missing HTTP path")?.to_owned();

    let mut headers = std::collections::BTreeMap::new();
    let mut content_length = 0usize;
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let (name, value) = line.split_once(':').ok_or("malformed HTTP header")?;
        let lower = name.trim().to_ascii_lowercase();
        let trimmed = value.trim().to_owned();
        if lower == "content-length" {
            content_length = trimmed.parse()?;
        }
        headers.insert(lower, trimmed);
    }

    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        let read_bytes = stream.read_exact(&mut body).await?;
        assert_eq!(read_bytes, content_length);
    }
    Ok(RecordedRequest { method, path, headers, body })
}

async fn spawn_mock_k8s(
    replies: Vec<MockReply>,
) -> Result<
    (std::net::SocketAddr, tokio::task::JoinHandle<Result<Vec<RecordedRequest>, TestError>>),
    TestError,
> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let task = tokio::spawn(async move {
        let mut recorded = Vec::with_capacity(replies.len());
        for reply in replies {
            let (mut stream, _) = listener.accept().await?;
            let req = read_http_request(&mut stream).await?;
            recorded.push(req);
            let reason = match reply.status {
                200 => "OK",
                201 => "Created",
                400 => "Bad Request",
                403 => "Forbidden",
                404 => "Not Found",
                _ => "Error",
            };
            let response = format!(
                concat!(
                    "HTTP/1.1 {} {}\r\n",
                    "Content-Type: {}\r\n",
                    "Content-Length: {}\r\n",
                    "Connection: close\r\n\r\n",
                    "{}",
                ),
                reply.status,
                reason,
                reply.content_type,
                reply.body.len(),
                reply.body,
            );
            stream.write_all(response.as_bytes()).await?;
            stream.shutdown().await?;
        }
        Ok(recorded)
    });
    Ok((addr, task))
}

const fn nonzero(value: u32) -> std::num::NonZeroU32 {
    match std::num::NonZeroU32::new(value) {
        Some(non_zero) => non_zero,
        None => unreachable!(),
    }
}

fn sample_k8s_spec() -> runner::RunSpec {
    runner::RunSpec {
        run_id: uuid::Uuid::from_u128(0x0193_a1b2_c3d4_7000_8000_0123_4567_89ab),
        project_slug: "elo".to_owned(),
        target_name: "cbor_reader".to_owned(),
        kind: runner::RunKind::Fuzz,
        image: "ghcr.io/lorenzolfm/elo-fuzz:main".to_owned(),
        command: Vec::new(),
        args: vec!["3600".to_owned()],
        env: std::collections::BTreeMap::new(),
        commit_ref: "main".to_owned(),
        cpu_millicores: nonzero(2_000),
        memory_mib: nonzero(3_072),
        deadline_seconds: nonzero(3_600),
        data_mount_path: "/data".to_owned(),
    }
}

#[tokio::test]
async fn k8s_client_drives_full_submit_poll_logs_and_cancel_lifecycle() {
    let spec = sample_k8s_spec();
    let expected_name = runner::JobHandle::for_run(spec.run_id);
    let pod_name = format!("{}-abcde", expected_name.as_str());

    let replies = vec![
        MockReply {
            status: 201,
            content_type: "application/json",
            body: serde_json::json!({ "metadata": { "name": expected_name.as_str() } }).to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({ "status": { "active": 1 } }).to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({
                "items": [{ "metadata": { "name": pod_name }, "status": { "phase": "Running" } }]
            })
            .to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({
                "status": {
                    "succeeded": 1,
                    "conditions": [{ "type": "Complete", "status": "True" }]
                }
            })
            .to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({
                "items": [{ "metadata": { "name": pod_name }, "status": { "phase": "Succeeded" } }]
            })
            .to_string(),
        },
        MockReply { status: 200, content_type: "text/plain", body: "line1\nline2\n".to_owned() },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({ "status": "Success" }).to_string(),
        },
        MockReply {
            status: 404,
            content_type: "application/json",
            body: serde_json::json!({ "reason": "NotFound", "message": "already gone" })
                .to_string(),
        },
    ];

    let (addr, server) = spawn_mock_k8s(replies).await.unwrap();
    let config = runner::K8sRunnerConfig {
        namespace: "garimpo".to_owned(),
        ..runner::K8sRunnerConfig::default()
    };
    let client = runner::K8sClient::new_http(
        &addr.ip().to_string(),
        addr.port(),
        "sa-jwt-123".to_owned(),
        config,
    )
    .unwrap();

    let handle = client.submit(&spec).await.unwrap();
    assert_eq!(handle, expected_name);

    assert_eq!(client.poll(&handle).await.unwrap(), runner::JobState::Running);
    assert_eq!(client.poll(&handle).await.unwrap(), runner::JobState::Succeeded);

    let logs = client.read_logs(&handle, 6, 100).await.unwrap();
    assert_eq!(logs.text_lossy(), "line2\n");
    assert_eq!(logs.next_offset, 12);
    assert!(logs.complete);

    client.cancel(&handle).await.unwrap();
    client.cancel(&handle).await.unwrap();

    let recorded = server.await.unwrap().unwrap();
    assert_eq!(recorded.len(), 8);
    for request in &recorded {
        assert_eq!(
            request.headers.get("authorization").map(String::as_str),
            Some("Bearer sa-jwt-123"),
        );
        assert_eq!(request.headers.get("connection").map(String::as_str), Some("close"));
    }

    assert_eq!(recorded[0].method, "POST");
    assert_eq!(recorded[0].path, "/apis/batch/v1/namespaces/garimpo/jobs");
    let submitted: serde_json::Value = serde_json::from_slice(&recorded[0].body).unwrap();
    assert_eq!(submitted["spec"]["backoffLimit"], 0);
    assert_eq!(submitted["spec"]["template"]["spec"]["automountServiceAccountToken"], false);
    assert_eq!(submitted["spec"]["template"]["spec"]["enableServiceLinks"], false);
    let container_security =
        &submitted["spec"]["template"]["spec"]["containers"][0]["securityContext"];
    assert_eq!(container_security["readOnlyRootFilesystem"], true);

    assert_eq!(recorded[6].method, "DELETE");
    assert_eq!(
        recorded[6].path,
        format!(
            "/apis/batch/v1/namespaces/garimpo/jobs/{}?propagationPolicy=Background",
            expected_name.as_str(),
        ),
    );
}

#[tokio::test]
async fn k8s_client_maps_deadline_exceeded_and_pod_termination_failure() {
    let spec = sample_k8s_spec();
    let handle = runner::JobHandle::for_run(spec.run_id);

    let replies = vec![
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({
                "status": {
                    "failed": 1,
                    "conditions": [{
                        "type": "Failed",
                        "status": "True",
                        "reason": "DeadlineExceeded"
                    }]
                }
            })
            .to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({
                "status": {
                    "failed": 1,
                    "conditions": [{
                        "type": "Failed",
                        "status": "True",
                        "reason": "BackoffLimitExceeded"
                    }]
                }
            })
            .to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({
                "items": [{
                    "metadata": { "name": format!("{}-pod", handle.as_str()) },
                    "status": {
                        "phase": "Failed",
                        "containerStatuses": [{
                            "state": {
                                "terminated": {
                                    "exitCode": 137,
                                    "reason": "OOMKilled"
                                }
                            }
                        }]
                    }
                }]
            })
            .to_string(),
        },
    ];

    let (addr, server) = spawn_mock_k8s(replies).await.unwrap();
    let client = runner::K8sClient::new_http(
        &addr.ip().to_string(),
        addr.port(),
        "sa-jwt".to_owned(),
        runner::K8sRunnerConfig::default(),
    )
    .unwrap();

    assert_eq!(client.poll(&handle).await.unwrap(), runner::JobState::TimedOut);
    assert_eq!(
        client.poll(&handle).await.unwrap(),
        runner::JobState::Failed { exit_code: Some(137), reason: "OOMKilled".to_owned() },
    );
    let recorded = server.await.unwrap().unwrap();
    assert_eq!(recorded.len(), 3);
}

#[tokio::test]
async fn k8s_client_rejects_path_traversal_pod_name_and_propagates_pod_list_errors() {
    let spec = sample_k8s_spec();
    let handle = runner::JobHandle::for_run(spec.run_id);

    let replies = vec![
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({
                "items": [{
                    "metadata": { "name": "../../secrets/db-creds?x=" },
                    "status": { "phase": "Running" }
                }]
            })
            .to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({ "status": { "active": 1 } }).to_string(),
        },
        MockReply {
            status: 403,
            content_type: "application/json",
            body: serde_json::json!({
                "reason": "Forbidden",
                "message": "pods is forbidden"
            })
            .to_string(),
        },
        MockReply {
            status: 201,
            content_type: "application/json",
            body: serde_json::json!({ "metadata": { "name": "different-job" } }).to_string(),
        },
    ];

    let (addr, server) = spawn_mock_k8s(replies).await.unwrap();
    let client = runner::K8sClient::new_http(
        &addr.ip().to_string(),
        addr.port(),
        "sa-jwt".to_owned(),
        runner::K8sRunnerConfig::default(),
    )
    .unwrap();

    let log_err = client.read_logs(&handle, 0, 100).await.unwrap_err();
    assert!(matches!(log_err, runner::RunnerError::Parse { .. }), "{log_err:?}");

    let poll_err = client.poll(&handle).await.unwrap_err();
    assert!(
        matches!(poll_err, runner::RunnerError::KubernetesApi { status: 403, .. }),
        "{poll_err:?}",
    );

    let submit_err = client.submit(&spec).await.unwrap_err();
    assert!(matches!(submit_err, runner::RunnerError::Parse { .. }), "{submit_err:?}");

    let recorded = server.await.unwrap().unwrap();
    assert_eq!(recorded.len(), 4);
}

#[test]
fn k8s_client_loads_service_account_dir_with_ca_token_and_namespace() {
    let dir =
        std::env::temp_dir().join(format!("garimpo-sa-test-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("token"), "eyJhbGciOiJSUzI1NiJ9.payload.sig\n").unwrap();
    std::fs::write(dir.join("ca.crt"), TEST_CA_PEM).unwrap();
    std::fs::write(dir.join("namespace"), "garimpo-prod\n").unwrap();

    let client = runner::K8sClient::from_service_account_dir(
        "10.96.0.1",
        443,
        &dir,
        runner::K8sRunnerConfig::default(),
    )
    .unwrap();

    assert_eq!(client.config().namespace, "garimpo-prod");
    let debug = format!("{client:?}");
    assert!(!debug.contains("eyJhbGciOiJSUzI1NiJ9"));
    assert!(debug.contains("REDACTED"));
    assert!(debug.contains("10.96.0.1:443"));
    assert!(debug.contains("tls: true"));
    assert!(client.with_request_timeout(std::time::Duration::ZERO).is_err());

    std::fs::write(dir.join("namespace"), "   \n").unwrap();
    let empty_ns = runner::K8sClient::from_service_account_dir(
        "10.96.0.1",
        443,
        &dir,
        runner::K8sRunnerConfig::default(),
    );
    assert!(empty_ns.is_err());

    std::fs::remove_file(dir.join("namespace")).unwrap();
    let fallback_config = runner::K8sRunnerConfig {
        namespace: "configured-ns".to_owned(),
        ..runner::K8sRunnerConfig::default()
    };
    let without_ns =
        runner::K8sClient::from_service_account_dir("10.96.0.1", 443, &dir, fallback_config)
            .unwrap();
    assert_eq!(without_ns.config().namespace, "configured-ns");

    std::fs::create_dir(dir.join("namespace")).unwrap();
    let dir_ns = runner::K8sClient::from_service_account_dir(
        "10.96.0.1",
        443,
        &dir,
        runner::K8sRunnerConfig::default(),
    )
    .unwrap_err();
    assert!(matches!(dir_ns, runner::RunnerError::Io { .. }), "{dir_ns:?}");

    let removed = std::fs::remove_dir_all(&dir);
    drop(removed);
}

#[tokio::test]
async fn k8s_client_poll_and_logs_handle_status_variants_and_streaming() {
    let spec = sample_k8s_spec();
    let handle = runner::JobHandle::for_run(spec.run_id);
    let pod_name = format!("{}-pod", handle.as_str());

    let replies = vec![
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({
                "status": {
                    "conditions": [{ "type": "Complete", "status": "True" }]
                }
            })
            .to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({ "status": { "succeeded": 1 } }).to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({ "status": { "failed": 1 } }).to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({ "items": [] }).to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({ "status": { "active": 0 } }).to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({
                "items": [{ "metadata": { "name": pod_name }, "status": { "phase": "Running" } }]
            })
            .to_string(),
        },
        MockReply {
            status: 400,
            content_type: "application/json",
            body: serde_json::json!({ "reason": "BadRequest", "message": "ContainerCreating" })
                .to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({
                "items": [{ "metadata": { "name": pod_name }, "status": { "phase": "Running" } }]
            })
            .to_string(),
        },
        MockReply { status: 200, content_type: "text/plain", body: "partial\n".to_owned() },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({
                "items": [{ "metadata": { "name": pod_name }, "status": { "phase": "Succeeded" } }]
            })
            .to_string(),
        },
        MockReply {
            status: 400,
            content_type: "application/json",
            body: serde_json::json!({ "reason": "BadRequest", "message": "log unavailable" })
                .to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({
                "items": [{ "metadata": { "name": pod_name }, "status": { "phase": "Succeeded" } }]
            })
            .to_string(),
        },
        MockReply { status: 200, content_type: "text/plain", body: "abcdef".to_owned() },
    ];

    let (addr, server) = spawn_mock_k8s(replies).await.unwrap();
    let client = runner::K8sClient::new_http(
        &addr.ip().to_string(),
        addr.port(),
        "sa-jwt".to_owned(),
        runner::K8sRunnerConfig::default(),
    )
    .unwrap();

    assert_eq!(client.poll(&handle).await.unwrap(), runner::JobState::Succeeded);
    assert_eq!(client.poll(&handle).await.unwrap(), runner::JobState::Succeeded);
    assert_eq!(
        client.poll(&handle).await.unwrap(),
        runner::JobState::Failed { exit_code: None, reason: "JobFailed".to_owned() },
    );
    assert_eq!(client.poll(&handle).await.unwrap(), runner::JobState::Pending);

    let pending_logs = client.read_logs(&handle, 0, 100).await.unwrap();
    assert_eq!(pending_logs.bytes, b"");
    assert!(!pending_logs.complete);

    let running_logs = client.read_logs(&handle, 0, 100).await.unwrap();
    assert_eq!(running_logs.text_lossy(), "partial\n");
    assert_eq!(running_logs.next_offset, 8);
    assert!(!running_logs.complete);

    let terminal_bad_request = client.read_logs(&handle, 0, 100).await.unwrap_err();
    assert!(
        matches!(terminal_bad_request, runner::RunnerError::KubernetesApi { status: 400, .. }),
        "{terminal_bad_request:?}",
    );

    let sliced_logs = client.read_logs(&handle, 0, 3).await.unwrap();
    assert_eq!(sliced_logs.text_lossy(), "abc");
    assert_eq!(sliced_logs.next_offset, 3);
    assert!(!sliced_logs.complete);

    let recorded = server.await.unwrap().unwrap();
    assert_eq!(recorded.len(), 13);
}
