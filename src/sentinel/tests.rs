use tokio::io::AsyncReadExt as _;
use tokio::io::AsyncWriteExt as _;

#[derive(Debug, Clone)]
struct Recorded {
    method: String,
    target: String,
    authorization: Option<String>,
    body: String,
}

type Route = fn(&str, &str, &str) -> (u16, String);

struct Fake {
    url: String,
    seen: std::sync::Arc<std::sync::Mutex<Vec<Recorded>>>,
    server: tokio::task::JoinHandle<()>,
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.server.abort();
    }
}

impl Fake {
    async fn start(route: Route) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = std::sync::Arc::clone(&seen);
        let server = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    return;
                };
                let log = std::sync::Arc::clone(&log);
                tokio::spawn(async move {
                    let recorded = read_request(&mut stream).await;
                    let (status, body) = route(&recorded.method, &recorded.target, &recorded.body);
                    log.lock().unwrap().push(recorded);
                    let response = format!(
                        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\n\
                         content-length: {}\r\nconnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    stream.write_all(response.as_bytes()).await.unwrap();
                    stream.shutdown().await.unwrap();
                });
            }
        });
        Self { url: format!("http://{address}"), seen, server }
    }

    fn seen(&self) -> Vec<Recorded> {
        self.seen.lock().unwrap().clone()
    }
}

async fn read_request(stream: &mut tokio::net::TcpStream) -> Recorded {
    let mut bytes = Vec::new();
    let mut byte = [0_u8; 1];
    while !bytes.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut byte).await.unwrap();
        bytes.push(byte[0]);
    }
    let head = String::from_utf8(bytes).unwrap();
    let mut lines = head.lines();
    let mut first = lines.next().unwrap().split(' ');
    let (method, target) = (first.next().unwrap().to_owned(), first.next().unwrap().to_owned());
    let mut length = 0_usize;
    let mut authorization = None;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        match name.to_ascii_lowercase().as_str() {
            "content-length" => length = value.trim().parse().unwrap(),
            "authorization" => authorization = Some(value.trim().to_owned()),
            _ => {},
        }
    }
    let mut body = vec![0_u8; length];
    stream.read_exact(&mut body).await.unwrap();
    Recorded { method, target, authorization, body: String::from_utf8(body).unwrap() }
}

const CONFIG: &str = r#"
[sentinel]
default_repo = "lorenzolfm/homelab"
grafana_url = "https://grafana.lorenzo.sh"
max_opened_per_sweep = 2

[[route]]
subjects = ["garimpo*"]
repo = "lorenzolfm/garimpo"

[[metric_probe]]
name = "stuck"
datasource_uid = "mimir"
promql = 'kube_pod_container_status_waiting_reason > 0'
op = ">"
threshold = 0
identity_labels = ["container", "reason"]
subject_label = "container"
title = "stuck in {reason}"

[[log_probe]]
name = "errors"
datasource_uid = "loki"
selector = '{namespace="default"}'

[[alert_probe]]
name = "alerts"
"#;

const LOGIN: &str = "lorenzolfm";

fn vector(series: &[(&str, &str, &str)]) -> String {
    let result: Vec<serde_json::Value> = series
        .iter()
        .map(|(label, value, count)| {
            serde_json::json!({"metric": {*label: *value, "reason": "ImagePullBackOff"},
                               "value": [1, *count]})
        })
        .collect();
    serde_json::json!({"status": "success", "data": {"resultType": "vector", "result": result}})
        .to_string()
}

fn homelab(method: &str, target: &str, body: &str) -> (u16, String) {
    let path = target.split('?').next().unwrap_or_default();
    match (method, path) {
        ("GET", "/api/datasources/proxy/uid/mimir/api/v1/query") => {
            (200, vector(&[("container", "garimpo-web", "1")]))
        },
        ("GET", "/api/datasources/proxy/uid/loki/loki/api/v1/query") => {
            if target.contains("offset") {
                (200, vector(&[]))
            } else {
                (200, vector(&[("service_name", "attic", "26")]))
            }
        },
        ("GET", "/api/datasources/proxy/uid/loki/loki/api/v1/query_range") => (
            200,
            serde_json::json!({"status": "success", "data": {"resultType": "streams",
                "result": [{"stream": {}, "values": [
                    ["2", "ERROR Database error: Connection pool timed out"],
                    ["1", "ERROR Database error: Connection pool timed out"]]}]}})
            .to_string(),
        ),
        ("GET", "/api/alertmanager/grafana/api/v2/alerts") => (
            200,
            serde_json::json!([{"labels": {"alertname": "Raspberry Pi is under-voltage",
                                            "severity": "warning"},
                                "annotations": {"summary": "A Pi is under-voltage."},
                                "startsAt": "2026-12-12T20:00:00Z",
                                "status": {"state": "active"}}])
            .to_string(),
        ),
        ("GET", "/user") => (200, format!(r#"{{"login":"{LOGIN}"}}"#)),
        ("GET", "/repos/lorenzolfm/homelab/issues" | "/repos/lorenzolfm/garimpo/issues") => {
            (200, "[]".to_owned())
        },
        ("POST", "/repos/lorenzolfm/homelab/issues" | "/repos/lorenzolfm/garimpo/issues") => {
            let sent: serde_json::Value = serde_json::from_str(body).unwrap();
            assert!(sent["labels"].as_array().unwrap().iter().any(|label| label == "sentinel"));
            let repo = path.trim_start_matches("/repos/").trim_end_matches("/issues");
            (201, format!(r#"{{"number":7,"html_url":"https://github.com/{repo}/issues/7"}}"#))
        },
        _ => (404, format!(r#"{{"message":"no route for {method} {path}"}}"#)),
    }
}

fn client(url: &str, accept: &'static str) -> crate::sentinel::http::Client {
    crate::sentinel::http::Client::new(
        crate::sentinel::http::Endpoint::parse(url).unwrap(),
        crate::sentinel::http::Token::new("s3cret-token").unwrap(),
        accept,
    )
    .unwrap()
}

fn now() -> time::OffsetDateTime {
    time::OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(1_797_122_400)
}

async fn run(fake: &Fake, act: bool) -> (Result<crate::sentinel::sweep::Outcome, String>, String) {
    let config = sentinel::config::parse(CONFIG).unwrap();
    let grafana = crate::sentinel::grafana::Grafana::new(client(&fake.url, "application/json"));
    let github = crate::sentinel::github::GitHub::new(client(&fake.url, "application/json"));
    let clients =
        crate::sentinel::sweep::Clients { grafana: &grafana, github: &github, login: None };
    let mut out = Vec::new();
    let options = crate::sentinel::sweep::Options { act, bodies: false };
    let outcome = crate::sentinel::sweep::sweep(&config, &clients, now(), options, &mut out)
        .await
        .map_err(|error| error.to_string());
    (outcome, String::from_utf8(out).unwrap())
}

#[test]
fn endpoints_parse_scheme_host_port_and_base_path() {
    let parse = |url| crate::sentinel::http::Endpoint::parse(url);
    let grafana = parse("https://grafana.lorenzo.sh/").unwrap();
    assert_eq!(grafana.authority(), "grafana.lorenzo.sh:443");
    assert_eq!(grafana.host_header(), "grafana.lorenzo.sh");
    let local = parse("http://127.0.0.1:3000/grafana/").unwrap();
    assert_eq!(local.authority(), "127.0.0.1:3000");
    assert_eq!(local.host_header(), "127.0.0.1:3000");
    for bad in [
        "grafana.lorenzo.sh",
        "ftp://x",
        "https://",
        "https://user:pass@x",
        "https://x?q=1",
        "https://x:0",
        "https://x:99999",
        "https://[::1]:3000",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn tokens_never_print_and_refuse_whitespace() {
    let token = crate::sentinel::http::Token::new("ghp_abc").unwrap();
    assert_eq!(format!("{token:?}"), "Token([REDACTED])");
    assert!(crate::sentinel::http::Token::new("").is_err());
    assert!(crate::sentinel::http::Token::new("a b").is_err());
    assert!(crate::sentinel::http::Token::new("a\nb").is_err());
}

#[tokio::test]
async fn grafana_queries_go_through_the_datasource_proxy_with_the_token() {
    let fake = Fake::start(homelab).await;
    let grafana = crate::sentinel::grafana::Grafana::new(client(&fake.url, "application/json"));
    let config = sentinel::config::parse(CONFIG).unwrap();
    let probe = &config.metric_probes()[0];
    let samples =
        grafana.prometheus_instant(probe.datasource_uid(), "up == 0", now()).await.unwrap();
    assert_eq!(samples[0].label("container"), Some("garimpo-web"));
    let seen = fake.seen();
    assert_eq!(
        seen[0].target,
        "/api/datasources/proxy/uid/mimir/api/v1/query?query=up%20%3D%3D%200\
         &time=2026-12-13T00%3A40%3A00Z"
    );
    assert_eq!(seen[0].authorization.as_deref(), Some("Bearer s3cret-token"));
}

#[tokio::test]
async fn a_failed_request_reports_its_status_and_an_excerpt() {
    let fake = Fake::start(|_, _, _| (403, r#"{"message":"Bad credentials"}"#.to_owned())).await;
    let github = crate::sentinel::github::GitHub::new(client(&fake.url, "application/json"));
    let error = github.login().await.unwrap_err().to_string();
    assert_eq!(error, r#"github: /user: 403 Forbidden: {"message":"Bad credentials"}"#);
}

#[tokio::test]
async fn the_ledger_pages_until_a_short_page_and_keeps_only_its_own_issues() {
    fn route(_: &str, target: &str, _: &str) -> (u16, String) {
        let marker = "<!-- garimpo-sentinel:v1 fingerprint=0123456789abcdef probe=stuck -->";
        let issue = |number: usize, login: &str, body: &str| {
            serde_json::json!({"number": number, "html_url": format!("https://x/{number}"),
                "body": body, "user": {"login": login}, "labels": [{"name": "sentinel"}],
                "state": "closed", "state_reason": "not_planned",
                "created_at": "2026-12-12T00:00:00Z", "updated_at": "2026-12-12T00:00:00Z"})
        };
        let page: Vec<serde_json::Value> = if target.ends_with("&page=1") {
            (0..100).map(|number| issue(number, "someone", marker)).collect()
        } else {
            vec![issue(100, LOGIN, marker), issue(101, LOGIN, "no marker")]
        };
        (200, serde_json::Value::Array(page).to_string())
    }
    let fake = Fake::start(route).await;
    let github = crate::sentinel::github::GitHub::new(client(&fake.url, "application/json"));
    let repo = sentinel::config::Repo::parse("lorenzolfm/homelab").unwrap();
    let (entries, skips) = github.ledger(&repo, LOGIN).await.unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].number(), 100);
    assert_eq!(entries[0].state(), sentinel::ledger::IssueState::ClosedNotPlanned);
    assert_eq!(skips, crate::sentinel::github::Skips { foreign: 100, unmarked: 1 });
    let targets: Vec<String> = fake.seen().into_iter().map(|seen| seen.target).collect();
    assert_eq!(targets.len(), 2);
    assert!(targets.iter().all(|target| target.contains("labels=sentinel&state=all")));
}

#[tokio::test]
async fn a_dry_run_plans_without_writing() {
    let fake = Fake::start(homelab).await;
    let (outcome, out) = run(&fake, false).await;
    let outcome = outcome.unwrap();
    assert_eq!(outcome.findings, 3);
    assert!(outcome.clean());
    assert_eq!(outcome.tally.opened, 2);
    assert_eq!(outcome.tally.held, 1);
    assert!(out.contains("dry run: pass --act to carry it out"), "{out}");
    assert!(
        out.contains("open     lorenzolfm/garimpo [warning] [sentinel] garimpo-web: stuck in"),
        "{out}"
    );
    assert!(out.contains("max_opened_per_sweep reached"), "{out}");
    assert!(fake.seen().iter().all(|seen| seen.method == "GET"));
}

#[tokio::test]
async fn acting_files_the_planned_issues_and_prints_their_links() {
    let fake = Fake::start(homelab).await;
    let (outcome, out) = run(&fake, true).await;
    let outcome = outcome.unwrap();
    assert!(outcome.clean(), "{out}");
    let posts: Vec<Recorded> =
        fake.seen().into_iter().filter(|seen| seen.method == "POST").collect();
    assert_eq!(posts.len(), 2);
    let titles: Vec<String> = posts
        .iter()
        .map(|post| {
            let sent: serde_json::Value = serde_json::from_str(&post.body).unwrap();
            sent["title"].as_str().unwrap().to_owned()
        })
        .collect();
    assert!(titles.iter().any(|title| title.starts_with("[sentinel] garimpo-web: stuck in")));
    assert!(out.contains("-> https://github.com/lorenzolfm/garimpo/issues/7"), "{out}");
}

#[tokio::test]
async fn an_unreadable_ledger_stops_the_sweep_before_any_write() {
    fn route(method: &str, target: &str, body: &str) -> (u16, String) {
        if target.starts_with("/repos/lorenzolfm/garimpo/issues") {
            return (502, "bad gateway".to_owned());
        }
        homelab(method, target, body)
    }
    let fake = Fake::start(route).await;
    let (outcome, _) = run(&fake, true).await;
    assert!(outcome.unwrap_err().contains("the ledger could not be read"));
    assert!(fake.seen().iter().all(|seen| seen.method == "GET"));
}

#[tokio::test]
async fn a_failing_probe_is_reported_and_the_rest_still_run() {
    fn route(method: &str, target: &str, body: &str) -> (u16, String) {
        if target.contains("/uid/mimir/") {
            return (
                400,
                r#"{"status":"error","errorType":"bad_data","error":"parse error"}"#.to_owned(),
            );
        }
        homelab(method, target, body)
    }
    let fake = Fake::start(route).await;
    let (outcome, out) = run(&fake, false).await;
    let outcome = outcome.unwrap();
    assert_eq!(outcome.probe_failures, 1);
    assert!(!outcome.clean());
    assert_eq!(outcome.findings, 2);
    assert!(out.contains("! probe stuck: grafana:"), "{out}");
}
