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
