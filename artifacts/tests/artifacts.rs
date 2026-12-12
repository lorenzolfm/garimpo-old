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
    assert_eq!(AsRef::<str>::as_ref(&abc_digest), abc_digest.as_str());
    assert_eq!(format!("{}", artifacts::libfuzzer::CrashKind::Panic), "panic");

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
    assert_eq!(parsed.target(), "parse-pgn");
    assert_eq!(parsed.commit(), "a1b2c3d");
    assert_eq!(parsed.kind(), artifacts::libfuzzer::CrashKind::Panic);
    assert_eq!(parsed.hash(), abc_digest.as_str());
    assert_eq!(parsed.format_file_name(), crash_path.file_name());
    assert_eq!(artifacts::layout::RelativePath::parse("single").unwrap().file_name(), "single");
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

    let max_segment = "a".repeat(artifacts::layout::SEGMENT_BYTES_MAX);
    assert_eq!(artifacts::layout::RelativePath::parse(&max_segment).unwrap().as_str(), max_segment);
    assert_eq!(
        artifacts::layout::RelativePath::parse("dir/file name.txt").unwrap().as_str(),
        "dir/file name.txt"
    );

    let long_segment = "a".repeat(artifacts::layout::SEGMENT_BYTES_MAX + 1);
    assert_eq!(
        artifacts::layout::RelativePath::parse(&long_segment),
        Err(artifacts::layout::PathError::TooLong {
            len: artifacts::layout::SEGMENT_BYTES_MAX + 1,
            max: artifacts::layout::SEGMENT_BYTES_MAX,
        })
    );

    let sixteen_segments = vec!["a".repeat(254); 16].join("/");
    let max_path = format!("{sixteen_segments}/{}", "b".repeat(16));
    assert_eq!(max_path.len(), artifacts::layout::PATH_BYTES_MAX);
    assert_eq!(artifacts::layout::RelativePath::parse(&max_path).unwrap().as_str(), max_path);
    let over_max_path = format!("{sixteen_segments}/{}", "b".repeat(17));
    assert_eq!(over_max_path.len(), artifacts::layout::PATH_BYTES_MAX + 1);
    assert_eq!(
        artifacts::layout::RelativePath::parse(&over_max_path),
        Err(artifacts::layout::PathError::TooLong {
            len: artifacts::layout::PATH_BYTES_MAX + 1,
            max: artifacts::layout::PATH_BYTES_MAX,
        })
    );

    let prefix_path = artifacts::layout::RelativePath::parse(&sixteen_segments).unwrap();
    let fit_suffix = artifacts::layout::RelativePath::parse(&"b".repeat(16)).unwrap();
    let over_suffix = artifacts::layout::RelativePath::parse(&"b".repeat(17)).unwrap();
    assert_eq!(
        prefix_path.join_relative(&fit_suffix).unwrap().as_str().len(),
        artifacts::layout::PATH_BYTES_MAX
    );
    assert_eq!(
        prefix_path.join_relative(&over_suffix),
        Err(artifacts::layout::PathError::TooLong {
            len: artifacts::layout::PATH_BYTES_MAX + 1,
            max: artifacts::layout::PATH_BYTES_MAX,
        })
    );

    assert!(artifacts::layout::Layout::for_project(&max_segment).is_ok());
    assert_eq!(
        artifacts::layout::Layout::for_project(&long_segment),
        Err(artifacts::layout::PathError::TooLong {
            len: artifacts::layout::SEGMENT_BYTES_MAX + 1,
            max: artifacts::layout::SEGMENT_BYTES_MAX,
        })
    );

    for (bad_slug, expected) in [
        ("", artifacts::layout::PathError::Empty),
        (".", artifacts::layout::PathError::TraversalSegment),
        ("..", artifacts::layout::PathError::TraversalSegment),
        (".hidden", artifacts::layout::PathError::InvalidComponent { field: "project_slug" }),
        ("-flag", artifacts::layout::PathError::InvalidComponent { field: "project_slug" }),
        ("--merge", artifacts::layout::PathError::InvalidComponent { field: "project_slug" }),
        ("../elo", artifacts::layout::PathError::InvalidComponent { field: "project_slug" }),
        ("elo/sub", artifacts::layout::PathError::InvalidComponent { field: "project_slug" }),
        ("elo\\sub", artifacts::layout::PathError::ContainsBackslash),
        ("elo\0", artifacts::layout::PathError::ContainsNul),
        ("elo\nbad", artifacts::layout::PathError::ControlCharacter),
        ("elo\x7fbad", artifacts::layout::PathError::ControlCharacter),
        ("elo bad", artifacts::layout::PathError::InvalidComponent { field: "project_slug" }),
    ] {
        assert_eq!(artifacts::layout::Layout::for_project(bad_slug), Err(expected), "{bad_slug:?}");
    }

    let layout = artifacts::layout::Layout::for_project("elo").unwrap();
    assert!(layout.corpus_dir("../other").is_err());
    assert!(layout.corpus_dir("-flag").is_err());
    assert!(layout.run_log("run/1").is_err());
    assert!(layout.run_log("-rf").is_err());
    let max_run_id = "r".repeat(artifacts::layout::SEGMENT_BYTES_MAX - ".log".len());
    assert!(layout.run_log(&max_run_id).is_ok());
    let over_run_id = "r".repeat(artifacts::layout::SEGMENT_BYTES_MAX - ".log".len() + 1);
    assert_eq!(
        layout.run_log(&over_run_id),
        Err(artifacts::layout::PathError::TooLong {
            len: artifacts::layout::SEGMENT_BYTES_MAX + 1,
            max: artifacts::layout::SEGMENT_BYTES_MAX,
        })
    );
    assert!(layout.mutation_report("..").is_err());
    let max_crash_target = "t".repeat(artifacts::layout::SEGMENT_BYTES_MAX - 79);
    assert!(
        layout
            .crash_artifact_for_bytes(
                "run-1",
                &max_crash_target,
                "a1b2c3d",
                artifacts::libfuzzer::CrashKind::Panic,
                b"x"
            )
            .is_ok()
    );
    let over_crash_target = "t".repeat(artifacts::layout::SEGMENT_BYTES_MAX - 78);
    assert_eq!(
        layout.crash_artifact_for_bytes(
            "run-1",
            &over_crash_target,
            "a1b2c3d",
            artifacts::libfuzzer::CrashKind::Panic,
            b"x"
        ),
        Err(artifacts::layout::PathError::TooLong {
            len: artifacts::layout::SEGMENT_BYTES_MAX + 1,
            max: artifacts::layout::SEGMENT_BYTES_MAX,
        })
    );
    assert!(
        layout
            .crash_artifact_for_bytes(
                "run-1",
                "target-",
                "a1b2c3d",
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
    assert_eq!(AsRef::<str>::as_ref(&dir), "projects/elo");
    assert_eq!(format!("{dir}"), "projects/elo");
    assert_eq!(
        artifacts::layout::RelativePath::parse("projects/elo").unwrap().into_string(),
        "projects/elo"
    );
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
    assert_eq!(parsed.target(), "parse_pgn");
    assert_eq!(parsed.commit(), "a1b2c3d");
    assert_eq!(parsed.kind(), artifacts::libfuzzer::CrashKind::Crash);
    assert_eq!(parsed.hash(), sha1);

    let slow = artifacts::libfuzzer::parse_crash_name(&format!(
        "elo-rating-calc-deadbeef-slow-unit-{sha1}"
    ))
    .unwrap();
    assert_eq!(slow.target(), "elo-rating-calc");
    assert_eq!(slow.commit(), "deadbeef");
    assert_eq!(slow.kind(), artifacts::libfuzzer::CrashKind::SlowUnit);
    assert_eq!(slow.hash(), sha1);

    let encoded = serde_json::to_string(&slow).unwrap();
    let decoded: artifacts::libfuzzer::CrashArtifactName = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, slow);

    for bad_json in [
        r#"{"target":"../evil","commit":"a1b2c3d","kind":"panic","hash":"01234567"}"#,
        r#"{"target":"target-","commit":"a1b2c3d","kind":"panic","hash":"01234567"}"#,
        r#"{"target":"-flag","commit":"a1b2c3d","kind":"panic","hash":"01234567"}"#,
        r#"{"target":"ok","commit":"short","kind":"panic","hash":"01234567"}"#,
        r#"{"target":"ok","commit":"a1b2c3d","kind":"panic","hash":"short"}"#,
    ] {
        assert!(
            serde_json::from_str::<artifacts::libfuzzer::CrashArtifactName>(bad_json).is_err(),
            "{bad_json}"
        );
    }

    let exact_len_target = "a".repeat(artifacts::layout::SEGMENT_BYTES_MAX - 79);
    let exact_len_name = format!("{exact_len_target}-a1b2c3d-panic-{}", "0".repeat(64));
    assert_eq!(exact_len_name.len(), artifacts::layout::SEGMENT_BYTES_MAX);
    assert_eq!(
        artifacts::libfuzzer::parse_crash_name(&exact_len_name).unwrap().format_file_name(),
        exact_len_name
    );

    let overlong_unstructured = "x".repeat(artifacts::layout::SEGMENT_BYTES_MAX + 1);
    assert_eq!(
        artifacts::libfuzzer::parse_crash_name(&overlong_unstructured),
        Err(artifacts::libfuzzer::CrashNameError::TooLong {
            len: artifacts::layout::SEGMENT_BYTES_MAX + 1,
            max: artifacts::layout::SEGMENT_BYTES_MAX,
        })
    );

    let overlong_target = "a".repeat(200);
    let overlong = format!("{overlong_target}-a1b2c3d-panic-{}", "0".repeat(64));
    assert!(matches!(
        artifacts::libfuzzer::parse_crash_name(&overlong),
        Err(artifacts::libfuzzer::CrashNameError::TooLong { .. })
    ));

    for (bad, expected) in [
        ("", artifacts::libfuzzer::CrashNameError::InvalidFormat),
        ("nodashes", artifacts::libfuzzer::CrashNameError::InvalidFormat),
        ("no-dashes", artifacts::libfuzzer::CrashNameError::InvalidHash),
        (
            "-flag-a1b2c3d-crash-da39a3ee5e6b4b0d3255bfef95601890afd80709",
            artifacts::libfuzzer::CrashNameError::InvalidTarget,
        ),
        (
            "../target-a1b2c3d-crash-da39a3ee5e6b4b0d3255bfef95601890afd80709",
            artifacts::libfuzzer::CrashNameError::InvalidFormat,
        ),
        (
            "a\\b-a1b2c3d-crash-da39a3ee5e6b4b0d3255bfef95601890afd80709",
            artifacts::libfuzzer::CrashNameError::InvalidFormat,
        ),
        (
            "a\nb-a1b2c3d-crash-da39a3ee5e6b4b0d3255bfef95601890afd80709",
            artifacts::libfuzzer::CrashNameError::InvalidFormat,
        ),
        (
            "a\x7fb-a1b2c3d-crash-da39a3ee5e6b4b0d3255bfef95601890afd80709",
            artifacts::libfuzzer::CrashNameError::InvalidFormat,
        ),
        (
            "a b-a1b2c3d-crash-da39a3ee5e6b4b0d3255bfef95601890afd80709",
            artifacts::libfuzzer::CrashNameError::InvalidTarget,
        ),
        (
            "target-short-crash-da39a3ee5e6b4b0d3255bfef95601890afd80709",
            artifacts::libfuzzer::CrashNameError::InvalidCommit,
        ),
        (
            "target-a1b2c3d-unknown-da39a3ee5e6b4b0d3255bfef95601890afd80709",
            artifacts::libfuzzer::CrashNameError::UnknownKind("unknown".to_owned()),
        ),
        ("target-a1b2c3d-crash-nothex!!", artifacts::libfuzzer::CrashNameError::InvalidHash),
        (
            "target--a1b2c3d-crash-da39a3ee5e6b4b0d3255bfef95601890afd80709",
            artifacts::libfuzzer::CrashNameError::InvalidTarget,
        ),
    ] {
        assert_eq!(artifacts::libfuzzer::parse_crash_name(bad), Err(expected), "{bad:?}");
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
    assert_eq!(v1.total(), 5);
    assert_eq!(v1.caught, 1);
    assert_eq!(v1.missed(), 2);
    assert_eq!(v1.unviable, 1);
    assert_eq!(v1.timeout, 1);
    assert!(!v1.baseline_failed);
    assert_eq!(v1.missed_mutants.len(), 2);
    assert_eq!(v1.missed_mutants[0].file.as_str(), "src/pgn.rs");
    assert_eq!(v1.missed_mutants[0].line(), 41);
    assert_eq!(v1.missed_mutants[0].column(), 12);
    assert_eq!(v1.missed_mutants[0].function_name.as_deref(), Some("parse_move"));
    assert_eq!(
        v1.missed_mutants[0].diff_path.as_ref().map(artifacts::layout::RelativePath::as_str),
        Some("diff/m3.diff")
    );
    assert_eq!(v1.missed_mutants[1].file.as_str(), "src/rating.rs");
    assert_eq!(v1.missed_mutants[1].function_name.as_deref(), Some("k_factor"));
    assert!(v1.missed_mutants[1].diff.is_some());

    let v2 = artifacts::mutants::parse_outcomes_json(report_v2_json).unwrap();
    assert_eq!(v2.total(), 3);
    assert_eq!(v2.caught, 1);
    assert_eq!(v2.missed(), 2);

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
    assert_eq!(baseline.total(), 0);

    assert!(artifacts::mutants::parse_outcomes_json("{not json").is_err());
    assert!(matches!(
        artifacts::mutants::parse_outcomes_json(
            r#"{"outcomes": [{"scenario": "Baseline", "summary": "Bogus"}]}"#
        ),
        Err(artifacts::mutants::MutantsParseError::UnknownOutcomeSummary(_))
    ));
    assert!(matches!(
        artifacts::mutants::parse_outcomes_json(
            r#"{"outcomes": [{"scenario": "Baseline", "summary": "CaughtMutant"}]}"#
        ),
        Err(artifacts::mutants::MutantsParseError::UnexpectedBaselineSummary(_))
    ));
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
    assert!(matches!(
        artifacts::mutants::parse_outcomes_json(empty_file_mutant),
        Err(artifacts::mutants::MutantsParseError::InvalidFilePath(_))
    ));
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
        acknowledged_crash_max_age: Some(std::time::Duration::from_hours(30 * 24)),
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
        0_u32..5_u32,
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

#[test]
fn proptest_layout_crash_artifact_always_roundtrips_through_parse_crash_name() {
    let target_strategy =
        proptest::string::string_regex("[a-zA-Z0-9_][a-zA-Z0-9._-]{0,20}[a-zA-Z0-9_.]").unwrap();
    let commit_strategy = proptest::string::string_regex("[0-9a-fA-F]{7,40}").unwrap();
    let kind_strategy = proptest::sample::select(vec![
        artifacts::libfuzzer::CrashKind::Panic,
        artifacts::libfuzzer::CrashKind::Asan,
        artifacts::libfuzzer::CrashKind::Oom,
        artifacts::libfuzzer::CrashKind::Timeout,
        artifacts::libfuzzer::CrashKind::Leak,
        artifacts::libfuzzer::CrashKind::SlowUnit,
        artifacts::libfuzzer::CrashKind::Crash,
    ]);
    let strategy = (
        target_strategy,
        commit_strategy,
        kind_strategy,
        proptest::collection::vec(proptest::num::u8::ANY, 0..32),
    );

    runner()
        .run(&strategy, |(target, commit, kind, payload)| {
            let layout = artifacts::layout::Layout::for_project("elo").unwrap();
            let path =
                layout.crash_artifact_for_bytes("run-1", &target, &commit, kind, &payload).unwrap();
            let parsed = artifacts::libfuzzer::parse_crash_name(path.file_name()).unwrap();
            let expected_commit = commit.to_ascii_lowercase();
            proptest::prop_assert_eq!(parsed.target(), target.as_str());
            proptest::prop_assert_eq!(parsed.commit(), expected_commit.as_str());
            proptest::prop_assert_eq!(parsed.kind(), kind);
            proptest::prop_assert_eq!(parsed.format_file_name(), path.file_name());
            Ok(())
        })
        .unwrap();
}

#[test]
fn libfuzzer_bounds_collections_preserves_interleaved_lines_and_prioritizes_crash_over_slow_unit() {
    let mut log = String::new();
    for idx in 0..(artifacts::libfuzzer::ARTIFACT_PATHS_MAX + 10) {
        std::fmt::Write::write_fmt(
            &mut log,
            format_args!("Test unit written to ./slow-unit-{idx:040x}\n"),
        )
        .unwrap();
    }
    log.push_str("Test unit written to ./crash-1111111111111111111111111111111111111111\n");
    for _ in 0..(artifacts::libfuzzer::ERROR_LINES_MAX + 10) {
        log.push_str("SUMMARY: libFuzzer: deadly signal\n");
    }
    let bounded = artifacts::libfuzzer::parse_log(&log);
    assert_eq!(bounded.artifact_paths.len(), artifacts::libfuzzer::ARTIFACT_PATHS_MAX);
    assert_eq!(bounded.error_lines.len(), artifacts::libfuzzer::ERROR_LINES_MAX);
    assert_eq!(bounded.crash_kind, Some(artifacts::libfuzzer::CrashKind::Crash));

    let artifacts_only = "\
Test unit written to ./slow-unit-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
Test unit written to ./crash-bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb
";
    let inferred = artifacts::libfuzzer::parse_log(artifacts_only);
    assert_eq!(inferred.crash_kind, Some(artifacts::libfuzzer::CrashKind::Crash));

    let interleaved = "\
thread '<unnamed>' panicked at src/lib.rs:10:5:
Test unit written to ./crash-cccccccccccccccccccccccccccccccccccccccc
";
    let interleaved_report = artifacts::libfuzzer::parse_log(interleaved);
    assert_eq!(interleaved_report.crash_kind, Some(artifacts::libfuzzer::CrashKind::Panic));
    assert_eq!(
        interleaved_report.artifact_paths,
        vec!["./crash-cccccccccccccccccccccccccccccccccccccccc"]
    );
    assert_eq!(
        interleaved_report.error_summary.as_deref(),
        Some("thread '<unnamed>' panicked at src/lib.rs:10:5:")
    );

    let upgraded = "\
==1== ERROR: libFuzzer: deadly signal
==1== ERROR: AddressSanitizer: heap-use-after-free on address 0x1234
";
    let upgraded_report = artifacts::libfuzzer::parse_log(upgraded);
    assert_eq!(upgraded_report.crash_kind, Some(artifacts::libfuzzer::CrashKind::Asan));
    assert_eq!(
        upgraded_report.error_summary.as_deref(),
        Some("==1== ERROR: AddressSanitizer: heap-use-after-free on address 0x1234")
    );

    let preserved = "\
==1== ERROR: AddressSanitizer: heap-buffer-overflow on address 0x1234
==1== ERROR: libFuzzer: deadly signal
";
    let preserved_report = artifacts::libfuzzer::parse_log(preserved);
    assert_eq!(preserved_report.crash_kind, Some(artifacts::libfuzzer::CrashKind::Asan));
    assert_eq!(
        preserved_report.error_summary.as_deref(),
        Some("==1== ERROR: AddressSanitizer: heap-buffer-overflow on address 0x1234")
    );

    let exited = "==1== ERROR: libFuzzer: fuzz target exited\n";
    let exited_report = artifacts::libfuzzer::parse_log(exited);
    assert_eq!(exited_report.crash_kind, Some(artifacts::libfuzzer::CrashKind::Crash));
    assert_eq!(
        exited_report.error_summary.as_deref(),
        Some("==1== ERROR: libFuzzer: fuzz target exited")
    );

    assert!(
        artifacts::libfuzzer::parse_stat_line(
            "#+1 DONE cov: 1 ft: 1 corp: 1/1b exec/s: 1 rss: 1Mb"
        )
        .is_none()
    );
    assert!(
        artifacts::libfuzzer::parse_stat_line(
            "#1 DONE cov: 1 ft: 1 corp: 1/1Tb exec/s: 1 rss: 1Mb"
        )
        .is_none()
    );
    let sub_mb = artifacts::libfuzzer::parse_stat_line(
        "#1 DONE cov: 1 ft: 1 corp: 1/10b exec/s: 1 rss: 2048Kb",
    )
    .unwrap();
    assert_eq!(sub_mb.rss_mb, 2);
    let byte_rss = artifacts::libfuzzer::parse_stat_line(
        "#1 DONE cov: 1 ft: 1 corp: 1/10b exec/s: 1 rss: 3145728b",
    )
    .unwrap();
    assert_eq!(byte_rss.rss_mb, 3);

    let exact_tokens = "x ".repeat(artifacts::libfuzzer::STAT_LINE_TOKENS_MAX - 10);
    let max_stat = format!("#1 DONE {exact_tokens}cov: 1 ft: 1 corp: 1/1b exec/s: 1 rss: 1Mb");
    assert!(artifacts::libfuzzer::parse_stat_line(&max_stat).is_some());

    let extra_tokens = "x ".repeat(artifacts::libfuzzer::STAT_LINE_TOKENS_MAX - 9);
    let long_stat = format!("#1 DONE {extra_tokens}cov: 1 ft: 1 corp: 1/1b exec/s: 1 rss: 1Mb");
    assert!(artifacts::libfuzzer::parse_stat_line(&long_stat).is_none());
}

#[test]
fn mutants_rejects_traversal_paths_inverted_spans_and_separates_packages() {
    let traversal_file = r#"{
        "outcomes": [{
            "scenario": {
                "Mutant": {
                    "file": "../etc/passwd",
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
    let json_err = artifacts::mutants::parse_outcomes_json("{not json").unwrap_err();
    assert!(std::error::Error::source(&json_err).is_some());

    let traversal_file_err = artifacts::mutants::parse_outcomes_json(traversal_file).unwrap_err();
    assert!(matches!(
        traversal_file_err,
        artifacts::mutants::MutantsParseError::InvalidFilePath(_)
    ));
    assert!(std::error::Error::source(&traversal_file_err).is_some());

    let traversal_diff = r#"{
        "outcomes": [{
            "scenario": {
                "Mutant": {
                    "file": "src/lib.rs",
                    "span": {
                        "start": {"line": 1, "column": 1},
                        "end": {"line": 1, "column": 2}
                    },
                    "replacement": "0"
                }
            },
            "summary": "MissedMutant",
            "diff_path": "../../etc/shadow"
        }]
    }"#;
    let traversal_diff_err = artifacts::mutants::parse_outcomes_json(traversal_diff).unwrap_err();
    assert!(matches!(
        traversal_diff_err,
        artifacts::mutants::MutantsParseError::InvalidDiffPath(_)
    ));
    assert!(std::error::Error::source(&traversal_diff_err).is_some());

    let inverted_span = r#"{
        "outcomes": [{
            "scenario": {
                "Mutant": {
                    "file": "src/lib.rs",
                    "span": {
                        "start": {"line": 5, "column": 10},
                        "end": {"line": 5, "column": 2}
                    },
                    "replacement": "0"
                }
            },
            "summary": "MissedMutant"
        }]
    }"#;
    let inverted_span_err = artifacts::mutants::parse_outcomes_json(inverted_span).unwrap_err();
    assert!(matches!(inverted_span_err, artifacts::mutants::MutantsParseError::InvalidSpan { .. }));
    assert!(std::error::Error::source(&inverted_span_err).is_none());

    assert!(
        serde_json::from_str::<artifacts::mutants::Span>(
            r#"{"start":{"line":4,"column":1},"end":{"line":3,"column":9}}"#
        )
        .is_err()
    );

    let unexpected_mutant = r#"{
        "outcomes": [{
            "scenario": {
                "Mutant": {
                    "file": "src/lib.rs",
                    "span": {
                        "start": {"line": 1, "column": 1},
                        "end": {"line": 1, "column": 2}
                    },
                    "replacement": "0"
                }
            },
            "summary": "Success"
        }]
    }"#;
    assert!(matches!(
        artifacts::mutants::parse_outcomes_json(unexpected_mutant),
        Err(artifacts::mutants::MutantsParseError::UnexpectedMutantSummary(_))
    ));

    let multi_pkg_v1 = r#"{
        "outcomes": [
            {
                "scenario": {
                    "Mutant": {
                        "package": "crate_a",
                        "file": "src/lib.rs",
                        "span": {
                            "start": {"line": 1, "column": 1},
                            "end": {"line": 1, "column": 5}
                        },
                        "replacement": "0"
                    }
                },
                "summary": "MissedMutant"
            },
            {
                "scenario": {
                    "Mutant": {
                        "package": "crate_b",
                        "file": "src/lib.rs",
                        "span": {
                            "start": {"line": 1, "column": 1},
                            "end": {"line": 1, "column": 5}
                        },
                        "replacement": "0"
                    }
                },
                "summary": "MissedMutant"
            }
        ]
    }"#;
    let multi_pkg_v2 = r#"{
        "outcomes": [
            {
                "scenario": {
                    "Mutant": {
                        "package": "crate_a",
                        "file": "src/lib.rs",
                        "span": {
                            "start": {"line": 1, "column": 1},
                            "end": {"line": 1, "column": 5}
                        },
                        "replacement": "0"
                    }
                },
                "summary": "MissedMutant"
            }
        ]
    }"#;
    let r1 = artifacts::mutants::parse_outcomes_json(multi_pkg_v1).unwrap();
    let r2 = artifacts::mutants::parse_outcomes_json(multi_pkg_v2).unwrap();
    let diff = artifacts::mutants::diff_reports(&r1, &r2);
    assert_eq!(diff.still_missed.len(), 1);
    assert_eq!(diff.still_missed[0].package.as_deref(), Some("crate_a"));
    assert_eq!(diff.newly_caught.len(), 1);
    assert_eq!(diff.newly_caught[0].package.as_deref(), Some("crate_b"));
    assert_eq!(diff.newly_missed, Vec::new());

    let entry = r#"{"scenario":"Baseline","summary":"Success"}"#;
    let mut at_max =
        String::with_capacity(16 + artifacts::mutants::OUTCOMES_MAX * (entry.len() + 1));
    at_max.push_str(r#"{"outcomes":["#);
    for idx in 0..artifacts::mutants::OUTCOMES_MAX {
        if idx > 0 {
            at_max.push(',');
        }
        at_max.push_str(entry);
    }
    let mut over_max = at_max.clone();
    at_max.push_str("]}");
    assert_eq!(artifacts::mutants::parse_outcomes_json(&at_max).unwrap().total(), 0);

    over_max.push(',');
    over_max.push_str(entry);
    over_max.push_str("]}");
    assert!(matches!(
        artifacts::mutants::parse_outcomes_json(&over_max),
        Err(artifacts::mutants::MutantsParseError::TooManyOutcomes {
            count,
            max: artifacts::mutants::OUTCOMES_MAX,
        }) if count == artifacts::mutants::OUTCOMES_MAX + 1
    ));
}

#[test]
fn retention_skips_zero_byte_budget_pruning_handles_large_totals_and_future_timestamps() {
    let layout = artifacts::layout::Layout::for_project("elo").unwrap();
    let now = timestamp(2026, time::Month::December, 12, 12).unwrap();

    let records = vec![
        artifacts::retention::ArtifactRecord {
            path: layout.corpus_dir("parse_pgn").unwrap(),
            kind: artifacts::retention::ArtifactKind::Corpus,
            created_at: now - time::Duration::days(10),
            size_bytes: u64::MAX,
        },
        artifacts::retention::ArtifactRecord {
            path: layout.run_log("run-zero").unwrap(),
            kind: artifacts::retention::ArtifactKind::Log,
            created_at: now - time::Duration::days(1),
            size_bytes: 0,
        },
        artifacts::retention::ArtifactRecord {
            path: layout.run_log("run-future").unwrap(),
            kind: artifacts::retention::ArtifactKind::Log,
            created_at: now + time::Duration::days(5),
            size_bytes: 1_000,
        },
    ];

    let policy = artifacts::retention::RetentionPolicy {
        log_max_age: std::time::Duration::ZERO,
        max_total_bytes: Some(u64::MAX - 10),
        report_min_keep_per_group: 0,
        ..artifacts::retention::RetentionPolicy::default()
    };

    let plan = artifacts::retention::plan_pruning(&records, now, policy);
    assert_eq!(plan.prune.len(), 2);
    assert_eq!(plan.prune[0].path, records[2].path);
    assert_eq!(plan.prune[0].reason, artifacts::retention::PruneReason::StorageBudgetExceeded);
    assert_eq!(plan.prune[1].path, records[1].path);
    assert_eq!(plan.prune[1].reason, artifacts::retention::PruneReason::Expired);

    let budget_only = artifacts::retention::RetentionPolicy {
        max_total_bytes: Some(0),
        ..artifacts::retention::RetentionPolicy::default()
    };
    let budget_plan = artifacts::retention::plan_pruning(&records, now, budget_only);
    assert_eq!(budget_plan.paths(), vec![&records[2].path]);
}

#[test]
#[should_panic(expected = "duplicate artifact path")]
fn retention_panics_on_duplicate_paths() {
    let layout = artifacts::layout::Layout::for_project("elo").unwrap();
    let now = timestamp(2026, time::Month::December, 12, 12).unwrap();
    let path = layout.run_log("run-dup").unwrap();
    let records = vec![
        artifacts::retention::ArtifactRecord {
            path: path.clone(),
            kind: artifacts::retention::ArtifactKind::Crash { acknowledged_at: None },
            created_at: now,
            size_bytes: 10,
        },
        artifacts::retention::ArtifactRecord {
            path,
            kind: artifacts::retention::ArtifactKind::Log,
            created_at: now - time::Duration::days(60),
            size_bytes: 10,
        },
    ];
    drop(artifacts::retention::plan_pruning(
        &records,
        now,
        artifacts::retention::RetentionPolicy::default(),
    ));
}

#[test]
#[should_panic(expected = "crash acknowledged before creation")]
fn retention_panics_on_acknowledged_before_created() {
    let layout = artifacts::layout::Layout::for_project("elo").unwrap();
    let now = timestamp(2026, time::Month::December, 12, 12).unwrap();
    let records = vec![artifacts::retention::ArtifactRecord {
        path: layout
            .crash_artifact_for_bytes(
                "run-bad-ack",
                "target",
                "a1b2c3d",
                artifacts::libfuzzer::CrashKind::Panic,
                b"x",
            )
            .unwrap(),
        kind: artifacts::retention::ArtifactKind::Crash {
            acknowledged_at: Some(now - time::Duration::days(10)),
        },
        created_at: now - time::Duration::days(5),
        size_bytes: 10,
    }];
    drop(artifacts::retention::plan_pruning(
        &records,
        now,
        artifacts::retention::RetentionPolicy::default(),
    ));
}

#[test]
#[should_panic(expected = "empty group_key")]
fn retention_panics_on_empty_group_key() {
    let layout = artifacts::layout::Layout::for_project("elo").unwrap();
    let now = timestamp(2026, time::Month::December, 12, 12).unwrap();
    let records = vec![artifacts::retention::ArtifactRecord {
        path: layout.mutation_report("run-empty-group").unwrap(),
        kind: artifacts::retention::ArtifactKind::MutationReport { group_key: String::new() },
        created_at: now,
        size_bytes: 10,
    }];
    drop(artifacts::retention::plan_pruning(
        &records,
        now,
        artifacts::retention::RetentionPolicy::default(),
    ));
}

#[test]
fn retention_budget_prunes_logs_then_unprotected_reports_and_stops_at_budget() {
    let layout = artifacts::layout::Layout::for_project("elo").unwrap();
    let now = timestamp(2026, time::Month::December, 12, 12).unwrap();

    let log_old = artifacts::retention::ArtifactRecord {
        path: layout.run_log("run-log-1").unwrap(),
        kind: artifacts::retention::ArtifactKind::Log,
        created_at: now - time::Duration::days(5),
        size_bytes: 400,
    };
    let log_new = artifacts::retention::ArtifactRecord {
        path: layout.run_log("run-log-2").unwrap(),
        kind: artifacts::retention::ArtifactKind::Log,
        created_at: now - time::Duration::days(4),
        size_bytes: 400,
    };
    let rep_oldest = artifacts::retention::ArtifactRecord {
        path: layout.mutation_report("run-rep-1").unwrap(),
        kind: artifacts::retention::ArtifactKind::MutationReport {
            group_key: "elo/lib".to_owned(),
        },
        created_at: now - time::Duration::days(3),
        size_bytes: 400,
    };
    let rep_middle = artifacts::retention::ArtifactRecord {
        path: layout.mutation_report("run-rep-2").unwrap(),
        kind: artifacts::retention::ArtifactKind::MutationReport {
            group_key: "elo/lib".to_owned(),
        },
        created_at: now - time::Duration::days(2),
        size_bytes: 400,
    };
    let rep_protected = artifacts::retention::ArtifactRecord {
        path: layout.mutation_report("run-rep-3").unwrap(),
        kind: artifacts::retention::ArtifactKind::MutationReport {
            group_key: "elo/lib".to_owned(),
        },
        created_at: now - time::Duration::days(1),
        size_bytes: 400,
    };

    let records = vec![
        log_old.clone(),
        log_new.clone(),
        rep_oldest.clone(),
        rep_middle.clone(),
        rep_protected.clone(),
    ];

    let exact_policy = artifacts::retention::RetentionPolicy {
        report_min_keep_per_group: 1,
        max_total_bytes: Some(2_000),
        ..artifacts::retention::RetentionPolicy::default()
    };
    let exact_plan = artifacts::retention::plan_pruning(&records, now, exact_policy);
    assert_eq!(exact_plan.prune, Vec::new());
    assert_eq!(exact_plan.kept_bytes, 2_000);

    let partial_policy = artifacts::retention::RetentionPolicy {
        report_min_keep_per_group: 1,
        max_total_bytes: Some(800),
        ..artifacts::retention::RetentionPolicy::default()
    };
    let partial_plan = artifacts::retention::plan_pruning(&records, now, partial_policy);
    assert_eq!(partial_plan.paths(), vec![&log_old.path, &log_new.path, &rep_oldest.path]);
    assert_eq!(partial_plan.reclaimed_bytes, 1_200);
    assert_eq!(partial_plan.kept_bytes, 800);
    assert!(
        partial_plan.prune.iter().all(|candidate| candidate.reason
            == artifacts::retention::PruneReason::StorageBudgetExceeded)
    );

    let zero_policy = artifacts::retention::RetentionPolicy {
        report_min_keep_per_group: 1,
        max_total_bytes: Some(0),
        ..artifacts::retention::RetentionPolicy::default()
    };
    let zero_plan = artifacts::retention::plan_pruning(&records, now, zero_policy);
    assert_eq!(
        zero_plan.paths(),
        vec![&log_old.path, &log_new.path, &rep_oldest.path, &rep_middle.path]
    );
    assert_eq!(zero_plan.reclaimed_bytes, 1_600);
    assert_eq!(zero_plan.kept_bytes, 400);
}
