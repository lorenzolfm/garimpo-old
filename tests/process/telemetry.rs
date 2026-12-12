const DURATION_BUCKETS: [f64; 14] =
    [0.005, 0.01, 0.025, 0.05, 0.075, 0.1, 0.25, 0.5, 0.75, 1.0, 2.5, 5.0, 7.5, 10.0];

const KEY_CHECK: &str = "key check";

const CRON_SLOT: &str = "cron slot";

fn traces_of(
    spans: &[(
        opentelemetry_proto::tonic::resource::v1::Resource,
        opentelemetry_proto::tonic::trace::v1::Span,
    )],
    name: &str,
) -> std::collections::BTreeSet<Vec<u8>> {
    let named = spans.iter().filter(|(_, span)| span.name == name);
    named.map(|(_, span)| span.trace_id.clone()).collect()
}

fn background_traces(
    spans: &[(
        opentelemetry_proto::tonic::resource::v1::Resource,
        opentelemetry_proto::tonic::trace::v1::Span,
    )],
) -> std::collections::BTreeSet<Vec<u8>> {
    traces_of(spans, CRON_SLOT)
}

fn without_background(
    spans: &[(
        opentelemetry_proto::tonic::resource::v1::Resource,
        opentelemetry_proto::tonic::trace::v1::Span,
    )],
) -> Vec<(
    opentelemetry_proto::tonic::resource::v1::Resource,
    opentelemetry_proto::tonic::trace::v1::Span,
)> {
    let mut theirs = background_traces(spans);
    theirs.extend(traces_of(spans, KEY_CHECK));
    let others = spans.iter().filter(|(_, span)| !theirs.contains(&span.trace_id));
    others.cloned().collect()
}

async fn leader_elsewhere(database_url: &str) -> database_runtime::lock::Held {
    crate::hold(database_url, database_runtime::lock::Lock::Leader).await
}

async fn health_check(channel: tonic::transport::Channel, traceparent: Option<&str>) {
    let mut request =
        tonic::Request::new(tonic_health::pb::HealthCheckRequest { service: String::new() });
    if let Some(traceparent) = traceparent {
        request
            .metadata_mut()
            .insert("traceparent", tonic::metadata::MetadataValue::try_from(traceparent).unwrap());
    }
    let health = tonic_health::pb::health_client::HealthClient::new(channel)
        .check(request)
        .await
        .unwrap()
        .into_inner();
    assert_eq!(health.status(), tonic_health::pb::health_check_response::ServingStatus::Serving);
}

fn traceparent(trace: &str, parent: &str) -> String {
    format!("00-{trace}-{parent}-01")
}

fn span_named<'spans>(
    spans: &'spans [(
        opentelemetry_proto::tonic::resource::v1::Resource,
        opentelemetry_proto::tonic::trace::v1::Span,
    )],
    name: &str,
) -> &'spans opentelemetry_proto::tonic::trace::v1::Span {
    let named: Vec<_> = spans.iter().filter(|(_, span)| span.name == name).collect();
    assert_eq!(named.len(), 1, "{name}: {:?}", names(spans));
    &named[0].1
}

fn names(
    spans: &[(
        opentelemetry_proto::tonic::resource::v1::Resource,
        opentelemetry_proto::tonic::trace::v1::Span,
    )],
) -> Vec<&str> {
    spans.iter().map(|(_, span)| span.name.as_str()).collect()
}

fn claimed_cron_keys(
    spans: &[(
        opentelemetry_proto::tonic::resource::v1::Resource,
        opentelemetry_proto::tonic::trace::v1::Span,
    )],
) -> std::collections::BTreeSet<String> {
    let slots = spans.iter().filter(|(_, span)| span.name == CRON_SLOT);
    slots
        .filter(|(_, span)| attribute(&span.attributes, "cron.run").as_deref() == Some("claimed"))
        .filter_map(|(_, span)| attribute(&span.attributes, "cron.key"))
        .collect()
}

fn attribute(
    attributes: &[opentelemetry_proto::tonic::common::v1::KeyValue],
    key: &str,
) -> Option<String> {
    crate::collector::attribute(attributes, key)
}

fn histogram_points(
    metrics: &[(
        opentelemetry_proto::tonic::resource::v1::Resource,
        opentelemetry_proto::tonic::metrics::v1::Metric,
    )],
    name: &str,
) -> Vec<Vec<opentelemetry_proto::tonic::common::v1::KeyValue>> {
    histogram_counts(metrics, name, &DURATION_BUCKETS).into_iter().map(|(point, _)| point).collect()
}

fn histogram_counts(
    metrics: &[(
        opentelemetry_proto::tonic::resource::v1::Resource,
        opentelemetry_proto::tonic::metrics::v1::Metric,
    )],
    name: &str,
    buckets: &[f64],
) -> Vec<(Vec<opentelemetry_proto::tonic::common::v1::KeyValue>, u64)> {
    let last = metrics.iter().rev().find(|(_, metric)| metric.name == name);
    let Some((_, metric)) = last else {
        panic!("{name}: {:?}", metrics.iter().map(|(_, metric)| &metric.name).collect::<Vec<_>>());
    };
    let Some(opentelemetry_proto::tonic::metrics::v1::metric::Data::Histogram(histogram)) =
        &metric.data
    else {
        panic!("{name}: {:?}", metric.data);
    };
    assert_eq!(
        histogram.aggregation_temporality(),
        opentelemetry_proto::tonic::metrics::v1::AggregationTemporality::Cumulative,
        "{name}"
    );
    let points = histogram.data_points.iter();
    points
        .map(|point| {
            assert_eq!(point.explicit_bounds, buckets, "{name}");
            (point.attributes.clone(), point.count)
        })
        .collect()
}

fn lines_with<'text>(text: &'text str, parts: &[&str]) -> Vec<&'text str> {
    text.lines().filter(|line| parts.iter().all(|part| line.contains(part))).collect()
}

#[tokio::test]
async fn with_no_endpoint_the_server_runs_and_exports_nothing() {
    let mut booted = crate::booted::Booted::start_on_its_own("with_no_endpoint", &[]).await;
    health_check(booted.channel().await, None).await;
    let response = crate::booted::rest(booted.rest_address, "GET", "/healthz", &[], "").await;
    assert!(response.starts_with("HTTP/1.1 204 No Content\r\n"), "{response}");

    let ended = booted.terminate().await;
    ended.well();
    let grpc = lines_with(&ended.stdout, &[" INFO ", "gRPC request", "trace_id="]);
    assert_eq!(grpc.len(), 1, "{}", ended.stdout);
    let http =
        lines_with(&ended.stdout, &[" INFO ", "HTTP request", "route=\"/healthz\"", "trace_id="]);
    assert_eq!(http.len(), 1, "{}", ended.stdout);
}

#[tokio::test]
async fn each_request_arrives_as_a_span_a_log_record_and_metrics() {
    let collector = crate::collector::Collector::start().await;
    let test_database = database::testing::test_database().await;
    let endpoint = collector.endpoint();
    let environment = [
        ("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint.as_str()),
        ("OTEL_RESOURCE_ATTRIBUTES", "service.namespace=tests,deployment.environment.name=test"),
    ];
    let _leader = leader_elsewhere(test_database.url()).await;
    let mut booted =
        crate::booted::Booted::start("each_request_arrives", test_database.url(), &environment)
            .await;

    let grpc_trace = "4bf92f3577b34da6a3ce929d0e0e4736";
    let rest_trace = "0af7651916cd43dd8448eb211c80319c";
    let (grpc_parent, rest_parent) = ("00f067aa0ba902b7", "b7ad6b7169203331");
    health_check(booted.channel().await, Some(&traceparent(grpc_trace, grpc_parent))).await;
    let traceparent = traceparent(rest_trace, rest_parent);
    let response = crate::booted::rest(
        booted.rest_address,
        "GET",
        "/healthz",
        &[("traceparent", &traceparent)],
        "",
    )
    .await;
    assert!(response.starts_with("HTTP/1.1 204 No Content\r\n"), "{response}");
    let ended = booted.terminate().await;
    ended.well();

    let paths: std::collections::BTreeSet<_> = collector.paths().into_iter().collect();
    assert_eq!(
        paths,
        std::collections::BTreeSet::from(
            ["/v1/logs", "/v1/metrics", "/v1/traces"].map(str::to_owned)
        )
    );
    for export in collector.exports() {
        assert_eq!(export.headers["content-type"], "application/x-protobuf", "{}", export.path);
        assert_eq!(export.headers["content-encoding"], "gzip", "{}", export.path);
    }

    let spans = collector.spans();
    let grpc = span_named(&spans, "grpc.health.v1.Health/Check");
    assert_eq!(grpc.kind(), opentelemetry_proto::tonic::trace::v1::span::SpanKind::Server);
    assert_eq!(
        (crate::collector::hex(&grpc.trace_id), crate::collector::hex(&grpc.parent_span_id)),
        (grpc_trace.to_owned(), grpc_parent.to_owned())
    );
    assert_eq!(attribute(&grpc.attributes, "rpc.system.name").as_deref(), Some("grpc"));
    assert_eq!(
        attribute(&grpc.attributes, "rpc.method").as_deref(),
        Some("grpc.health.v1.Health/Check")
    );
    assert_eq!(attribute(&grpc.attributes, "rpc.response.status_code").as_deref(), Some("OK"));

    let http = span_named(&spans, "GET /healthz");
    assert_eq!(http.kind(), opentelemetry_proto::tonic::trace::v1::span::SpanKind::Server);
    assert_eq!(
        (crate::collector::hex(&http.trace_id), crate::collector::hex(&http.parent_span_id)),
        (rest_trace.to_owned(), rest_parent.to_owned())
    );
    for (key, value) in [
        ("http.request.method", "GET"),
        ("http.route", "/healthz"),
        ("http.response.status_code", "204"),
        ("url.scheme", "http"),
    ] {
        assert_eq!(attribute(&http.attributes, key).as_deref(), Some(value), "{key}");
    }

    let logs = collector.logs();
    for (message, trace, span) in
        [("gRPC request", grpc_trace, grpc), ("HTTP request", rest_trace, http)]
    {
        let records: Vec<_> =
            logs.iter().filter(|(_, record)| crate::collector::body(record) == message).collect();
        assert_eq!(records.len(), 1, "{message}");
        let (_, record) = records[0];
        assert_eq!(crate::collector::hex(&record.trace_id), trace, "{message}");
        assert_eq!(record.span_id, span.span_id, "{message}");
        assert_eq!(record.severity_text, "INFO", "{message}");
        let line = lines_with(&ended.stdout, &[message, &format!("trace_id={trace}")]);
        assert_eq!(line.len(), 1, "{message}: {}", ended.stdout);
    }

    let metrics = collector.metrics();
    let http_points = histogram_points(&metrics, "http.server.request.duration");
    assert!(
        http_points.iter().any(|point| {
            attribute(point, "http.route").as_deref() == Some("/healthz")
                && attribute(point, "http.response.status_code").as_deref() == Some("204")
                && attribute(point, "http.request.method").as_deref() == Some("GET")
        }),
        "{http_points:?}"
    );
    let grpc_points = histogram_points(&metrics, "rpc.server.call.duration");
    assert!(
        grpc_points.iter().any(|point| {
            attribute(point, "rpc.method").as_deref() == Some("grpc.health.v1.Health/Check")
                && attribute(point, "rpc.response.status_code").as_deref() == Some("OK")
        }),
        "{grpc_points:?}"
    );
    let metric_names: std::collections::BTreeSet<_> =
        metrics.iter().map(|(_, metric)| metric.name.as_str()).collect();
    for name in ["db.client.connection.wait_time", "db.client.connection.count"] {
        assert!(metric_names.contains(name), "{name}: {metric_names:?}");
    }

    let keys = [
        "service.name",
        "service.version",
        "service.instance.id",
        "service.namespace",
        "deployment.environment.name",
    ];
    let resources = spans
        .iter()
        .map(|(resource, _)| resource)
        .chain(logs.iter().map(|(resource, _)| resource))
        .chain(metrics.iter().map(|(resource, _)| resource));
    let seen: std::collections::BTreeSet<Vec<_>> = resources
        .map(|resource| {
            keys.iter().map(|key| crate::collector::attribute(&resource.attributes, key)).collect()
        })
        .collect();
    assert_eq!(seen.len(), 1, "{seen:?}");
    let resource = seen.into_iter().next().unwrap();
    assert_eq!(resource[0].as_deref(), Some("garimpo"));
    assert_eq!(resource[1].as_deref(), Some(crate::booted::VERSION));
    assert!(resource[2].as_ref().is_some_and(|id| id.len() == 36), "{resource:?}");
    assert_eq!(resource[3].as_deref(), Some("tests"));
    assert_eq!(resource[4].as_deref(), Some("test"));
}

#[tokio::test]
async fn an_unknown_path_or_method_is_a_constant() {
    let collector = crate::collector::Collector::start().await;
    let endpoint = collector.endpoint();
    let environment = [("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint.as_str())];
    let mut booted =
        crate::booted::Booted::start_on_its_own("an_unknown_path_or_method", &environment).await;

    let response =
        crate::booted::rest(booted.rest_address, "GET", "/probe-path-sent?q=probe-query", &[], "")
            .await;
    assert!(response.starts_with("HTTP/1.1 404 Not Found\r\n"), "{response}");
    let mut client = tonic::client::Grpc::new(booted.channel().await);
    client.ready().await.unwrap();
    let codec = tonic_prost::ProstCodec::<(), ()>::default();
    let path = tonic::codegen::http::uri::PathAndQuery::from_static(
        "/garimpo.v1.GarimpoService/ProbeMethodSent",
    );
    let status = client.unary(tonic::Request::new(()), path, codec).await.unwrap_err();
    assert_eq!(status.code(), tonic::Code::Unimplemented, "{status:?}");
    booted.terminate().await.well();

    for export in collector.exports() {
        let bytes = String::from_utf8_lossy(&export.bytes);
        for sent in ["probe-path-sent", "probe-query", "ProbeMethodSent"] {
            assert!(!bytes.contains(sent), "{sent} in {}", export.path);
        }
    }

    let metrics = collector.metrics();
    let http = histogram_points(&metrics, "http.server.request.duration");
    let not_found: Vec<_> = http
        .iter()
        .filter(|point| attribute(point, "http.response.status_code").as_deref() == Some("404"))
        .collect();
    assert_eq!(not_found.len(), 1, "{http:?}");
    assert_eq!(attribute(not_found[0], "http.route"), None);
    let grpc = histogram_points(&metrics, "rpc.server.call.duration");
    let unknown: Vec<_> = grpc
        .iter()
        .filter(|point| {
            attribute(point, "rpc.response.status_code").as_deref() == Some("UNIMPLEMENTED")
        })
        .collect();
    assert_eq!(unknown.len(), 1, "{grpc:?}");
    assert_eq!(attribute(unknown[0], "rpc.method").as_deref(), Some("_OTHER"));

    let spans = collector.spans();
    let http = span_named(&spans, "GET");
    assert_eq!(attribute(&http.attributes, "http.route"), None);
    let grpc = span_named(&spans, "_OTHER");
    assert_eq!(attribute(&grpc.attributes, "error.type").as_deref(), Some("UNIMPLEMENTED"));
}

#[tokio::test]
async fn each_signal_goes_to_its_own_endpoint_with_the_headers() {
    let (all, traces, logs, metrics) = (
        crate::collector::Collector::start().await,
        crate::collector::Collector::start().await,
        crate::collector::Collector::start().await,
        crate::collector::Collector::start().await,
    );
    let all_endpoint = all.endpoint();
    let traces_endpoint = format!("{}/v1/traces", traces.endpoint());
    let logs_endpoint = format!("{}/v1/logs", logs.endpoint());
    let metrics_endpoint = format!("{}/v1/metrics", metrics.endpoint());
    let environment = [
        ("OTEL_EXPORTER_OTLP_ENDPOINT", all_endpoint.as_str()),
        ("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT", traces_endpoint.as_str()),
        ("OTEL_EXPORTER_OTLP_LOGS_ENDPOINT", logs_endpoint.as_str()),
        ("OTEL_EXPORTER_OTLP_METRICS_ENDPOINT", metrics_endpoint.as_str()),
        ("OTEL_EXPORTER_OTLP_HEADERS", "authorization=Bearer%20a-token,x-scope-orgid=tenant"),
    ];
    let booted =
        crate::booted::Booted::start_on_its_own("each_signal_goes_to_its_own", &environment).await;
    let response = crate::booted::rest(booted.rest_address, "GET", "/healthz", &[], "").await;
    assert!(response.starts_with("HTTP/1.1 204 No Content\r\n"), "{response}");
    booted.terminate().await.well();

    assert_eq!(all.paths(), [""; 0]);
    for (collector, path) in
        [(&traces, "/v1/traces"), (&logs, "/v1/logs"), (&metrics, "/v1/metrics")]
    {
        assert_eq!(collector.paths(), [path]);
        for export in collector.exports() {
            assert_eq!(export.headers["authorization"], "Bearer a-token", "{path}");
            assert_eq!(export.headers["x-scope-orgid"], "tenant", "{path}");
        }
    }
    assert_ne!(traces.spans().len(), 0);
    assert_ne!(logs.logs().len(), 0);
    assert_ne!(metrics.metrics().len(), 0);
}

const PASSWORD: &str = "the-password-of-the-database-url";
const HEADER: &str = "the-value-of-the-exporters-header";

const SECRETS: [&str; 7] = [
    PASSWORD,
    HEADER,
    crate::SENSITIVE.1,
    crate::REGULAR.1,
    crate::TOTP.1,
    crate::ADMIN_LOG.1,
    crate::BLIND_INDEX.1,
];

#[tokio::test]
async fn no_secret_is_exported_or_written() {
    let collector = crate::collector::Collector::start().await;
    let endpoint = collector.endpoint();
    let headers = format!("authorization=Bearer%20{HEADER}");
    let environment = [
        ("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint.as_str()),
        ("OTEL_EXPORTER_OTLP_HEADERS", headers.as_str()),
        ("RUST_LOG", "trace"),
    ];
    let test_database = database::testing::test_database().await;
    let url = test_database.url();
    let separator = if url.contains('?') { '&' } else { '?' };
    let reached = format!("{url}{separator}password={PASSWORD}");
    let mut booted =
        crate::booted::Booted::start("no_secret_reached", &reached, &environment).await;
    let response = crate::booted::rest(booted.rest_address, "GET", "/healthz", &[], "").await;
    assert!(response.starts_with("HTTP/1.1 204 No Content\r\n"), "{response}");
    health_check(booted.channel().await, None).await;
    let reached = booted.terminate().await;

    let unreached = format!("postgres://garimpo:{PASSWORD}@127.0.0.1:1/garimpo");
    let unreached =
        crate::booted::Booted::refused("no_secret_unreached", &unreached, &environment).await;

    reached.well();
    assert_eq!(unreached.stderr, "");
    for ended in [&reached, &unreached] {
        for secret in SECRETS {
            assert!(!ended.stdout.contains(secret), "{secret} on stdout");
        }
    }
    let failed = [" ERROR ", "the migrations' lock: connecting: error connecting to server"];
    assert_eq!(lines_with(&unreached.stdout, &failed).len(), 1);

    let exports = collector.exports();
    assert!(exports.iter().any(|export| export.path == "/v1/logs"));
    for export in exports {
        assert_eq!(export.headers["authorization"], format!("Bearer {HEADER}").as_str());
        let bytes = String::from_utf8_lossy(&export.bytes);
        for secret in SECRETS {
            assert!(!bytes.contains(secret), "{secret} in {}", export.path);
        }
    }
}

#[tokio::test]
async fn a_log_just_before_sigterm_reaches_the_collector() {
    let collector = crate::collector::Collector::start().await;
    let endpoint = collector.endpoint();
    let environment = [("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint.as_str())];
    let booted =
        crate::booted::Booted::start_on_its_own("a_log_just_before_sigterm", &environment).await;
    let response = crate::booted::rest(booted.rest_address, "GET", "/healthz", &[], "").await;
    assert!(response.starts_with("HTTP/1.1 204 No Content\r\n"), "{response}");
    booted.terminate().await.well();

    let logs = collector.logs();
    let requests: Vec<_> = logs
        .iter()
        .filter(|(_, record)| crate::collector::body(record) == "HTTP request")
        .collect();
    assert_eq!(requests.len(), 1, "{logs:?}");
}

#[tokio::test]
async fn with_the_collector_down_the_server_serves_and_exits() {
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", closed.local_addr().unwrap());
    drop(closed);
    serves_and_exits_well("with_the_collector_down", &endpoint).await;
}

#[tokio::test]
async fn with_the_collector_hung_the_server_serves_and_exits() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let mut held = Vec::new();
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            held.push(stream);
        }
    });
    serves_and_exits_well("with_the_collector_hung", &endpoint).await;
}

async fn serves_and_exits_well(name: &str, endpoint: &str) {
    let environment = [("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint)];
    let mut booted = crate::booted::Booted::start_on_its_own(name, &environment).await;
    health_check(booted.channel().await, None).await;
    let response = crate::booted::rest(booted.rest_address, "GET", "/healthz", &[], "").await;
    assert!(response.starts_with("HTTP/1.1 204 No Content\r\n"), "{response}");
    booted.terminate().await.well();
}

#[tokio::test]
async fn an_idle_server_exports_no_spans_or_logs() {
    let collector = crate::collector::Collector::start().await;
    let endpoint = collector.endpoint();
    let environment = [("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint.as_str()), ("RUST_LOG", "trace")];
    let test_database = database::testing::test_database().await;
    let switcher = database::testing::Switcher::new(test_database.url()).await.unwrap();
    let keys = ["expire-passkey-challenges", "expire-totp-enrolments", "prune-cron-runs"];
    switcher.on(&keys).await.unwrap();
    let booted =
        crate::booted::Booted::start("an_idle_server", test_database.url(), &environment).await;
    let all_keys = std::collections::BTreeSet::from(keys.map(str::to_owned));
    let seen = || claimed_cron_keys(&collector.spans());
    let waited = tokio::time::timeout(crate::WAIT_MAX, async {
        while seen() != all_keys {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    });
    let waited = waited.await;
    assert!(waited.is_ok(), "crons claimed {:?} of {all_keys:?}", seen());
    booted.terminate().await.well();

    let spans = collector.spans();
    assert_eq!(names(&without_background(&spans)), ["read transaction"]);
    assert_eq!(traces_of(&spans, KEY_CHECK).len(), 1);
    assert_eq!(claimed_cron_keys(&spans), all_keys);
    let runs: std::collections::BTreeSet<_> = spans
        .iter()
        .filter(|(_, span)| span.name == CRON_SLOT)
        .map(|(_, span)| attribute(&span.attributes, "cron.run"))
        .collect();
    let on = std::collections::BTreeSet::from(["claimed", "taken"].map(|run| Some(run.to_owned())));
    assert!(runs.is_subset(&on), "{runs:?}");

    let background = background_traces(&spans);
    let (of_background, others): (Vec<_>, Vec<_>) =
        collector.logs().into_iter().partition(|(_, record)| background.contains(&record.trace_id));
    let of_crons: std::collections::BTreeSet<_> =
        of_background.iter().map(|(_, record)| crate::collector::body(record)).collect();
    for ran in ["cron run started", "cron run ended"] {
        assert!(of_crons.contains(ran), "{ran}: {of_crons:?}");
    }
    let logs: std::collections::BTreeSet<_> =
        others.iter().map(|(_, record)| crate::collector::body(record)).collect();
    let boot_and_stop = [
        "migrated",
        "the keys are the database's",
        "gRPC listening",
        "REST listening",
        "admin gRPC listening",
        "leading",
        "draining",
        "the leader's tasks stopped, so its lock goes",
    ];
    assert_eq!(logs, std::collections::BTreeSet::from(boot_and_stop.map(str::to_owned)));
}

#[tokio::test]
async fn otlp_logs_off_leaves_the_rest() {
    let collector = crate::collector::Collector::start().await;
    let endpoint = collector.endpoint();
    let environment =
        [("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint.as_str()), ("OTEL_LOGS_EXPORTER", "none")];
    let booted = crate::booted::Booted::start_on_its_own("otlp_logs_off", &environment).await;
    let response = crate::booted::rest(booted.rest_address, "GET", "/healthz", &[], "").await;
    assert!(response.starts_with("HTTP/1.1 204 No Content\r\n"), "{response}");
    let ended = booted.terminate().await;
    ended.well();

    let paths: std::collections::BTreeSet<_> = collector.paths().into_iter().collect();
    assert_eq!(
        paths,
        std::collections::BTreeSet::from(["/v1/metrics", "/v1/traces"].map(str::to_owned))
    );
    span_named(&collector.spans(), "GET /healthz");
    assert_eq!(lines_with(&ended.stdout, &["HTTP request", "route=\"/healthz\""]).len(), 1);
}

const ADMIN_EMAIL: &str = "the-admin@example.com";
const WRONG_PASSWORD: &str = "the-wrong-password-of-the-admin";
const NEW_PASSWORD: &str = "the-new-password-of-the-admin";

#[tokio::test]
async fn no_admin_password_token_or_email_is_exported_or_written() {
    let collector = crate::collector::Collector::start().await;
    let endpoint = collector.endpoint();
    let environment = [("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint.as_str()), ("RUST_LOG", "trace")];
    let test_database = database::testing::test_database().await;
    let name = "no_admin_secret";
    let made = crate::admin::run(
        name,
        test_database.url(),
        crate::admin::KEYS,
        &format!("{ADMIN_EMAIL}\n"),
    )
    .await;
    assert!(made.status.success(), "{made:?}");
    let stdout = String::from_utf8(made.stdout).unwrap();
    let password = stdout.lines().find_map(|line| line.strip_prefix("password: ")).unwrap();
    let booted = crate::booted::Booted::start(name, test_database.url(), &environment).await;
    let mut client = crate::admin::AdminClient::connect(format!("http://{}", booted.admin_address))
        .await
        .unwrap();

    for (email, password) in [(ADMIN_EMAIL, WRONG_PASSWORD), ("someone-else@example.com", password)]
    {
        let refused = crate::admin::sign_in(&mut client, email, password).await.err().unwrap();
        assert_eq!(refused.code(), tonic::Code::Unauthenticated);
    }
    let token =
        crate::admin::sign_in(&mut client, ADMIN_EMAIL, password).await.unwrap().session_token;
    let refused = client
        .who_am_i(crate::admin::with_token(crate::admin_proto::WhoAmIRequest {}, &token))
        .await;
    assert_eq!(refused.err().unwrap().code(), tonic::Code::PermissionDenied);
    let change = crate::admin_proto::ChangePasswordRequest {
        current_password: password.to_owned(),
        new_password: NEW_PASSWORD.to_owned(),
        second_factor: Some(crate::admin_proto::change_password_request::SecondFactor::None(())),
    };
    client.change_password(crate::admin::with_token(change, &token)).await.unwrap();
    client
        .who_am_i(crate::admin::with_token(crate::admin_proto::WhoAmIRequest {}, &token))
        .await
        .unwrap();
    let enrol = crate::admin::with_token(crate::admin_proto::EnrolTotpRequest {}, &token);
    let uri = client.enrol_totp(enrol).await.unwrap().into_inner().otpauth_uri;
    let secret = totp::testing::secret_of_uri(&uri);
    let (_, base32) = uri.split_once("secret=").unwrap();
    let base32 = base32.split('&').next().unwrap().to_owned();
    #[expect(clippy::disallowed_methods, reason = "the server's wall clock, as an app reads it")]
    let now = time::OffsetDateTime::now_utc();
    let step = totp::Step::at(now.unix_timestamp()).unwrap();
    let confirming = totp::testing::code_text(&secret, step);
    let confirm = crate::admin_proto::ConfirmTotpRequest {
        password: NEW_PASSWORD.to_owned(),
        totp_code: confirming.clone(),
    };
    let codes =
        client.confirm_totp(crate::admin::with_token(confirm, &token)).await.unwrap().into_inner();
    let signing_in = totp::testing::code_text(&secret, totp::Step::new(step.get() + 1));
    let request = crate::admin_proto::SignInRequest {
        email: ADMIN_EMAIL.to_owned(),
        password: NEW_PASSWORD.to_owned(),
        second_factor: Some(crate::admin_proto::sign_in_request::SecondFactor::TotpCode(
            signing_in.clone(),
        )),
    };
    let totp_token = client.sign_in(request).await.unwrap().into_inner().session_token;
    let proven = crate::admin_proto::PasswordProof {
        password: NEW_PASSWORD.to_owned(),
        second_factor: Some(crate::admin_proto::password_proof::SecondFactor::RecoveryCode(
            codes.recovery_codes[0].clone(),
        )),
    };
    let remove = crate::admin_proto::RemoveTotpRequest {
        proof: Some(crate::admin_proto::StepUpProof {
            by: Some(crate::admin_proto::step_up_proof::By::Password(proven)),
        }),
    };
    client.remove_totp(crate::admin::with_token(remove, &totp_token)).await.unwrap();
    let sign_out = crate::admin::with_token(crate::admin_proto::SignOutRequest {}, &totp_token);
    client.sign_out(sign_out).await.unwrap();
    let ended = booted.terminate().await;

    ended.well();
    let mut secrets =
        vec![ADMIN_EMAIL, "someone-else", password, WRONG_PASSWORD, NEW_PASSWORD, &token];
    secrets.extend([uri.as_str(), &base32, &confirming, &signing_in, &totp_token]);
    secrets.extend(codes.recovery_codes.iter().map(String::as_str));
    for secret in &secrets {
        assert!(!ended.stdout.contains(secret), "{secret} on stdout");
    }
    let requests = collector.spans();
    let methods: std::collections::BTreeSet<_> = requests
        .iter()
        .filter(|(_, span)| span.name.starts_with("garimpo.admin.v1.AdminService/"))
        .map(|(_, span)| span.name.clone())
        .collect();
    assert_eq!(methods.len(), 7, "{methods:?}");
    for export in collector.exports() {
        let bytes = String::from_utf8_lossy(&export.bytes);
        for secret in &secrets {
            assert!(!bytes.contains(secret), "{secret} in {}", export.path);
        }
    }
}

#[tokio::test]
async fn each_served_pool_exports_its_own_metrics() {
    let collector = crate::collector::Collector::start().await;
    let endpoint = collector.endpoint();
    let environment = [("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint.as_str())];
    let test_database = database::testing::test_database().await;
    let switcher = database::testing::Switcher::new(test_database.url()).await.unwrap();
    switcher.on(&["prune-cron-runs"]).await.unwrap();
    let booted = crate::booted::Booted::start(
        "each_served_pool_exports_its_own_metrics",
        test_database.url(),
        &environment,
    )
    .await;

    let mut admin = crate::admin::AdminClient::connect(format!("http://{}", booted.admin_address))
        .await
        .unwrap();
    let refused = crate::admin::sign_in(&mut admin, "missing@example.com", "wrong-password-1")
        .await
        .err()
        .unwrap();
    assert_eq!(refused.code(), tonic::Code::Unauthenticated);
    let (client, connection) =
        tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    let active_pools = "SELECT count(DISTINCT application_name) FROM pg_stat_activity
                        WHERE datname = current_database()
                          AND application_name IN ('admin', 'crons', 'outbox', 'public')";
    tokio::time::timeout(crate::WAIT_MAX, async {
        while client.query_one(active_pools, &[]).await.unwrap().get::<_, i64>(0) < 4 {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    booted.terminate().await.well();

    let metrics = collector.metrics();
    let wait_pools: std::collections::BTreeSet<String> =
        histogram_points(&metrics, "db.client.connection.wait_time")
            .into_iter()
            .filter_map(|point| attribute(&point, "db.client.connection.pool.name"))
            .collect();
    let expected =
        std::collections::BTreeSet::from(["admin", "crons", "outbox", "public"].map(str::to_owned));
    assert_eq!(wait_pools, expected);

    let count_pools: std::collections::BTreeSet<String> = metrics
        .iter()
        .filter(|(_, metric)| metric.name == "db.client.connection.count")
        .filter_map(|(_, metric)| match &metric.data {
            Some(opentelemetry_proto::tonic::metrics::v1::metric::Data::Sum(sum)) => Some(sum),
            _ => None,
        })
        .flat_map(|sum| &sum.data_points)
        .filter_map(|point| attribute(&point.attributes, "db.client.connection.pool.name"))
        .collect();
    assert_eq!(count_pools, expected);
}
