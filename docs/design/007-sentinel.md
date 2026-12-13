# Sentinel: Watch the Homelab, File the Work

Records how `garimpo` keeps an eye on the systems it shares the homelab with, and how it turns
what it sees into GitHub issues (and, later, pull requests). The pure rules live in the `sentinel`
crate; the calls to Grafana and GitHub live in the root `garimpo` crate.

`garimpo` already finds bugs on purpose (fuzzing, mutation testing). Sentinel finds them by
accident: a metric crossing a line, a service that starts logging errors, a Grafana alert that
keeps firing. Both end the same way: a tracked, deduplicated, actionable issue in the right repo.

## 1. The Loop

```text
 observe ──▶ detect ──▶ triage ──▶ act ──▶ learn
 Grafana     findings   plan       GitHub   humans close issues;
 (Mimir,     with a     against    issues,  "not planned" mutes,
 Loki,       stable     the        comments, "completed" + recurrence
 alerts)     print      ledger     reopens   reopens as a regression
```

1. **Observe.** Each sweep asks Grafana a fixed set of configured questions (**probes**).
2. **Detect.** Pure rules turn the answers into **findings**, each with a stable **fingerprint**.
3. **Triage.** A pure planner compares the findings with the **ledger** (what is already tracked)
   under a **policy** (mutes, severity floor, budgets) and emits a **plan** of actions.
4. **Act.** The plan is printed (dry run, the default) or carried out against GitHub (`--act`).
5. **Learn.** Humans answer through GitHub itself. How an issue is closed changes what Sentinel
   does next time, so the loop tunes itself without a second UI.

## 2. Observe: Probes

Sentinel talks to exactly one system, **Grafana**, with one URL and one read-only service-account
token. Mimir and Loki are reached through Grafana's datasource proxy
(`/api/datasources/proxy/uid/<uid>/...`) and alert state through Grafana's Alertmanager API, so
adding a datasource never adds a credential.

| Probe kind | Question asked | Grafana API |
| --- | --- | --- |
| `metric` | Which series of this PromQL breach a threshold right now? | `api/v1/query` (instant) |
| `logs` | Which services log more errors than their own baseline? | Loki `query` + `query_range` |
| `alerts` | Which Grafana alerts fire, unsilenced? | `alertmanager/grafana/api/v2/alerts` |

### Metric Probes

A metric probe is a PromQL expression, a comparison (`>`, `>=`, `<`, `<=`) and a threshold. Every
returned series that breaches is one signal. `identity_labels` name the labels that tell two
series apart (and enter the fingerprint); `subject_label` names the label that routes it.

Sentinel is stateless between sweeps, so **duration lives in the query**: write
`min_over_time(x[30m]) > 0.9`, not "`x > 0.9` for 30 minutes".

### Log Probes

A log probe watches a Loki stream selector (e.g. `{namespace="default"}`) for lines whose
`detected_level` is one of `levels` (default `error`, `critical`, `fatal`), per `subject_label`
(default `service_name`):

1. **Volume.** One metric query counts error lines per subject over `window`; a second counts them
   over the same window `baseline_offset` earlier.
2. **Verdict.** A subject is flagged when `current >= min_count` and either it had no errors in the
   baseline (**new**) or `current >= spike_ratio * baseline` (**spike**).
3. **Evidence.** For each flagged subject Sentinel reads up to `sample_lines` recent error lines
   and **templates** them: strip ANSI escapes and leading timestamps, then mask numbers (so IP
   addresses, ports and durations too), hex, UUIDs and long random identifiers, so
   `latency=171521 ms` and `latency=30001 ms` become one template `latency=<num> ms`. Quoted text
   is kept: in most logs it *is* the error message. The issue shows the top templates
   with counts; it never needs the raw lines.

The fingerprint of a log finding is `(probe, subject)`, not the template: a service that changes
which error dominates is the same open problem, and a stable fingerprint is what keeps Sentinel
from filing the same incident twice.

### Alert Probes

An alert probe lists Grafana-managed alerts that are active, not silenced and not inhibited,
optionally filtered by label matchers and by `min_active_minutes` (how long the alert has been
firing, from `startsAt`). Grafana already did the detection; Sentinel only adds the tracking.
The fingerprint is `(probe, alertname, identity labels)`.

## 3. Detect: Findings and Fingerprints

A **finding** is one problem in one subject:

| Field | Meaning |
| --- | --- |
| `fingerprint` | 16 hex chars of SHA-256 over a versioned canonical identity (below). |
| `probe` / `kind` | The probe that saw it, and its kind. |
| `subject` | The service (or other routing label value) it belongs to. |
| `severity` | `info`, `warning` or `critical`. |
| `title` | One line, no markup, at most 120 chars. |
| `evidence` | Bounded facts: values, label sets, log templates with counts, Grafana links. |

The canonical identity is `sentinel/v1 \0 kind \0 probe \0 subject \0 k1=v1 \0 k2=v2 ...` with
identity labels sorted by key. Values, counts and timestamps never enter it. Changing the scheme
means bumping `v1`, which is visible in every marker (§5).

## 4. Triage: Plan Against the Ledger

The **ledger** is the set of issues Sentinel already opened. In v1 the ledger *is GitHub*: every
issue Sentinel opens carries the `sentinel` label and a hidden marker in its body (§5), so one
listing of `label:sentinel` issues per routed repo rebuilds it. No database is needed, a sweep can
run from a laptop or a CronJob, and an operator can always see the whole state.

For each finding the planner picks one action from the best ledger entry for its fingerprint
(an open issue first, else the newest):

- **Nothing tracked:** `Open` an issue, if the policy allows (below).
- **Open issue, last updated `>= recurrence_after` ago:** `Comment` "still happening" with fresh
  evidence. The issue's `updated_at` stands for "last touched", so a lively human discussion also
  keeps Sentinel quiet.
- **Open issue, updated recently:** `Keep` (nothing to do).
- **Closed as completed:** `Reopen` with a "regressed" comment: it was fixed, and it is back.
- **Closed as not planned (or duplicate):** `Muted`. A human said no; reopening the issue by hand
  unmutes it.

Before any `Open`, `Comment` or `Reopen`, the policy is applied in this order, and everything it
holds back is still reported in the sweep summary with its reason:

1. **Mutes** from config (`[[mute]]` by fingerprint, or by probe and subject).
2. **Severity floor** (`min_severity`, default `warning`).
3. **Budgets**, the guard against a 3 a.m. issue storm:
   - `max_opened_per_sweep` (default 3) and `max_opened_per_day` (default 10, counted from the
     ledger's `created_at` over the last 24 hours across every routed repo);
   - `max_comments_per_sweep` (default 5).

   Findings compete for budget by severity (critical first), then by fingerprint, so a sweep is
   deterministic for a given input.

The planner is a pure function `plan(findings, ledger, policy, now) -> Plan` with no I/O and an
explicit `now`.

## 5. Act: Issues

**Routing.** `[[route]]` entries are tried in order; the first whose `subjects` patterns match
(`*` wildcards) picks the repository and extra labels. `default_repo` catches the rest. Each route
also sets its **evidence policy**: `templates` (default) or `raw`. A public repository must never
receive raw log lines; with `templates` only masked templates leave the homelab.

**Issue shape.**

- **Title:** `[sentinel] <subject>: <title>`, at most 256 chars.
- **Labels:** `sentinel`, `sentinel:<severity>`, `sentinel:<kind>`, plus the route's labels.
- **Body:** what was seen, the evidence (log templates inside fenced code blocks whose fence is
  longer than any backtick run they contain, so nothing in a log line renders as markup,
  @-mentions someone, or links an issue), Grafana Explore links, the probe's runbook, and a short
  "what next" telling the reader how closing the issue teaches Sentinel.
- **Marker:** the last line of the body is
  `<!-- garimpo-sentinel:v1 fingerprint=<16 hex> probe=<name> -->`. Only issues carrying both the
  `sentinel` label and a well-formed marker are ledger entries; a marker in a body that GitHub
  reports as authored by another account is ignored.

Bodies are capped below GitHub's 65,536-character limit with evidence truncated first.

**Dry run is the default.** `garimpo sentinel sweep` prints the plan, the rendered titles and
bodies, and every held finding with its reason. `garimpo sentinel sweep --act` carries it out.

## 6. Learn: How Closing an Issue Teaches Sentinel

- **Close as "not planned"** → that fingerprint is muted until someone reopens the issue.
- **Close as "completed"** → if the finding comes back, Sentinel reopens it as a regression,
  so a fix that did not hold is never silently re-filed as new.
- **Edit labels or title freely** → only the marker identifies the issue.
- **Tune the probe** → `garimpo.toml`-style review: `sentinel.toml` is plain text in git.

## 7. Phasing

**v1 (this note):** pure `sentinel` crate; Grafana and GitHub clients and the
`garimpo sentinel sweep [--act]` command in the root crate; a homelab CronJob running it with a
`sentinel.toml` ConfigMap and two Secrets (Grafana token, GitHub token).

**v2:**

- **Postgres ledger and in-process cron.** Findings, sightings (`last_seen`, consecutive absent
  sweeps) and actions in Postgres; the sweep becomes a `garimpo::cron::Cron` and each GitHub write
  an outbox `Outside` message, so a crash mid-sweep never half-files an issue. With `last_seen`
  Sentinel can comment "quiet for 24 h" and offer to close.
- **Sentinel UI.** A findings inbox in the SvelteKit app: every held finding with a ▶ button that
  files it now (spending budget on purpose), mute, and "sweep now".
- **Grafana webhook push.** A Grafana contact point posting to `garimpo` (HMAC-verified, like
  GitHub webhooks in `project_config`) so alerts become findings within seconds, not at the next
  sweep.
- **Test signals.** Fuzz crashes (deduplicated by crash signature, rendered by
  `artifacts::report`), surviving mutants per function, and repeatedly failing runs become
  findings through the same planner, ledger and budgets.

**v3: closing the loop with an agent.** A finding (or a labelled issue) can dispatch an **agent
run**: a new run kind executed by the existing hardened runner Jobs, which checks out the routed
repository at its default branch, works the issue with a coding agent, runs the project's own
checks, and opens a **draft** pull request that links the issue. Guard rails: one agent run per
fingerprint at a time, a per-day budget like issues, a GitHub App token scoped to `contents` and
`pull_requests` on the one repository, network egress limited to GitHub and the package caches,
and never a merge: a human reviews every pull request.

## 8. `sentinel.toml` Reference

All tables deny unknown fields; `sentinel::config::parse(&str)` collects every validation error in
one pass, as `project_config` does.

```toml
[sentinel]
default_repo = "lorenzolfm/homelab"      # owner/name
grafana_url = "https://grafana.example"  # links in issues point here
min_severity = "warning"
max_opened_per_sweep = 3
max_opened_per_day = 10
max_comments_per_sweep = 5
recurrence_after_hours = 24

[[route]]
subjects = ["elo", "elo-*"]
repo = "lorenzolfm/elo"
labels = ["ops"]
evidence = "templates"                   # or "raw" (private repos only)

[[metric_probe]]
name = "pod-restarts"
datasource_uid = "mimir"
promql = 'sum by (namespace, pod) (increase(kube_pod_container_status_restarts_total[1h]))'
op = ">="
threshold = 3
identity_labels = ["namespace", "pod"]
subject_label = "pod"
severity = "warning"
title = "restarted {value} times in the last hour"
runbook = "kubectl describe pod; kubectl logs --previous"

[[log_probe]]
name = "error-logs"
datasource_uid = "loki"
selector = '{namespace="default"}'
window_minutes = 60
baseline_offset_hours = 24
min_count = 20
spike_ratio = 4.0
sample_lines = 200
severity = "warning"

[[alert_probe]]
name = "grafana-alerts"
min_active_minutes = 30
identity_labels = ["alertname"]

[[mute]]
probe = "error-logs"
subject = "litd"
reason = "litd logs errors by design; tracked upstream"
```
