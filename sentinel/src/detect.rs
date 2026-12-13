pub const FINDINGS_PER_PROBE_MAX: usize = 100;

const NO_LABEL: &str = "";

#[derive(Debug, Clone, PartialEq)]
pub struct LogFlag {
    pub(crate) subject: crate::finding::Subject,
    pub(crate) label_value: String,
    pub(crate) current: f64,
    pub(crate) baseline: f64,
    pub(crate) verdict: crate::finding::LogVerdict,
}

impl LogFlag {
    #[must_use]
    pub const fn subject(&self) -> &crate::finding::Subject {
        &self.subject
    }

    #[must_use]
    pub fn label_value(&self) -> &str {
        &self.label_value
    }

    #[must_use]
    pub const fn current(&self) -> f64 {
        self.current
    }

    #[must_use]
    pub const fn baseline(&self) -> f64 {
        self.baseline
    }

    #[must_use]
    pub const fn verdict(&self) -> crate::finding::LogVerdict {
        self.verdict
    }
}

fn identity(
    labels: &std::collections::BTreeMap<String, String>,
    names: &[crate::config::LabelName],
) -> Vec<(String, String)> {
    names
        .iter()
        .map(|name| {
            let value = labels.get(name.as_str()).map_or(NO_LABEL, String::as_str);
            (name.as_str().to_owned(), value.to_owned())
        })
        .collect()
}

fn evidence_labels(labels: &std::collections::BTreeMap<String, String>) -> Vec<(String, String)> {
    labels
        .iter()
        .filter(|(key, _)| !key.starts_with("__"))
        .take(crate::finding::EVIDENCE_LABELS_MAX)
        .map(|(key, value)| {
            (
                crate::finding::one_line(key, crate::finding::SUBJECT_MAX_CHARS),
                crate::finding::one_line(value, crate::finding::EVIDENCE_TEXT_MAX_CHARS),
            )
        })
        .collect()
}

fn keep_unique(findings: &mut Vec<crate::finding::Finding>) {
    let mut seen: std::collections::BTreeSet<crate::fingerprint::Fingerprint> =
        std::collections::BTreeSet::new();
    findings.retain(|finding| seen.insert(finding.fingerprint));
    findings.truncate(FINDINGS_PER_PROBE_MAX);
}

#[must_use]
pub fn metric(
    probe: &crate::config::MetricProbe,
    samples: &[crate::sources::Sample],
) -> Vec<crate::finding::Finding> {
    let mut findings = Vec::new();
    for sample in samples {
        if !probe.comparison.breaches(sample.value, probe.threshold) {
            continue;
        }
        let subject =
            crate::finding::Subject::from_label(sample.label(probe.subject_label.as_str()));
        let identity = identity(&sample.labels, &probe.identity_labels);
        let fingerprint = crate::fingerprint::Fingerprint::of(
            crate::finding::ProbeKind::Metric,
            &probe.name,
            &subject,
            &identity,
        );
        let title = probe.title.render(sample.value, &subject, &sample.labels);
        findings.push(crate::finding::Finding {
            fingerprint,
            probe: probe.name.clone(),
            kind: crate::finding::ProbeKind::Metric,
            subject,
            severity: probe.severity,
            title,
            runbook: probe.runbook.clone(),
            evidence: crate::finding::Evidence::Metric(crate::finding::MetricEvidence {
                datasource_uid: probe.datasource_uid.as_str().to_owned(),
                query: probe.promql.as_str().to_owned(),
                value: sample.value,
                comparison: probe.comparison,
                threshold: probe.threshold,
                labels: evidence_labels(&sample.labels),
            }),
        });
        if findings.len() >= FINDINGS_PER_PROBE_MAX * 2 {
            break;
        }
    }
    keep_unique(&mut findings);
    findings
}

fn level_filter(probe: &crate::config::LogProbe) -> String {
    let levels: Vec<&str> = probe.levels.iter().map(crate::config::LogLevel::as_str).collect();
    format!("| detected_level=~\"{}\"", levels.join("|"))
}

#[must_use]
pub fn log_volume_query(probe: &crate::config::LogProbe, baseline: bool) -> String {
    let offset =
        if baseline { format!(" offset {}h", probe.baseline_offset_hours) } else { String::new() };
    format!(
        "sum by ({}) (count_over_time({} {} [{}m]{offset}))",
        probe.subject_label.as_str(),
        probe.selector.as_str(),
        level_filter(probe),
        probe.window_minutes,
    )
}

#[must_use]
pub fn log_lines_query(probe: &crate::config::LogProbe, label_value: &str) -> String {
    format!(
        "{} {}",
        probe.selector.with_label(&probe.subject_label, label_value),
        level_filter(probe)
    )
}

#[must_use]
pub fn log_flags(
    probe: &crate::config::LogProbe,
    current: &[crate::sources::Sample],
    baseline: &[crate::sources::Sample],
) -> Vec<LogFlag> {
    let label = probe.subject_label.as_str();
    let mut before: std::collections::BTreeMap<&str, f64> = std::collections::BTreeMap::new();
    for sample in baseline {
        if !sample.value.is_finite() {
            continue;
        }
        let key = sample.label(label).unwrap_or(NO_LABEL);
        *before.entry(key).or_insert(0.0) += sample.value;
    }
    let mut now: std::collections::BTreeMap<&str, f64> = std::collections::BTreeMap::new();
    for sample in current {
        if !sample.value.is_finite() {
            continue;
        }
        let key = sample.label(label).unwrap_or(NO_LABEL);
        *now.entry(key).or_insert(0.0) += sample.value;
    }
    let min_count = f64::from(probe.min_count);
    let mut flags = Vec::new();
    for (label_value, count) in now {
        if count < min_count {
            continue;
        }
        let earlier = before.get(label_value).copied().unwrap_or(0.0);
        let verdict = if earlier <= 0.0 {
            crate::finding::LogVerdict::New
        } else if count >= probe.spike_ratio * earlier {
            crate::finding::LogVerdict::Spike
        } else {
            continue;
        };
        flags.push(LogFlag {
            subject: crate::finding::Subject::from_label(Some(label_value)),
            label_value: label_value.to_owned(),
            current: count,
            baseline: earlier,
            verdict,
        });
        if flags.len() >= FINDINGS_PER_PROBE_MAX {
            break;
        }
    }
    flags
}

#[must_use]
pub fn log_finding(
    probe: &crate::config::LogProbe,
    flag: &LogFlag,
    lines: &[crate::sources::LogLine],
) -> crate::finding::Finding {
    let sample_lines = usize::try_from(probe.sample_lines).unwrap_or(usize::MAX);
    let top = usize::try_from(probe.templates).unwrap_or(usize::MAX);
    let sampled: Vec<&str> =
        lines.iter().take(sample_lines).map(crate::sources::LogLine::line).collect();
    let templates = crate::template::cluster(sampled.iter().copied(), top);
    let fingerprint = crate::fingerprint::Fingerprint::of(
        crate::finding::ProbeKind::Logs,
        &probe.name,
        &flag.subject,
        &[],
    );
    let what = match flag.verdict {
        crate::finding::LogVerdict::New => "started logging errors".to_owned(),
        crate::finding::LogVerdict::Spike => format!(
            "error logs up {}x",
            crate::config::format_value((flag.current / flag.baseline).floor())
        ),
    };
    let title = match templates.first() {
        Some(first) => format!("{what}: {}", first.template),
        None => what,
    };
    crate::finding::Finding {
        fingerprint,
        probe: probe.name.clone(),
        kind: crate::finding::ProbeKind::Logs,
        subject: flag.subject.clone(),
        severity: probe.severity,
        title: crate::finding::one_line(&title, crate::finding::TITLE_MAX_CHARS),
        runbook: probe.runbook.clone(),
        evidence: crate::finding::Evidence::Logs(crate::finding::LogEvidence {
            datasource_uid: probe.datasource_uid.as_str().to_owned(),
            volume_query: log_volume_query(probe, false),
            lines_query: log_lines_query(probe, &flag.label_value),
            window_minutes: probe.window_minutes,
            baseline_offset_hours: probe.baseline_offset_hours,
            current: flag.current,
            baseline: flag.baseline,
            verdict: flag.verdict,
            sampled: sampled.len(),
            templates,
        }),
    }
}

#[must_use]
pub fn alerts(
    probe: &crate::config::AlertProbe,
    alerts: &[crate::sources::Alert],
    now: time::OffsetDateTime,
) -> Vec<crate::finding::Finding> {
    let min_active = time::Duration::minutes(i64::from(probe.min_active_minutes));
    let mut findings = Vec::new();
    for alert in alerts {
        if alert.state != crate::sources::AlertState::Active {
            continue;
        }
        let matches = probe
            .matchers
            .iter()
            .all(|(name, value)| alert.labels.get(name.as_str()) == Some(value));
        if !matches || now - alert.starts_at < min_active {
            continue;
        }
        let subject_value = probe
            .subject_labels
            .iter()
            .find_map(|name| alert.labels.get(name.as_str()).filter(|value| !value.is_empty()));
        let subject = crate::finding::Subject::from_label(subject_value.map(String::as_str));
        let alertname = alert.labels.get("alertname").map_or("unnamed alert", String::as_str);
        let severity = alert
            .labels
            .get("severity")
            .and_then(|value| crate::finding::Severity::from_label(value))
            .unwrap_or(probe.default_severity);
        let identity = identity(&alert.labels, &probe.identity_labels);
        let fingerprint = crate::fingerprint::Fingerprint::of(
            crate::finding::ProbeKind::Alert,
            &probe.name,
            &subject,
            &identity,
        );
        let runbook = alert
            .annotations
            .get("runbook")
            .or_else(|| alert.annotations.get("runbook_url"))
            .map(|text| crate::finding::bounded_text(text, crate::config::RUNBOOK_MAX_CHARS));
        findings.push(crate::finding::Finding {
            fingerprint,
            probe: probe.name.clone(),
            kind: crate::finding::ProbeKind::Alert,
            subject,
            severity,
            title: crate::finding::one_line(alertname, crate::finding::TITLE_MAX_CHARS),
            runbook,
            evidence: crate::finding::Evidence::Alert(crate::finding::AlertEvidence {
                alertname: crate::finding::one_line(alertname, crate::finding::TITLE_MAX_CHARS),
                labels: evidence_labels(&alert.labels),
                summary: alert.annotations.get("summary").cloned(),
                description: alert.annotations.get("description").cloned(),
                generator_url: alert.generator_url.clone(),
                starts_at: alert.starts_at,
            }),
        });
        if findings.len() >= FINDINGS_PER_PROBE_MAX * 2 {
            break;
        }
    }
    findings.sort_by_key(|finding| std::cmp::Reverse(finding.severity));
    keep_unique(&mut findings);
    findings
}
