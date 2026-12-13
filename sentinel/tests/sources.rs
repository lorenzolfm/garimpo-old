#[test]
fn a_prometheus_vector_parses_into_labelled_samples() {
    let body = br#"{"status":"success","data":{"resultType":"vector","result":[
        {"metric":{"namespace":"default","pod":"grafana-6487488b99-rprjl"},
         "value":[1797122241.936,"4"]},
        {"metric":{"namespace":"default","pod":"x"},"value":[1797122241.936,"NaN"]},
        {"metric":{},"value":[1797122241.936,"+Inf"]}
    ]}}"#;
    let samples = sentinel::sources::parse_vector(body).unwrap();
    assert_eq!(samples.len(), 3);
    assert_eq!(samples[0].label("pod"), Some("grafana-6487488b99-rprjl"));
    assert!((samples[0].value() - 4.0).abs() < f64::EPSILON);
    assert!(samples[1].value().is_nan());
    assert!(samples[2].value().is_infinite());
}

#[test]
fn a_scalar_result_is_one_unlabelled_sample() {
    let body = br#"{"status":"success","data":{"resultType":"scalar","result":[1.0,"7"]}}"#;
    let samples = sentinel::sources::parse_vector(body).unwrap();
    assert_eq!(samples.len(), 1);
    assert!(samples[0].labels().is_empty());
}

#[test]
fn a_failed_query_reports_the_servers_reason() {
    let body = br#"{"status":"error","errorType":"bad_data","error":"parse error at char 3"}"#;
    assert_eq!(
        sentinel::sources::parse_vector(body).unwrap_err(),
        sentinel::sources::SourceError::Failed {
            error_type: "bad_data".to_owned(),
            error: "parse error at char 3".to_owned(),
        }
    );
}

#[test]
fn a_matrix_is_not_mistaken_for_a_vector() {
    let body = br#"{"status":"success","data":{"resultType":"matrix","result":[]}}"#;
    assert!(matches!(
        sentinel::sources::parse_vector(body),
        Err(sentinel::sources::SourceError::UnexpectedResult { .. })
    ));
}

#[test]
fn bad_sample_values_are_refused() {
    let body = br#"{"status":"success","data":{"resultType":"vector","result":[
        {"metric":{},"value":[1,"four"]}]}}"#;
    assert!(matches!(
        sentinel::sources::parse_vector(body),
        Err(sentinel::sources::SourceError::InvalidValue { .. })
    ));
}

#[test]
fn loki_streams_flatten_newest_first() {
    let body = br#"{"status":"success","data":{"resultType":"streams","result":[
        {"stream":{"service_name":"attic"},"values":[["1797107116489612176","older"]]},
        {"stream":{"service_name":"attic"},"values":[["1797107202889437978","newest"],
                                                     ["1797107119058902966","middle"]]}
    ]}}"#;
    let lines = sentinel::sources::parse_streams(body).unwrap();
    let texts: Vec<&str> = lines.iter().map(sentinel::sources::LogLine::line).collect();
    assert_eq!(texts, ["newest", "middle", "older"]);
}

#[test]
fn grafana_alerts_parse_with_state_and_start() {
    let body = br#"[
      {"labels":{"alertname":"Raspberry Pi is under-voltage","severity":"warning",
                  "instance":"homelab-0"},
       "annotations":{"summary":"A Pi has been under-voltage for 30 minutes.",
                      "runbook":"vcgencmd get_throttled"},
       "startsAt":"2026-12-12T20:00:00.000Z","endsAt":"2026-12-13T01:00:00Z",
       "generatorURL":"https://grafana.lorenzo.sh/alerting/grafana/node-undervoltage/view",
       "fingerprint":"abc","status":{"state":"active","silencedBy":[],"inhibitedBy":[]}},
      {"labels":{"alertname":"silenced"},"annotations":{},"startsAt":"2026-12-12T20:00:00Z",
       "generatorURL":"javascript:alert(1)","status":{"state":"suppressed"}}
    ]"#;
    let alerts = sentinel::sources::parse_alerts(body).unwrap();
    assert_eq!(alerts.len(), 2);
    assert_eq!(alerts[0].state(), sentinel::sources::AlertState::Active);
    assert_eq!(alerts[0].starts_at().hour(), 20);
    assert_eq!(alerts[0].labels()["instance"], "homelab-0");
    assert_eq!(alerts[1].state(), sentinel::sources::AlertState::Suppressed);
    assert_eq!(alerts[1].generator_url(), None);
}

#[test]
fn an_alert_with_a_bad_start_time_is_refused() {
    let body = br#"[{"labels":{},"annotations":{},"startsAt":"yesterday"}]"#;
    assert!(matches!(
        sentinel::sources::parse_alerts(body),
        Err(sentinel::sources::SourceError::InvalidTime { .. })
    ));
}

#[test]
fn oversized_bodies_are_refused_before_parsing() {
    let body = vec![b' '; sentinel::sources::BODY_BYTES_MAX + 1];
    assert!(matches!(
        sentinel::sources::parse_vector(&body),
        Err(sentinel::sources::SourceError::TooLarge { .. })
    ));
    assert!(matches!(
        sentinel::sources::parse_alerts(&body),
        Err(sentinel::sources::SourceError::TooLarge { .. })
    ));
}

const SIXTEEN_MIB: usize = 16 * 1024 * 1024;
const SIXTY_FOUR_KIB: usize = 64 * 1024;

fn padded(json: &str, len: usize) -> Vec<u8> {
    let mut body = json.as_bytes().to_vec();
    body.resize(len, b' ');
    body
}

fn vector_body(series: &[serde_json::Value]) -> Vec<u8> {
    serde_json::json!({"status": "success", "data": {"resultType": "vector", "result": series}})
        .to_string()
        .into_bytes()
}

fn series(labels: &serde_json::Value) -> serde_json::Value {
    serde_json::json!({"metric": labels, "value": [1, "1"]})
}

fn streams_body(values: &[(String, String)]) -> Vec<u8> {
    serde_json::json!({"status": "success", "data": {"resultType": "streams",
        "result": [{"stream": {}, "values": values}]}})
    .to_string()
    .into_bytes()
}

fn alert(state: &str, generator_url: &str) -> serde_json::Value {
    serde_json::json!({"labels": {"alertname": "a"}, "annotations": {},
        "startsAt": "2026-12-12T20:00:00Z", "generatorURL": generator_url,
        "status": {"state": state}})
}

fn too_many(what: &'static str, count: usize, max: usize) -> sentinel::sources::SourceError {
    sentinel::sources::SourceError::TooMany { what, count, max }
}

#[test]
fn a_body_of_exactly_sixteen_mebibytes_is_parsed() {
    let vector =
        padded(r#"{"status":"success","data":{"resultType":"vector","result":[]}}"#, SIXTEEN_MIB);
    assert_eq!(sentinel::sources::parse_vector(&vector).unwrap(), []);
    let alerts = padded("[]", SIXTEEN_MIB);
    assert_eq!(sentinel::sources::parse_alerts(&alerts).unwrap(), []);
    let over = padded("[]", SIXTEEN_MIB + 1);
    assert_eq!(
        sentinel::sources::parse_alerts(&over).unwrap_err(),
        sentinel::sources::SourceError::TooLarge { bytes: SIXTEEN_MIB + 1, max: SIXTEEN_MIB }
    );
}

#[test]
fn prometheus_special_values_parse_as_floats() {
    assert!(sentinel::sources::parse_value("NaN").unwrap().is_nan());
    assert_eq!(sentinel::sources::parse_value("+Inf").unwrap(), f64::INFINITY);
    assert_eq!(sentinel::sources::parse_value("Inf").unwrap(), f64::INFINITY);
    assert_eq!(sentinel::sources::parse_value("-Inf").unwrap(), f64::NEG_INFINITY);
    assert_eq!(sentinel::sources::parse_value("-2.5e3").unwrap(), -2500.0);
    assert_eq!(
        sentinel::sources::parse_value("").unwrap_err(),
        sentinel::sources::SourceError::InvalidValue { value: String::new() }
    );
}

#[test]
fn a_scalar_result_keeps_its_value() {
    let body = br#"{"status":"success","data":{"resultType":"scalar","result":[1.0,"-Inf"]}}"#;
    let samples = sentinel::sources::parse_vector(body).unwrap();
    assert_eq!(
        samples,
        [sentinel::sources::Sample::new(std::collections::BTreeMap::new(), f64::NEG_INFINITY)]
    );
}

#[test]
fn a_failed_query_without_an_error_type_reports_its_status() {
    let body = br#"{"status":"error"}"#;
    assert_eq!(
        sentinel::sources::parse_vector(body).unwrap_err(),
        sentinel::sources::SourceError::Failed {
            error_type: "error".to_owned(),
            error: String::new()
        }
    );
}

#[test]
fn a_successful_response_without_data_is_refused() {
    let body = br#"{"status":"success"}"#;
    assert!(matches!(
        sentinel::sources::parse_streams(body),
        Err(sentinel::sources::SourceError::Json { .. })
    ));
}

#[test]
fn a_vector_holds_at_most_ten_thousand_series() {
    let max = sentinel::sources::SERIES_MAX;
    let one = series(&serde_json::json!({}));
    let full = vector_body(&vec![one.clone(); max]);
    assert_eq!(sentinel::sources::parse_vector(&full).unwrap().len(), max);
    let over = vector_body(&vec![one; max + 1]);
    assert_eq!(
        sentinel::sources::parse_vector(&over).unwrap_err(),
        too_many("series", max + 1, max)
    );
}

#[test]
fn a_series_holds_a_bounded_number_of_labels() {
    let max = sentinel::sources::LABELS_PER_SERIES_MAX;
    let labels = |count: usize| -> serde_json::Value {
        (0..count).map(|index| (format!("l{index}"), serde_json::json!("v"))).collect()
    };
    let full = vector_body(&[series(&labels(max))]);
    assert_eq!(sentinel::sources::parse_vector(&full).unwrap()[0].labels().len(), max);
    let over = vector_body(&[series(&labels(max + 1))]);
    assert_eq!(
        sentinel::sources::parse_vector(&over).unwrap_err(),
        too_many("labels on one series", max + 1, max)
    );
}

#[test]
fn a_label_value_holds_a_bounded_number_of_bytes() {
    let max = sentinel::sources::LABEL_VALUE_MAX_BYTES;
    let full = vector_body(&[series(&serde_json::json!({"pod": "p".repeat(max)}))]);
    assert_eq!(
        sentinel::sources::parse_vector(&full).unwrap()[0].label("pod").map(str::len),
        Some(max)
    );
    let over = vector_body(&[series(&serde_json::json!({"pod": "p".repeat(max + 1)}))]);
    assert_eq!(
        sentinel::sources::parse_vector(&over).unwrap_err(),
        too_many("bytes in one label value", max + 1, max)
    );
    let alerts = serde_json::json!([{"labels": {"pod": "p".repeat(max + 1)},
        "startsAt": "2026-12-12T20:00:00Z"}]);
    assert_eq!(
        sentinel::sources::parse_alerts(alerts.to_string().as_bytes()).unwrap_err(),
        too_many("bytes in one label value", max + 1, max)
    );
}

#[test]
fn log_lines_keep_their_nanosecond_timestamps() {
    let body = streams_body(&[("1797107116489612176".to_owned(), "x".to_owned())]);
    let lines = sentinel::sources::parse_streams(&body).unwrap();
    assert_eq!(lines[0].timestamp_ns(), "1797107116489612176");
}

#[test]
fn a_response_holds_at_most_five_thousand_log_lines() {
    let max = sentinel::sources::LINES_MAX;
    let values = |count: usize| -> Vec<(String, String)> {
        (0..count).map(|index| (index.to_string(), "x".to_owned())).collect()
    };
    assert_eq!(sentinel::sources::parse_streams(&streams_body(&values(max))).unwrap().len(), max);
    assert_eq!(
        sentinel::sources::parse_streams(&streams_body(&values(max + 1))).unwrap_err(),
        too_many("log lines", max + 1, max)
    );
}

#[test]
fn long_log_lines_are_cut_at_sixty_four_kibibytes() {
    let exact = "a".repeat(SIXTY_FOUR_KIB);
    let longer = "b".repeat(SIXTY_FOUR_KIB + 1);
    let body = streams_body(&[("2".to_owned(), exact.clone()), ("1".to_owned(), longer)]);
    let lines = sentinel::sources::parse_streams(&body).unwrap();
    assert_eq!(lines[0].line(), exact);
    assert_eq!(lines[1].line(), "b".repeat(SIXTY_FOUR_KIB));
}

#[test]
fn a_cut_never_splits_a_character() {
    let line = format!("a{}", "é".repeat(SIXTY_FOUR_KIB));
    let lines = sentinel::sources::parse_streams(&streams_body(&[("1".to_owned(), line)])).unwrap();
    assert_eq!(lines[0].line().len(), SIXTY_FOUR_KIB - 1);
    assert!(lines[0].line().ends_with('é'));
}

#[test]
fn a_response_holds_at_most_five_thousand_alerts() {
    let max = sentinel::sources::ALERTS_MAX;
    let one = alert("active", "");
    let full = serde_json::Value::Array(vec![one.clone(); max]).to_string();
    assert_eq!(sentinel::sources::parse_alerts(full.as_bytes()).unwrap().len(), max);
    let over = serde_json::Value::Array(vec![one; max + 1]).to_string();
    assert_eq!(
        sentinel::sources::parse_alerts(over.as_bytes()).unwrap_err(),
        too_many("alerts", max + 1, max)
    );
}

#[test]
fn alert_states_and_generator_links_are_kept() {
    let body = serde_json::json!([
        alert("unprocessed", "https://grafana.example/alerting/x"),
        alert("suppressed", "http://grafana.local/x"),
        alert("active", "ftp://grafana.example/x"),
        alert("anything-else", ""),
    ])
    .to_string();
    let alerts = sentinel::sources::parse_alerts(body.as_bytes()).unwrap();
    let seen: Vec<(sentinel::sources::AlertState, Option<&str>)> =
        alerts.iter().map(|alert| (alert.state(), alert.generator_url())).collect();
    assert_eq!(
        seen,
        [
            (
                sentinel::sources::AlertState::Unprocessed,
                Some("https://grafana.example/alerting/x")
            ),
            (sentinel::sources::AlertState::Suppressed, Some("http://grafana.local/x")),
            (sentinel::sources::AlertState::Active, None),
            (sentinel::sources::AlertState::Active, None),
        ]
    );
}
