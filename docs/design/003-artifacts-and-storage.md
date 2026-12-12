# Artifacts, Storage Layout, and Retention

Records where fuzzing and mutation-testing outputs live, how long each class is kept, how corpora
are minimized, what the UI presents for a finished run, and how crashes flow back to project
repositories (addresses issue #2; implemented alongside the `artifacts` crate in issue #11).

## 1. Storage Backend

`garimpo` stores raw run artifacts on a local PersistentVolume on `homelab-2` mounted at
`/mnt/data/garimpo` (matching `homelab/apps/elo-fuzz`), while indexing artifact metadata, digests,
acknowledgment state, and parsed run summaries in Postgres (`run_artifacts` and
`runs.summary_json`).

- **Why local PV + Postgres for MVP:**
  - `garimpo` and its runner jobs execute on `homelab-2`, sharing the volume through a single PVC
    (`K8S_JOB_PVC_NAME`, configured on the control plane as `DATA_DIR`).
  - No MinIO or S3 service, bucket credentials, or object-sync lifecycle is required for MVP.
  - LibFuzzer mutates and merges corpora in place over thousands of small files; direct POSIX
    storage avoids downloading and re-uploading whole corpora on every run.
  - Postgres remains the fast query index for run history, coverage trends, surviving mutant diffs,
    and crash triage, so gRPC handlers and features never perform filesystem I/O.
- **Why not git for artifacts:**
  - Corpora and raw logs are binary or high-churn and bloat git history.
  - Automatic pushes to target repositories require write tokens and create noisy commits.

## 2. Directory Layout

Every artifact lives under `<root>/projects/<slug>/`, where `<root>` defaults to
`/mnt/data/garimpo` in production and a local directory in dev. All relative paths are constructed
and validated by `artifacts::layout::Layout` as `RelativePath` values (guaranteed non-empty,
relative, no `.` or `..` segments, no `\`, and no NUL or control characters):

```text
<root>/
  projects/
    <slug>/
      corpus/
        <target>/                                          persistent libFuzzer corpus
      crashes/
        <run_id>/
          <target>-<commit>-<kind>-<sha256>                minimized or raw crash input bytes
      reports/
        <run_id>/
          outcomes.json                                    cargo-mutants JSON report
      logs/
        <run_id>.log                                       captured runner stdout/stderr
```

Crash filenames follow `<target>-<commit>-<kind>-<sha256>` (compatible with
`elo/fuzz/session.sh`), where `<kind>` is one of `panic`, `asan`, `oom`, `timeout`, `leak`,
`slow_unit`, or `crash`, and `<sha256>` is the lowercase hex SHA-256 digest of the crash bytes.
Content-addressing the filename prevents collisions when a run discovers multiple distinct inputs.

## 3. Retention, Pruning, and Corpus Minimization

Each artifact class has a distinct lifecycle enforced by `artifacts::retention::plan_pruning`:

- **Crashes (`crashes/<run_id>/<target>-<commit>-<kind>-<sha256>`):** kept indefinitely until
  acknowledged and deleted by an operator (never auto-pruned while unacknowledged).
- **Corpora (`corpus/<target>/`):** persistent across runs; never deleted by age-based pruning.
- **Mutation reports (`reports/<run_id>/outcomes.json`):** kept for 90 days **or** the latest N
  runs (default 20) per target, whichever preserves more history for trend comparison.
- **Run logs (`logs/<run_id>.log`):** kept for 30 days and capped per run on capture (16 MiB
  default).

- **Storage budget guard:** An optional total-byte budget (`max_total_bytes`) may be configured.
  When remaining storage still exceeds the budget after age expiry, the planner reclaims oldest
  run logs first, then oldest mutation reports beyond the per-target floor
  (`report_min_keep_per_group`).
  Unacknowledged crashes and persistent corpora are never eligible for automated pruning.
- **Execution:** A daily leader-elected `artifact-retention` cron in the root `garimpo` binary
  queries indexed artifacts from Postgres, calls `artifacts::retention::plan_pruning` with the
  transaction timestamp, unlinks the returned `RelativePath`s under `DATA_DIR`, and records their
  removal in Postgres.
- **Corpus minimization:** Each fuzz run seeds from `corpus/<target>/` and writes newly discovered
  inputs into a per-run working directory. Periodically (every N runs or once a corpus exceeds its
  size/entry threshold), a maintenance job runs libFuzzer with `-merge=1` into a clean staging
  directory and atomically swaps it into `corpus/<target>/`, keeping coverage-equivalent minimal
  inputs without unbounded disk growth.

## 4. What the UI Shows for a Finished Run

Every finished run page displays its terminal status (`completed`, `crashed`, `incomplete`,
`preempted`, or `failed`), project and pinned commit link, slot window and duration, and a
streamable/downloadable log view backed by `logs/<run_id>.log`.

- **Fuzzing runs:**
  - Final libFuzzer statistics parsed by `artifacts::libfuzzer`: executions, coverage edges (`cov`),
    features (`ft`), corpus entry count and byte size, throughput (`exec/s`), and peak RSS (`Mb`).
  - Extracted panic, ASAN, LeakSanitizer, timeout, or OOM error summary lines.
  - List of discovered crashes with kind, SHA-256 digest, byte size, acknowledgment toggle
    (`AcknowledgeCrash`), and reproducer panel.
- **Mutation runs:**
  - Summary counts parsed from `outcomes.json` by `artifacts::mutants`: total mutants, `caught`,
    `missed`, `unviable`, and `timeout`.
  - Trend delta against the previous run on the same target (`newly_missed`, `newly_caught`, and
    `still_missed` computed by `artifacts::mutants::diff_reports`).
  - Structured table of surviving (missed) mutants showing file path, start/end line and column,
    function name, replacement diff, and diff path.

## 5. Feedback Loop Back to Project Repositories

For MVP, `garimpo` keeps repository write credentials off the control plane and streamlines manual
triage directly from the run/crash detail view:

- **One-click reproducer command:** `cargo fuzz run <target> <crash-file>` (paired with a direct
  download of the raw crash bytes).
- **Inline payload inspection:** hex and base64 encoding of the crash input (bounded for large
  inputs) alongside its SHA-256 digest.
- **Commit traceability:** direct link to the pinned commit in the project's git forge.
- **Ready-to-copy templates:**
  - A GitHub issue markdown body containing target, commit SHA, crash kind, SHA-256 digest, error
    summary, reproducer command, and base64 payload.
  - A Rust regression-test snippet (`#[test]`) feeding the crash bytes into the target entry point
    so the author can paste it straight into the repository's test suite.
- **Future optional GitHub API integration:** When opt-in per-project GitHub credentials are
  configured later, an outbox handler in the root `garimpo` binary can file a deduplicated issue
  keyed by `<target>-<kind>-<sha256>` or open a draft PR adding the minimized crash input and
  regression test, without changing the PV layout or operator acknowledgment workflow.

## 6. Pure `artifacts` Crate Boundary

All path validation, log/crash parsing, `cargo-mutants` parsing/diffing, and retention planning
live in the pure `artifacts` workspace crate with zero `std::fs`, `std::path`, or `std::process`
usage. This allows `features` and `handlers` to reuse the same types and parsers directly while
keeping all disk and subprocess I/O confined to the root `garimpo` binary and `runner` crate.
