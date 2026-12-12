fn runner() -> proptest::test_runner::TestRunner {
    proptest::test_runner::TestRunner::new(proptest::test_runner::Config {
        failure_persistence: None,
        ..proptest::test_runner::Config::default()
    })
}

fn timestamp(
    year: i32,
    month: time::Month,
    day: u8,
    hour: u8,
) -> Result<time::OffsetDateTime, time::error::ComponentRange> {
    let date = time::Date::from_calendar_date(year, month, day)?;
    Ok(date.with_hms(hour, 0, 0)?.assume_utc())
}

#[test]
fn layout_builds_canonical_paths_and_hashes_crash_bytes() {
    let layout = artifacts::layout::Layout::for_project("elo").unwrap();

    assert_eq!(layout.project_slug(), "elo");
    assert_eq!(layout.project_dir().as_str(), "projects/elo");
    assert_eq!(layout.corpus_dir("parse_pgn").unwrap().as_str(), "projects/elo/corpus/parse_pgn");
    assert_eq!(layout.crashes_dir("run-001").unwrap().as_str(), "projects/elo/crashes/run-001");
    assert_eq!(
        layout.mutation_report("run-002").unwrap().as_str(),
        "projects/elo/reports/run-002/outcomes.json"
    );
    assert_eq!(layout.run_log("run-002").unwrap().as_str(), "projects/elo/logs/run-002.log");

    let empty_digest = artifacts::layout::Sha256Hex::digest(b"");
    assert_eq!(
        empty_digest.as_str(),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    let abc_digest = artifacts::layout::Sha256Hex::digest(b"abc");
    assert_eq!(
        abc_digest.as_str(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );

    let crash_path = layout
        .crash_artifact_for_bytes(
            "run-001",
            "parse-pgn",
            "A1B2C3D",
            artifacts::libfuzzer::CrashKind::Panic,
            b"abc",
        )
        .unwrap();
    assert_eq!(
        crash_path.as_str(),
        "projects/elo/crashes/run-001/\
         parse-pgn-a1b2c3d-panic-ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );

    let parsed = artifacts::libfuzzer::parse_crash_name(crash_path.file_name()).unwrap();
    assert_eq!(parsed.target, "parse-pgn");
    assert_eq!(parsed.commit, "a1b2c3d");
    assert_eq!(parsed.kind, artifacts::libfuzzer::CrashKind::Panic);
    assert_eq!(parsed.hash, abc_digest.as_str());
    assert_eq!(parsed.format_file_name(), crash_path.file_name());
}

#[test]
fn relative_path_and_layout_reject_traversal_and_unsafe_inputs() {
    let invalid_paths = [
        ("", artifacts::layout::PathError::Empty),
        ("/", artifacts::layout::PathError::Absolute),
        ("/etc/passwd", artifacts::layout::PathError::Absolute),
        ("projects/elo/", artifacts::layout::PathError::TrailingSlash),
        ("projects//elo", artifacts::layout::PathError::EmptySegment),
        (".", artifacts::layout::PathError::TraversalSegment),
        ("..", artifacts::layout::PathError::TraversalSegment),
        ("../secret", artifacts::layout::PathError::TraversalSegment),
        ("projects/../secret", artifacts::layout::PathError::TraversalSegment),
        ("projects/./elo", artifacts::layout::PathError::TraversalSegment),
        ("projects\\elo", artifacts::layout::PathError::ContainsBackslash),
        ("projects/elo\0bad", artifacts::layout::PathError::ContainsNul),
        ("projects/elo\nbad", artifacts::layout::PathError::ControlCharacter),
        ("projects/elo\x7fbad", artifacts::layout::PathError::ControlCharacter),
    ];

    for (raw, expected) in invalid_paths {
        assert_eq!(artifacts::layout::RelativePath::parse(raw), Err(expected), "{raw:?}");
        let quoted = serde_json::to_string(raw).unwrap();
        assert!(
            serde_json::from_str::<artifacts::layout::RelativePath>(&quoted).is_err(),
            "{raw:?}"
        );
    }

    let long_segment = "a".repeat(artifacts::layout::SEGMENT_BYTES_MAX + 1);
    assert!(matches!(
        artifacts::layout::RelativePath::parse(&long_segment),
        Err(artifacts::layout::PathError::TooLong { .. })
    ));

    for bad_slug in ["", ".", "..", ".hidden", "../elo", "elo/sub", "elo\\sub", "elo\0", "elo bad"]
    {
        assert!(artifacts::layout::Layout::for_project(bad_slug).is_err(), "{bad_slug:?}");
    }

    let layout = artifacts::layout::Layout::for_project("elo").unwrap();
    assert!(layout.corpus_dir("../other").is_err());
    assert!(layout.run_log("run/1").is_err());
    assert!(layout.mutation_report("..").is_err());
    assert!(
        layout
            .crash_artifact_for_bytes(
                "run-1",
                "target",
                "not-hex!",
                artifacts::libfuzzer::CrashKind::Crash,
                b"x"
            )
            .is_err()
    );
    assert!(
        layout
            .crash_artifact_for_bytes(
                "run-1",
                "target",
                "abc123",
                artifacts::libfuzzer::CrashKind::Crash,
                b"x"
            )
            .is_err()
    );

    let dir = layout.project_dir();
    let child = layout.run_log("run-1").unwrap();
    let sibling = artifacts::layout::Layout::for_project("elo2").unwrap().run_log("run-1").unwrap();
    assert!(child.starts_with_dir(&dir));
    assert!(dir.starts_with_dir(&dir));
    assert!(!sibling.starts_with_dir(&dir));
    assert_eq!(dir.join_segment("logs").unwrap().join_segment("run-1.log").unwrap(), child);
    assert!(dir.join_segment("../other").is_err());
    assert!(dir.join_segment("a/b").is_err());
}

#[test]
fn proptest_relative_path_never_accepts_traversal_or_forbidden_bytes() {
    let strategy = proptest::string::string_regex("[a-zA-Z0-9./_\\\\\x00\n-]{0,64}").unwrap();
    runner()
        .run(&strategy, |raw| {
            if let Ok(path) = artifacts::layout::RelativePath::parse(&raw) {
                proptest::prop_assert!(!path.as_str().is_empty());
                proptest::prop_assert!(!path.as_str().starts_with('/'));
                proptest::prop_assert!(!path.as_str().ends_with('/'));
                proptest::prop_assert!(!path.as_str().contains('\\'));
                proptest::prop_assert!(!path.as_str().contains('\0'));
                for segment in path.segments() {
                    proptest::prop_assert!(!segment.is_empty());
                    proptest::prop_assert_ne!(segment, ".");
                    proptest::prop_assert_ne!(segment, "..");
                }
                let encoded = serde_json::to_string(&path).unwrap();
                let decoded: artifacts::layout::RelativePath =
                    serde_json::from_str(&encoded).unwrap();
                proptest::prop_assert_eq!(decoded, path);
            } else {
                let has_bad = raw.is_empty()
                    || raw.starts_with('/')
                    || raw.ends_with('/')
                    || raw.contains('\\')
                    || raw.bytes().any(|byte| byte < 0x20 || byte == 0x7f)
                    || raw.split('/').any(|seg| seg.is_empty() || seg == "." || seg == "..");
                proptest::prop_assert!(has_bad, "unexpected rejection for {raw:?}");
            }
            Ok(())
        })
        .unwrap();
}

#[test]
fn libfuzzer_parses_clean_elo_done_log() {
    let log = "\
INFO: Running with entropic power schedule (0xFF, 100).
INFO: Seed: 281736451
INFO: Loaded 1 modules   (18234 inline 8-bit counters)
INFO:       12 files found in /mnt/data/garimpo/projects/elo/corpus/parse_pgn
#13\tINITED cov: 120 ft: 240 corp: 12/3Kb lim: 4096 exec/s: 0 rss: 42Mb
#512\tNEW    cov: 310 ft: 710 corp: 29/7Kb lim: 4096 exec/s: 5120 rss: 64Mb L: 18/64 MS: 2
#4096\tREDUCE cov: 398 ft: 920 corp: 44/11Kb lim: 4096 exec/s: 11200 rss: 78Mb L: 12/64 MS: 1
#12345 DONE cov: 412 ft: 980 corp: 45/12Kb lim: 4096 exec/s: 12000 rss: 84Mb
Done 12345 runs in 1 second(s)
";

    let report = artifacts::libfuzzer::parse_log(log);

    assert!(report.completed);
    assert_eq!(report.crash_kind, None);
    assert_eq!(report.error_summary, None);
    assert_eq!(report.error_lines, Vec::<String>::new());
    assert_eq!(report.artifact_paths, Vec::<String>::new());
    assert_eq!(
        report.stats,
        Some(artifacts::libfuzzer::LibFuzzerStats {
            executions: 12345,
            coverage_edges: 412,
            features: 980,
            corpus_count: 45,
            corpus_bytes: 12 * 1024,
            execs_per_sec: 12000,
            rss_mb: 84,
        })
    );
}

#[test]
fn libfuzzer_parses_rust_panic_crash_log() {
    let log = "\
INFO: Seed: 991122
#2\tINITED cov: 45 ft: 60 corp: 1/1b exec/s: 0 rss: 30Mb
#987\tNEW    cov: 215 ft: 410 corp: 19/2Mb lim: 4096 exec/s: 987 rss: 58Mb
thread '<unnamed>' panicked at src/pgn.rs:88:13:
attempt to subtract with overflow
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace
==4321== ERROR: libFuzzer: deadly signal
    #0 0x55a1b2c3 in __sanitizer_print_stack_trace
SUMMARY: libFuzzer: deadly signal
MS: 2 CopyPart-InsertByte-; base unit: 7a8b9c
artifact_prefix='./'; Test unit written to ./crash-da39a3ee5e6b4b0d3255bfef95601890afd80709
";

    let report = artifacts::libfuzzer::parse_log(log);

    assert!(!report.completed);
    assert_eq!(report.crash_kind, Some(artifacts::libfuzzer::CrashKind::Panic));
    assert_eq!(
        report.error_summary.as_deref(),
        Some("thread '<unnamed>' panicked at src/pgn.rs:88:13: attempt to subtract with overflow")
    );
    assert_eq!(report.artifact_paths, vec!["./crash-da39a3ee5e6b4b0d3255bfef95601890afd80709"]);
    assert_eq!(
        report.stats,
        Some(artifacts::libfuzzer::LibFuzzerStats {
            executions: 987,
            coverage_edges: 215,
            features: 410,
            corpus_count: 19,
            corpus_bytes: 2 * 1024 * 1024,
            execs_per_sec: 987,
            rss_mb: 58,
        })
    );
}

#[test]
fn libfuzzer_parses_oom_timeout_and_asan_logs() {
    let oom_log = "\
#400\tpulse  cov: 88 ft: 120 corp: 8/512b lim: 4096 exec/s: 200 rss: 1980Mb
==777== ERROR: libFuzzer: out-of-memory (used: 2050Mb; limit: 2048Mb)
SUMMARY: libFuzzer: out-of-memory
Test unit written to /tmp/work/oom-0123456789abcdef0123456789abcdef01234567
";
    let oom = artifacts::libfuzzer::parse_log(oom_log);
    assert_eq!(oom.crash_kind, Some(artifacts::libfuzzer::CrashKind::Oom));
    assert_eq!(
        oom.error_summary.as_deref(),
        Some("==777== ERROR: libFuzzer: out-of-memory (used: 2050Mb; limit: 2048Mb)")
    );
    assert_eq!(oom.artifact_paths, vec!["/tmp/work/oom-0123456789abcdef0123456789abcdef01234567"]);
    assert_eq!(oom.stats.unwrap().corpus_bytes, 512);

    let timeout_log = "\
#102\tNEW    cov: 50 ft: 75 corp: 4/1Gb lim: 4096 exec/s: 50 rss: 1Gb
ALARM: working on the last Unit for 11 seconds
==888== ERROR: libFuzzer: timeout after 11 seconds
SUMMARY: libFuzzer: timeout
artifact_prefix='/out/'; Test unit written to /out/timeout-fedcba9876543210fedcba9876543210fedcba98
";
    let timeout = artifacts::libfuzzer::parse_log(timeout_log);
    assert_eq!(timeout.crash_kind, Some(artifacts::libfuzzer::CrashKind::Timeout));
    assert_eq!(
        timeout.error_summary.as_deref(),
        Some("==888== ERROR: libFuzzer: timeout after 11 seconds")
    );
    assert_eq!(timeout.stats.unwrap().corpus_bytes, 1024 * 1024 * 1024);
    assert_eq!(timeout.stats.unwrap().rss_mb, 1024);
    assert_eq!(
        timeout.artifact_paths,
        vec!["/out/timeout-fedcba9876543210fedcba9876543210fedcba98"]
    );

    let asan_log = "\
==999==ERROR: AddressSanitizer: heap-buffer-overflow on address 0x602000000018
SUMMARY: AddressSanitizer: heap-buffer-overflow src/parse.rs:19
Test unit written to ./crash-1111111122222222333333334444444455555555
";
    let asan = artifacts::libfuzzer::parse_log(asan_log);
    assert_eq!(asan.crash_kind, Some(artifacts::libfuzzer::CrashKind::Asan));
    assert_eq!(
        asan.error_summary.as_deref(),
        Some("==999==ERROR: AddressSanitizer: heap-buffer-overflow on address 0x602000000018")
    );
}

#[test]
fn libfuzzer_parses_elo_session_crash_names_and_rejects_malformed() {
    let sha1 = "da39a3ee5e6b4b0d3255bfef95601890afd80709";
    let parsed =
        artifacts::libfuzzer::parse_crash_name(&format!("parse_pgn-a1b2c3d-crash-{sha1}")).unwrap();
    assert_eq!(parsed.target, "parse_pgn");
    assert_eq!(parsed.commit, "a1b2c3d");
    assert_eq!(parsed.kind, artifacts::libfuzzer::CrashKind::Crash);
    assert_eq!(parsed.hash, sha1);

    let slow = artifacts::libfuzzer::parse_crash_name(&format!(
        "elo-rating-calc-deadbeef-slow-unit-{sha1}"
    ))
    .unwrap();
    assert_eq!(slow.target, "elo-rating-calc");
    assert_eq!(slow.commit, "deadbeef");
    assert_eq!(slow.kind, artifacts::libfuzzer::CrashKind::SlowUnit);
    assert_eq!(slow.hash, sha1);

    for bad in [
        "",
        "no-dashes",
        "../target-a1b2c3d-crash-da39a3ee5e6b4b0d3255bfef95601890afd80709",
        "target-short-crash-da39a3ee5e6b4b0d3255bfef95601890afd80709",
        "target-a1b2c3d-unknown-da39a3ee5e6b4b0d3255bfef95601890afd80709",
        "target-a1b2c3d-crash-nothex!!",
        "target--a1b2c3d-crash-da39a3ee5e6b4b0d3255bfef95601890afd80709",
    ] {
        assert!(artifacts::libfuzzer::parse_crash_name(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn mutants_parses_outcomes_json_and_diffs_reports_over_time() {
    let report_v1_json = r#"{
        "outcomes": [
            {
                "scenario": "Baseline",
                "summary": "Success",
                "log_path": "log/baseline.log",
                "diff_path": null,
                "phase_results": []
            },
            {
                "scenario": {
                    "Mutant": {
                        "package": "elo",
                        "file": "src/rating.rs",
                        "function": {
                            "function_name": "expected_score",
                            "return_type": "-> f64",
                            "span": {
                                "start": { "line": 10, "column": 1 },
                                "end": { "line": 16, "column": 2 }
                            }
                        },
                        "span": {
                            "start": { "line": 12, "column": 5 },
                            "end": { "line": 12, "column": 30 }
                        },
                        "replacement": "0.0",
                        "genre": "FnValue"
                    }
                },
                "summary": "CaughtMutant",
                "log_path": "log/m1.log",
                "diff_path": "diff/m1.diff"
            },
            {
                "scenario": {
                    "Mutant": {
                        "package": "elo",
                        "file": "src/rating.rs",
                        "function": {
                            "function_name": "k_factor",
                            "return_type": "-> f64",
                            "span": {
                                "start": { "line": 20, "column": 1 },
                                "end": { "line": 28, "column": 2 }
                            }
                        },
                        "span": {
                            "start": { "line": 24, "column": 9 },
                            "end": { "line": 24, "column": 13 }
                        },
                        "replacement": "32.0",
                        "genre": "FnValue"
                    }
                },
                "summary": "MissedMutant",
                "diff_path": "diff/m2.diff",
                "diff": "--- a/src/rating.rs\n+++ b/src/rating.rs\n@@ -24 +24 @@\n- 16.0\n+ 32.0"
            },
            {
                "scenario": {
                    "Mutant": {
                        "package": "elo",
                        "file": "src/pgn.rs",
                        "function": "parse_move",
                        "span": {
                            "start": { "line": 41, "column": 12 },
                            "end": { "line": 41, "column": 14 }
                        },
                        "replacement": "!=",
                        "genre": "BinaryOperator"
                    }
                },
                "summary": "MissedMutant",
                "diff_path": "diff/m3.diff"
            },
            {
                "scenario": {
                    "Mutant": {
                        "package": "elo",
                        "file": "src/pgn.rs",
                        "function": null,
                        "span": {
                            "start": { "line": 60, "column": 5 },
                            "end": { "line": 60, "column": 10 }
                        },
                        "replacement": "Default::default()",
                        "genre": "FnValue"
                    }
                },
                "summary": "Unviable"
            },
            {
                "scenario": {
                    "Mutant": {
                        "package": "elo",
                        "file": "src/pgn.rs",
                        "function": null,
                        "span": {
                            "start": { "line": 70, "column": 5 },
                            "end": { "line": 70, "column": 10 }
                        },
                        "replacement": "true",
                        "genre": "FnValue"
                    }
                },
                "summary": "Timeout"
            }
        ]
    }"#;

    let report_v2_json = r#"{
        "outcomes": [
            {
                "scenario": "Baseline",
                "summary": "Success"
            },
            {
                "scenario": {
                    "Mutant": {
                        "package": "elo",
                        "file": "src/rating.rs",
                        "function": {
                            "function_name": "k_factor"
                        },
                        "span": {
                            "start": { "line": 24, "column": 9 },
                            "end": { "line": 24, "column": 13 }
                        },
                        "replacement": "32.0",
                        "genre": "FnValue"
                    }
                },
                "summary": "MissedMutant",
                "diff_path": "diff/m2.diff"
            },
            {
                "scenario": {
                    "Mutant": {
                        "package": "elo",
                        "file": "src/pgn.rs",
                        "function": "parse_move",
                        "span": {
                            "start": { "line": 41, "column": 12 },
                            "end": { "line": 41, "column": 14 }
                        },
                        "replacement": "!="
                    }
                },
                "summary": "CaughtMutant"
            },
            {
                "scenario": {
                    "Mutant": {
                        "package": "elo",
                        "file": "src/rating.rs",
                        "function": {
                            "function_name": "clamp_rating"
                        },
                        "span": {
                            "start": { "line": 90, "column": 5 },
                            "end": { "line": 90, "column": 20 }
                        },
                        "replacement": "1500.0"
                    }
                },
                "summary": "MissedMutant"
            }
        ]
    }"#;

    let v1 = artifacts::mutants::parse_outcomes_json(report_v1_json).unwrap();
    assert_eq!(v1.total, 5);
    assert_eq!(v1.caught, 1);
    assert_eq!(v1.missed, 2);
    assert_eq!(v1.unviable, 1);
    assert_eq!(v1.timeout, 1);
    assert!(!v1.baseline_failed);
    assert_eq!(v1.missed_mutants.len(), 2);
    assert_eq!(v1.missed_mutants[0].file, "src/pgn.rs");
    assert_eq!(v1.missed_mutants[0].line(), 41);
    assert_eq!(v1.missed_mutants[0].column(), 12);
    assert_eq!(v1.missed_mutants[0].function_name.as_deref(), Some("parse_move"));
    assert_eq!(v1.missed_mutants[1].file, "src/rating.rs");
    assert_eq!(v1.missed_mutants[1].function_name.as_deref(), Some("k_factor"));
    assert!(v1.missed_mutants[1].diff.is_some());

    let v2 = artifacts::mutants::parse_outcomes_json(report_v2_json).unwrap();
    assert_eq!(v2.total, 3);
    assert_eq!(v2.caught, 1);
    assert_eq!(v2.missed, 2);

    let diff = artifacts::mutants::diff_reports(&v1, &v2);
    assert_eq!(diff.newly_missed.len(), 1);
    assert_eq!(diff.newly_missed[0].function_name.as_deref(), Some("clamp_rating"));
    assert_eq!(diff.newly_caught.len(), 1);
    assert_eq!(diff.newly_caught[0].function_name.as_deref(), Some("parse_move"));
    assert_eq!(diff.still_missed.len(), 1);
    assert_eq!(diff.still_missed[0].function_name.as_deref(), Some("k_factor"));

    let failed_baseline = r#"{"outcomes": [{"scenario": "Baseline", "summary": "Failure"}]}"#;
    let baseline = artifacts::mutants::parse_outcomes_json(failed_baseline).unwrap();
    assert!(baseline.baseline_failed);
    assert_eq!(baseline.total, 0);

    assert!(artifacts::mutants::parse_outcomes_json("{not json").is_err());
    assert!(
        artifacts::mutants::parse_outcomes_json(
            r#"{"outcomes": [{"scenario": "Baseline", "summary": "Bogus"}]}"#
        )
        .is_err()
    );
    let empty_file_mutant = r#"{
        "outcomes": [{
            "scenario": {
                "Mutant": {
                    "file": "",
                    "span": {
                        "start": {"line": 1, "column": 1},
                        "end": {"line": 1, "column": 2}
                    },
                    "replacement": "0"
                }
            },
            "summary": "MissedMutant"
        }]
    }"#;
    assert!(artifacts::mutants::parse_outcomes_json(empty_file_mutant).is_err());
}

#[test]
fn retention_protects_unacknowledged_crashes_corpora_and_recent_history() {
    let layout = artifacts::layout::Layout::for_project("elo").unwrap();
    let now = timestamp(2026, time::Month::December, 12, 12).unwrap();

    let corpus = artifacts::retention::ArtifactRecord {
        path: layout.corpus_dir("parse_pgn").unwrap(),
        kind: artifacts::retention::ArtifactKind::Corpus,
        created_at: now - time::Duration::days(400),
        size_bytes: 50_000,
    };
    let unack_crash = artifacts::retention::ArtifactRecord {
        path: layout
            .crash_artifact_for_bytes(
                "run-old-crash",
                "parse_pgn",
                "a1b2c3d",
                artifacts::libfuzzer::CrashKind::Panic,
                b"boom",
            )
            .unwrap(),
        kind: artifacts::retention::ArtifactKind::Crash { acknowledged_at: None },
        created_at: now - time::Duration::days(500),
        size_bytes: 1_000,
    };
    let ack_crash_recent = artifacts::retention::ArtifactRecord {
        path: layout
            .crash_artifact_for_bytes(
                "run-ack-recent",
                "parse_pgn",
                "a1b2c3d",
                artifacts::libfuzzer::CrashKind::Oom,
                b"oom1",
            )
            .unwrap(),
        kind: artifacts::retention::ArtifactKind::Crash {
            acknowledged_at: Some(now - time::Duration::days(10)),
        },
        created_at: now - time::Duration::days(200),
        size_bytes: 2_000,
    };
    let ack_crash_old = artifacts::retention::ArtifactRecord {
        path: layout
            .crash_artifact_for_bytes(
                "run-ack-old",
                "parse_pgn",
                "a1b2c3d",
                artifacts::libfuzzer::CrashKind::Timeout,
                b"slow",
            )
            .unwrap(),
        kind: artifacts::retention::ArtifactKind::Crash {
            acknowledged_at: Some(now - time::Duration::days(40)),
        },
        created_at: now - time::Duration::days(200),
        size_bytes: 3_000,
    };

    let fresh_log = artifacts::retention::ArtifactRecord {
        path: layout.run_log("run-log-fresh").unwrap(),
        kind: artifacts::retention::ArtifactKind::Log,
        created_at: now - time::Duration::days(29),
        size_bytes: 4_000,
    };
    let expired_log = artifacts::retention::ArtifactRecord {
        path: layout.run_log("run-log-old").unwrap(),
        kind: artifacts::retention::ArtifactKind::Log,
        created_at: now - time::Duration::days(30),
        size_bytes: 5_000,
    };

    let report_old_kept_1 = artifacts::retention::ArtifactRecord {
        path: layout.mutation_report("run-rep-1").unwrap(),
        kind: artifacts::retention::ArtifactKind::MutationReport {
            group_key: "elo/lib".to_owned(),
        },
        created_at: now - time::Duration::days(100),
        size_bytes: 6_000,
    };
    let report_old_kept_2 = artifacts::retention::ArtifactRecord {
        path: layout.mutation_report("run-rep-2").unwrap(),
        kind: artifacts::retention::ArtifactKind::MutationReport {
            group_key: "elo/lib".to_owned(),
        },
        created_at: now - time::Duration::days(110),
        size_bytes: 7_000,
    };
    let report_old_pruned = artifacts::retention::ArtifactRecord {
        path: layout.mutation_report("run-rep-3").unwrap(),
        kind: artifacts::retention::ArtifactKind::MutationReport {
            group_key: "elo/lib".to_owned(),
        },
        created_at: now - time::Duration::days(120),
        size_bytes: 8_000,
    };
    let report_other_group = artifacts::retention::ArtifactRecord {
        path: layout.mutation_report("run-rep-other").unwrap(),
        kind: artifacts::retention::ArtifactKind::MutationReport {
            group_key: "elo/cli".to_owned(),
        },
        created_at: now - time::Duration::days(200),
        size_bytes: 9_000,
    };

    let records = vec![
        corpus.clone(),
        unack_crash.clone(),
        ack_crash_recent.clone(),
        ack_crash_old.clone(),
        fresh_log.clone(),
        expired_log.clone(),
        report_old_kept_1,
        report_old_kept_2,
        report_old_pruned.clone(),
        report_other_group,
    ];

    let policy = artifacts::retention::RetentionPolicy {
        report_min_keep_per_group: 2,
        ..artifacts::retention::RetentionPolicy::default()
    };
    let plan = artifacts::retention::plan_pruning(&records, now, policy);

    assert_eq!(plan.paths(), vec![&expired_log.path, &report_old_pruned.path]);
    assert_eq!(plan.reclaimed_bytes, 5_000 + 8_000);
    assert_eq!(plan.reclaimed_bytes + plan.kept_bytes, 95_000);
    assert!(plan.prune.iter().all(|c| c.reason == artifacts::retention::PruneReason::Expired));

    let ack_policy = artifacts::retention::RetentionPolicy {
        report_min_keep_per_group: 2,
        acknowledged_crash_max_age: Some(time::Duration::days(30)),
        max_total_bytes: Some(0),
        ..artifacts::retention::RetentionPolicy::default()
    };
    let strict_plan = artifacts::retention::plan_pruning(&records, now, ack_policy);
    let pruned_paths = strict_plan.paths();

    assert!(!pruned_paths.contains(&&corpus.path));
    assert!(!pruned_paths.contains(&&unack_crash.path));
    assert!(!pruned_paths.contains(&&ack_crash_recent.path));
    assert!(pruned_paths.contains(&&ack_crash_old.path));
    assert!(pruned_paths.contains(&&fresh_log.path));
    assert!(pruned_paths.contains(&&expired_log.path));
    assert!(pruned_paths.contains(&&report_old_pruned.path));
    assert_eq!(
        strict_plan.prune.iter().find(|c| c.path == fresh_log.path).unwrap().reason,
        artifacts::retention::PruneReason::StorageBudgetExceeded
    );
}

#[test]
fn proptest_retention_never_prunes_unacknowledged_crashes_or_corpora() {
    let now = timestamp(2026, time::Month::December, 12, 12).unwrap();
    let item_strategy = (0_u8..5, -10_i64..400_i64, 0_u64..100_000_u64);
    let strategy = (
        proptest::collection::vec(item_strategy, 0..30),
        proptest::option::of(0_u64..200_000_u64),
        0_usize..5_usize,
    );

    runner()
        .run(&strategy, |(items, max_total_bytes, min_keep)| {
            let layout = artifacts::layout::Layout::for_project("elo").unwrap();
            let mut records = Vec::with_capacity(items.len());
            let mut total_bytes: u64 = 0;

            for (idx, (kind_tag, age_days, size_bytes)) in items.into_iter().enumerate() {
                total_bytes = total_bytes.saturating_add(size_bytes);
                let created_at = now - time::Duration::days(age_days);
                let run_id = format!("run-{idx}");
                let (path, kind) = match kind_tag {
                    0 => (
                        layout.corpus_dir(&format!("target-{idx}")).unwrap(),
                        artifacts::retention::ArtifactKind::Corpus,
                    ),
                    1 => (
                        layout
                            .crash_artifact_for_bytes(
                                &run_id,
                                "target",
                                "a1b2c3d",
                                artifacts::libfuzzer::CrashKind::Panic,
                                run_id.as_bytes(),
                            )
                            .unwrap(),
                        artifacts::retention::ArtifactKind::Crash { acknowledged_at: None },
                    ),
                    2 => (
                        layout
                            .crash_artifact_for_bytes(
                                &run_id,
                                "target",
                                "a1b2c3d",
                                artifacts::libfuzzer::CrashKind::Oom,
                                run_id.as_bytes(),
                            )
                            .unwrap(),
                        artifacts::retention::ArtifactKind::Crash {
                            acknowledged_at: Some(created_at),
                        },
                    ),
                    3 => (
                        layout.mutation_report(&run_id).unwrap(),
                        artifacts::retention::ArtifactKind::MutationReport {
                            group_key: "elo/default".to_owned(),
                        },
                    ),
                    _ => {
                        (layout.run_log(&run_id).unwrap(), artifacts::retention::ArtifactKind::Log)
                    },
                };
                records.push(artifacts::retention::ArtifactRecord {
                    path,
                    kind,
                    created_at,
                    size_bytes,
                });
            }

            let policy = artifacts::retention::RetentionPolicy {
                report_min_keep_per_group: min_keep,
                max_total_bytes,
                ..artifacts::retention::RetentionPolicy::default()
            };
            let plan = artifacts::retention::plan_pruning(&records, now, policy);

            proptest::prop_assert_eq!(plan.reclaimed_bytes + plan.kept_bytes, total_bytes);
            let pruned: std::collections::BTreeSet<_> =
                plan.prune.iter().map(|candidate| &candidate.path).collect();
            for record in &records {
                if matches!(
                    record.kind,
                    artifacts::retention::ArtifactKind::Corpus
                        | artifacts::retention::ArtifactKind::Crash { acknowledged_at: None }
                ) {
                    proptest::prop_assert!(!pruned.contains(&record.path));
                }
            }
            Ok(())
        })
        .unwrap();
}
