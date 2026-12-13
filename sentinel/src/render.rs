pub const TITLE_MAX_CHARS: usize = 256;
pub const BODY_MAX_CHARS: usize = 60_000;
pub const LABEL_VALUE_SHOWN_MAX_CHARS: usize = 256;
pub const TITLE_PREFIX: &str = "[sentinel]";

const HEX_DIGITS: &[u8; 16] = b"0123456789ABCDEF";
const TRUNCATED: &str = "\n\n_(evidence truncated)_\n\n";

const _: () = assert!(BODY_MAX_CHARS < 65_536);

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct IssueDraft {
    pub title: String,
    pub body: String,
    pub labels: Vec<String>,
}

#[derive(Debug, Clone, Copy)]
pub struct Context<'c> {
    pub grafana_url: Option<&'c crate::config::GrafanaUrl>,
    pub evidence: crate::config::EvidencePolicy,
    pub now: time::OffsetDateTime,
}

#[must_use]
pub fn issue(
    finding: &crate::finding::Finding,
    route: crate::config::ResolvedRoute<'_>,
    context: Context<'_>,
) -> IssueDraft {
    let marker = crate::ledger::marker(finding.fingerprint, &finding.probe);
    let mut body = String::new();
    body.push_str(&facts(finding, context.now));
    body.push_str("\n#### What Sentinel saw\n\n");
    body.push_str(&evidence(finding, context));
    body.push_str(&links(finding, context));
    if let Some(runbook) = &finding.runbook {
        body.push_str("\n#### Runbook\n\n");
        body.push_str(&fenced(runbook, "text"));
    }
    body.push_str(
        "\n#### Teaching Sentinel\n\n- Fixed it? Close this issue as **completed**. If it comes \
         back, Sentinel reopens it as a regression.\n- Not worth tracking? Close it as **not \
         planned**. Sentinel mutes this finding until someone reopens the issue.\n",
    );
    body.push_str(&footer(finding));
    IssueDraft {
        title: title(finding),
        body: finish(body, &marker),
        labels: labels(finding, route),
    }
}

#[must_use]
pub fn recurrence_comment(finding: &crate::finding::Finding, context: Context<'_>) -> String {
    let mut body = format!("**Still happening** as of {}.\n\n", when(context.now));
    body.push_str(&evidence(finding, context));
    body.push_str(&links(finding, context));
    body.push_str(&footer(finding));
    finish(body, "")
}

#[must_use]
pub fn regression_comment(finding: &crate::finding::Finding, context: Context<'_>) -> String {
    let mut body = format!(
        "**Regressed.** This was closed as completed, and Sentinel saw it again at {}. \
         Reopening.\n\n",
        when(context.now)
    );
    body.push_str(&evidence(finding, context));
    body.push_str(&links(finding, context));
    body.push_str(&footer(finding));
    finish(body, "")
}

#[must_use]
pub fn title(finding: &crate::finding::Finding) -> String {
    let subject = finding.subject.as_str();
    let text = if subject == crate::finding::UNKNOWN_SUBJECT
        || finding.title.starts_with(subject)
        || finding.title.eq_ignore_ascii_case(subject)
    {
        format!("{TITLE_PREFIX} {}", finding.title)
    } else {
        format!("{TITLE_PREFIX} {subject}: {}", finding.title)
    };
    crate::finding::one_line(&text, TITLE_MAX_CHARS)
}

#[must_use]
pub fn labels(
    finding: &crate::finding::Finding,
    route: crate::config::ResolvedRoute<'_>,
) -> Vec<String> {
    let mut labels = vec![
        crate::ledger::LABEL.to_owned(),
        format!("{}:{}", crate::ledger::LABEL, finding.severity),
        format!("{}:{}", crate::ledger::LABEL, finding.kind),
    ];
    for label in route.labels {
        if !labels.iter().any(|existing| existing == label.as_str()) {
            labels.push(label.as_str().to_owned());
        }
    }
    labels
}

fn facts(finding: &crate::finding::Finding, now: time::OffsetDateTime) -> String {
    format!(
        "| | |\n| --- | --- |\n| **Subject** | {} |\n| **Severity** | {} |\n| **Probe** | {} \
         ({}) |\n| **Seen** | {} |\n",
        code(finding.subject.as_str()),
        finding.severity,
        code(finding.probe.as_str()),
        finding.kind,
        when(now),
    )
}

fn footer(finding: &crate::finding::Finding) -> String {
    format!(
        "\n<sub>Filed by garimpo sentinel. Fingerprint {}.</sub>\n",
        code(&finding.fingerprint.to_string())
    )
}

fn finish(body: String, marker: &str) -> String {
    let reserved = marker.chars().count() + TRUNCATED.chars().count() + 2;
    let limit = BODY_MAX_CHARS - reserved;
    let mut out = if body.chars().count() > limit {
        let mut cut: String = body.chars().take(limit).collect();
        cut.push_str(TRUNCATED);
        cut
    } else {
        body
    };
    if !marker.is_empty() {
        out.push('\n');
        out.push_str(marker);
        out.push('\n');
    }
    assert!(out.chars().count() <= BODY_MAX_CHARS);
    out
}

fn evidence(finding: &crate::finding::Finding, context: Context<'_>) -> String {
    match &finding.evidence {
        crate::finding::Evidence::Metric(metric) => metric_evidence(metric),
        crate::finding::Evidence::Logs(logs) => log_evidence(logs, context.evidence),
        crate::finding::Evidence::Alert(alert) => alert_evidence(alert, context.now),
    }
}

fn metric_evidence(metric: &crate::finding::MetricEvidence) -> String {
    let mut out = format!(
        "The value {} breached {} {} for this query:\n\n",
        code(&crate::config::format_value(metric.value)),
        metric.comparison.as_str(),
        code(&crate::config::format_value(metric.threshold)),
    );
    out.push_str(&fenced(&metric.query, "promql"));
    out.push_str(&label_list(&metric.labels));
    out
}

fn log_evidence(
    logs: &crate::finding::LogEvidence,
    policy: crate::config::EvidencePolicy,
) -> String {
    let verdict = match logs.verdict {
        crate::finding::LogVerdict::New => "none in".to_owned(),
        crate::finding::LogVerdict::Spike => {
            format!("{} in", crate::config::format_value(logs.baseline))
        },
    };
    let mut out = format!(
        "{} error lines in the last {} minutes ({verdict} the same window {} hours earlier).\n\n",
        crate::config::format_value(logs.current),
        logs.window_minutes,
        logs.baseline_offset_hours,
    );
    if logs.templates.is_empty() {
        out.push_str("No lines could be sampled.\n");
        return out;
    }
    out.push_str("Top error patterns, from the ");
    out.push_str(&logs.sampled.to_string());
    out.push_str(" most recent lines (numbers, IDs and hashes masked):\n\n");
    let width = logs.templates.iter().map(|entry| entry.count.to_string().len()).max().unwrap_or(1);
    let table: Vec<String> = logs
        .templates
        .iter()
        .map(|entry| format!("{:>width$}x  {}", entry.count, entry.template))
        .collect();
    out.push_str(&fenced(&table.join("\n"), "text"));
    if policy == crate::config::EvidencePolicy::Raw {
        let examples: Vec<&str> = logs
            .templates
            .iter()
            .map(crate::template::TemplateCount::example)
            .filter(|example| !example.is_empty())
            .collect();
        if !examples.is_empty() {
            out.push_str("\nOne line of each pattern, as logged:\n\n");
            out.push_str(&fenced(&examples.join("\n"), "text"));
        }
    }
    out.push_str("\nLines query:\n\n");
    out.push_str(&fenced(&logs.lines_query, "logql"));
    out
}

fn alert_evidence(alert: &crate::finding::AlertEvidence, now: time::OffsetDateTime) -> String {
    let mut out = format!(
        "Grafana alert {} has been firing since {} ({}).\n\n",
        code(&alert.alertname),
        when(alert.starts_at),
        span(now - alert.starts_at),
    );
    if let Some(summary) = &alert.summary {
        out.push_str("> ");
        out.push_str(&escape(&crate::finding::one_line(summary, 1_024)));
        out.push_str("\n\n");
    }
    if let Some(description) = &alert.description {
        out.push_str(&fenced(description, "text"));
    }
    out.push_str(&label_list(&alert.labels));
    out
}

fn label_list(labels: &[(String, String)]) -> String {
    if labels.is_empty() {
        return String::new();
    }
    let lines: Vec<String> = labels
        .iter()
        .map(|(key, value)| {
            let shown = crate::finding::one_line(value, LABEL_VALUE_SHOWN_MAX_CHARS);
            format!("- {} = {}", code(key), code(&shown))
        })
        .collect();
    format!("\nLabels:\n\n{}\n", lines.join("\n"))
}

fn links(finding: &crate::finding::Finding, context: Context<'_>) -> String {
    let from = context.now - time::Duration::HOUR * 6;
    let mut lines: Vec<String> = Vec::new();
    if let Some(grafana) = context.grafana_url {
        match &finding.evidence {
            crate::finding::Evidence::Metric(metric) => lines.push(format!(
                "- [Open the query in Grafana Explore]({})",
                explore_url(grafana, &metric.datasource_uid, &metric.query, from, context.now)
            )),
            crate::finding::Evidence::Logs(logs) => {
                lines.push(format!(
                    "- [Open the error lines in Grafana Explore]({})",
                    explore_url(
                        grafana,
                        &logs.datasource_uid,
                        &logs.lines_query,
                        from,
                        context.now
                    )
                ));
                lines.push(format!(
                    "- [Open the error volume in Grafana Explore]({})",
                    explore_url(
                        grafana,
                        &logs.datasource_uid,
                        &logs.volume_query,
                        from,
                        context.now
                    )
                ));
            },
            crate::finding::Evidence::Alert(_) => {},
        }
    }
    if let crate::finding::Evidence::Alert(alert) = &finding.evidence
        && let Some(url) = &alert.generator_url
        && is_safe_url(url)
    {
        lines.push(format!("- [Open the alert rule in Grafana]({url})"));
    }
    if lines.is_empty() {
        return String::new();
    }
    format!("\n#### Look closer\n\n{}\n", lines.join("\n"))
}

fn is_safe_url(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://"))
        && url.len() <= crate::config::URL_MAX_LEN * 4
        && !url.chars().any(|character| {
            character.is_whitespace() || character.is_control() || "()<>\"'`".contains(character)
        })
}

#[must_use]
pub fn explore_url(
    grafana: &crate::config::GrafanaUrl,
    datasource_uid: &str,
    expr: &str,
    from: time::OffsetDateTime,
    to: time::OffsetDateTime,
) -> String {
    let millis = |at: time::OffsetDateTime| (at.unix_timestamp_nanos() / 1_000_000).to_string();
    let panes = serde_json::json!({
        "sentinel": {
            "datasource": datasource_uid,
            "queries": [{
                "refId": "A",
                "expr": expr,
                "datasource": { "uid": datasource_uid },
            }],
            "range": { "from": millis(from), "to": millis(to) },
        }
    });
    format!(
        "{}/explore?schemaVersion=1&orgId=1&panes={}",
        grafana.as_str(),
        percent_encode(&panes.to_string())
    )
}

#[must_use]
pub fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(char::from(HEX_DIGITS[usize::from(byte >> 4)]));
            out.push(char::from(HEX_DIGITS[usize::from(byte & 0x0f)]));
        }
    }
    out
}

#[must_use]
pub fn code(text: &str) -> String {
    let flat = crate::finding::one_line(text, crate::finding::EVIDENCE_TEXT_MAX_CHARS);
    let fence = "`".repeat(longest_backtick_run(&flat) + 1);
    let pad =
        if flat.starts_with('`') || flat.ends_with('`') || flat.is_empty() { " " } else { "" };
    format!("{fence}{pad}{flat}{pad}{fence}")
}

#[must_use]
pub fn fenced(text: &str, language: &str) -> String {
    let body = crate::finding::bounded_text(text, crate::finding::EVIDENCE_TEXT_MAX_CHARS * 8);
    let fence = "`".repeat((longest_backtick_run(&body) + 1).max(3));
    format!("{fence}{language}\n{}\n{fence}\n", body.trim_end_matches('\n'))
}

fn longest_backtick_run(text: &str) -> usize {
    let mut longest = 0_usize;
    let mut current = 0_usize;
    for character in text.chars() {
        if character == '`' {
            current += 1;
            longest = longest.max(current);
        } else {
            current = 0;
        }
    }
    longest
}

#[must_use]
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for character in text.chars() {
        if "\\`*_{}[]()<>#+-.!|@~&:".contains(character) {
            out.push('\\');
        }
        out.push(character);
    }
    out
}

#[must_use]
pub fn when(at: time::OffsetDateTime) -> String {
    let utc = at.to_offset(time::UtcOffset::UTC);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02} UTC",
        utc.year(),
        u8::from(utc.month()),
        utc.day(),
        utc.hour(),
        utc.minute()
    )
}

#[must_use]
pub fn span(duration: time::Duration) -> String {
    let minutes = duration.whole_minutes().max(0);
    let (days, hours, rest) = (minutes / (24 * 60), (minutes / 60) % 24, minutes % 60);
    match (days, hours) {
        (0, 0) => format!("{rest} min"),
        (0, _) => format!("{hours} h {rest} min"),
        _ => format!("{days} d {hours} h"),
    }
}
