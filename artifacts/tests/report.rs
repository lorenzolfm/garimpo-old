const SAMPLE_COMMIT: &str = "0123456789abcdef0123456789ABCDEF01234567";
const SAMPLE_COMMIT_LOWER: &str = "0123456789abcdef0123456789abcdef01234567";

fn runner() -> proptest::test_runner::TestRunner {
    proptest::test_runner::TestRunner::new(proptest::test_runner::Config {
        failure_persistence: None,
        ..proptest::test_runner::Config::default()
    })
}

fn sample_crash_path(
    target: &str,
    kind: artifacts::libfuzzer::CrashKind,
    digest: &artifacts::layout::Sha256Hex,
) -> Result<artifacts::layout::RelativePath, artifacts::layout::PathError> {
    let layout = artifacts::layout::Layout::for_project("elo")?;
    layout.crash_artifact("run-001", target, SAMPLE_COMMIT_LOWER, kind, digest)
}

fn build_input<'a>(
    target: &str,
    kind: artifacts::libfuzzer::CrashKind,
    error_summary: Option<&str>,
    crash_bytes: &'a [u8],
) -> Result<artifacts::report::CrashReportInput<'a>, String> {
    let sha256 = artifacts::layout::Sha256Hex::digest(crash_bytes);
    let crash_path = sample_crash_path(target, kind, &sha256).map_err(|error| error.to_string())?;
    artifacts::report::CrashReportInput::new(artifacts::report::CrashReportParams {
        project_slug: "elo",
        repo_url: "https://github.com/lorenzolfm/elo",
        commit_sha: SAMPLE_COMMIT,
        target,
        kind,
        sha256: &sha256,
        crash_path: &crash_path,
        error_summary,
        crash_bytes,
    })
    .map_err(|error| error.to_string())
}

fn decode_base64(encoded: &str) -> Result<Vec<u8>, String> {
    if !encoded.len().is_multiple_of(4) {
        return Err(format!("invalid base64 length {}", encoded.len()));
    }
    let bytes = encoded.as_bytes();
    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    for (chunk_idx, chunk) in bytes.as_chunks::<4>().0.iter().enumerate() {
        let is_last = (chunk_idx + 1) * 4 == bytes.len();
        let mut vals = [0_u8; 4];
        let mut pad = 0_usize;
        for (i, &b) in chunk.iter().enumerate() {
            if b == b'=' {
                if !is_last || i < 2 {
                    return Err("misplaced base64 padding".to_owned());
                }
                pad += 1;
                vals[i] = 0;
            } else {
                if pad > 0 {
                    return Err("data after base64 padding".to_owned());
                }
                vals[i] = match b {
                    b'A'..=b'Z' => b - b'A',
                    b'a'..=b'z' => b - b'a' + 26,
                    b'0'..=b'9' => b - b'0' + 52,
                    b'+' => 62,
                    b'/' => 63,
                    _ => return Err(format!("invalid base64 byte {b}")),
                };
            }
        }
        out.push((vals[0] << 2) | (vals[1] >> 4));
        if pad < 2 {
            out.push((vals[1] << 4) | (vals[2] >> 2));
        }
        if pad == 0 {
            out.push((vals[2] << 6) | vals[3]);
        }
    }
    Ok(out)
}

fn parse_rust_byte_literal_from_snippet(snippet: &str) -> Result<Vec<u8>, String> {
    let start_marker = "let input: &[u8] = b\"";
    let Some(marker_idx) = snippet.find(start_marker) else {
        return Err(format!("missing byte literal marker in:\n{snippet}"));
    };
    let rest = &snippet[marker_idx + start_marker.len()..];
    let bytes = rest.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            return Ok(out);
        }
        if b == b'\\' {
            i += 1;
            match bytes.get(i).copied() {
                Some(b'\\') => {
                    out.push(b'\\');
                    i += 1;
                },
                Some(b'"') => {
                    out.push(b'"');
                    i += 1;
                },
                Some(b'n') => {
                    out.push(b'\n');
                    i += 1;
                },
                Some(b'r') => {
                    out.push(b'\r');
                    i += 1;
                },
                Some(b't') => {
                    out.push(b'\t');
                    i += 1;
                },
                Some(b'x') => {
                    let Some(hex_slice) = bytes.get(i + 1..i + 3) else {
                        return Err("truncated hex escape".to_owned());
                    };
                    let hex = std::str::from_utf8(hex_slice).map_err(|error| error.to_string())?;
                    let parsed = u8::from_str_radix(hex, 16).map_err(|error| error.to_string())?;
                    out.push(parsed);
                    i += 3;
                },
                Some(b'\n') => {
                    i += 1;
                    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t' | b'\n') {
                        i += 1;
                    }
                },
                other => return Err(format!("unexpected escape byte {other:?}")),
            }
        } else {
            out.push(b);
            i += 1;
        }
    }
    Err(format!("unterminated byte literal in snippet:\n{snippet}"))
}

fn unquote_posix_single_quoted(quoted: &str) -> Result<String, String> {
    let Some(inner) = quoted.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) else {
        return Err(format!("missing outer single quotes in {quoted}"));
    };
    let mut out = String::new();
    let mut rest = inner;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("'\\''") {
            out.push('\'');
            rest = after;
        } else {
            let mut chars = rest.chars();
            let Some(ch) = chars.next() else {
                return Err("unexpected empty slice".to_owned());
            };
            if ch == '\'' {
                return Err(format!("unescaped single quote in {quoted}"));
            }
            out.push(ch);
            rest = chars.as_str();
        }
    }
    Ok(out)
}

fn assert_balanced_backtick_fences(markdown: &str) {
    let mut active_fence: Option<usize> = None;
    for line in markdown.lines() {
        let leading_ticks = line.bytes().take_while(|&b| b == b'`').count();
        match active_fence {
            None => {
                if leading_ticks >= 3 {
                    active_fence = Some(leading_ticks);
                }
            },
            Some(expected) => {
                if leading_ticks >= expected && line[leading_ticks..].trim().is_empty() {
                    active_fence = None;
                }
            },
        }
    }
    assert_eq!(active_fence, None, "unclosed markdown fence in:\n{markdown}");
}

#[test]
fn crash_report_input_validates_fields_and_normalizes_commit() {
    let bytes = b"abc";
    let sha256 = artifacts::layout::Sha256Hex::digest(bytes);
    let path =
        sample_crash_path("parse_pgn", artifacts::libfuzzer::CrashKind::Panic, &sha256).unwrap();

    let input = artifacts::report::CrashReportInput::new(artifacts::report::CrashReportParams {
        project_slug: "elo",
        repo_url: "https://github.com/lorenzolfm/elo.git",
        commit_sha: SAMPLE_COMMIT,
        target: "parse_pgn",
        kind: artifacts::libfuzzer::CrashKind::Panic,
        sha256: &sha256,
        crash_path: &path,
        error_summary: Some("panicked at src/pgn.rs:42"),
        crash_bytes: bytes,
    })
    .unwrap();

    assert_eq!(input.project_slug(), "elo");
    assert_eq!(input.repo_url(), "https://github.com/lorenzolfm/elo.git");
    assert_eq!(input.commit_sha(), SAMPLE_COMMIT_LOWER);
    assert_eq!(
        input.commit_url(),
        format!("https://github.com/lorenzolfm/elo/commit/{SAMPLE_COMMIT_LOWER}")
    );
    assert_eq!(input.target(), "parse_pgn");
    assert_eq!(input.kind(), artifacts::libfuzzer::CrashKind::Panic);
    assert_eq!(input.sha256(), &sha256);
    assert_eq!(input.crash_path(), &path);
    assert_eq!(input.error_summary(), Some("panicked at src/pgn.rs:42"));
    assert_eq!(input.crash_bytes(), bytes);
    assert_eq!(input.dedup_key(), format!("parse_pgn-panic-{sha256}"));

    for preserved_url in [
        "https://github.com/org/.git",
        "https://github.com/org/..git",
        "https://github.com/org/...git",
    ] {
        let preserved =
            artifacts::report::CrashReportInput::new(artifacts::report::CrashReportParams {
                project_slug: "elo",
                repo_url: preserved_url,
                commit_sha: SAMPLE_COMMIT_LOWER,
                target: "parse_pgn",
                kind: artifacts::libfuzzer::CrashKind::Asan,
                sha256: &sha256,
                crash_path: &path,
                error_summary: Some("   \t\n  "),
                crash_bytes: bytes,
            })
            .unwrap();
        assert_eq!(preserved.commit_url(), format!("{preserved_url}/commit/{SAMPLE_COMMIT_LOWER}"));
        assert_eq!(preserved.error_summary(), None);
    }
}

#[test]
fn crash_report_input_rejects_invalid_fields_and_formats_errors() {
    let bytes = b"abc";
    let sha256 = artifacts::layout::Sha256Hex::digest(bytes);
    let wrong_sha256 = artifacts::layout::Sha256Hex::digest(b"xyz");
    let path =
        sample_crash_path("parse_pgn", artifacts::libfuzzer::CrashKind::Panic, &sha256).unwrap();

    let bad_slug = artifacts::report::CrashReportInput::new(artifacts::report::CrashReportParams {
        project_slug: "../bad",
        repo_url: "https://github.com/lorenzolfm/elo",
        commit_sha: SAMPLE_COMMIT_LOWER,
        target: "parse_pgn",
        kind: artifacts::libfuzzer::CrashKind::Panic,
        sha256: &sha256,
        crash_path: &path,
        error_summary: None,
        crash_bytes: bytes,
    })
    .unwrap_err();
    assert_eq!(bad_slug, artifacts::report::ReportError::InvalidProjectSlug);
    assert!(bad_slug.to_string().contains("project slug"));

    let bad_commit_cases = [
        "0123456",
        &SAMPLE_COMMIT_LOWER[..39],
        &format!("{SAMPLE_COMMIT_LOWER}a"),
        "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz",
    ];
    for commit in bad_commit_cases {
        let err = artifacts::report::CrashReportInput::new(artifacts::report::CrashReportParams {
            project_slug: "elo",
            repo_url: "https://github.com/lorenzolfm/elo",
            commit_sha: commit,
            target: "parse_pgn",
            kind: artifacts::libfuzzer::CrashKind::Panic,
            sha256: &sha256,
            crash_path: &path,
            error_summary: None,
            crash_bytes: bytes,
        })
        .unwrap_err();
        assert_eq!(err, artifacts::report::ReportError::InvalidCommitSha);
        assert!(err.to_string().contains("40"));
    }

    for target in ["", "-bad", "bad-", "a/b", "bad target"] {
        let err = artifacts::report::CrashReportInput::new(artifacts::report::CrashReportParams {
            project_slug: "elo",
            repo_url: "https://github.com/lorenzolfm/elo",
            commit_sha: SAMPLE_COMMIT_LOWER,
            target,
            kind: artifacts::libfuzzer::CrashKind::Panic,
            sha256: &sha256,
            crash_path: &path,
            error_summary: None,
            crash_bytes: bytes,
        })
        .unwrap_err();
        assert_eq!(err, artifacts::report::ReportError::InvalidTarget);
        assert!(err.to_string().contains("target"));
    }

    for unsafe_path_raw in [
        "crashes/nel\u{0085}file",
        "crashes/csi\u{009b}31mfile",
        "crashes/bidi\u{202e}txt",
        "crashes/lri\u{2066}file",
        "crashes/ls\u{2028}file",
        "crashes/ps\u{2029}file",
    ] {
        let unsafe_path = artifacts::layout::RelativePath::parse(unsafe_path_raw).unwrap();
        let err = artifacts::report::CrashReportInput::new(artifacts::report::CrashReportParams {
            project_slug: "elo",
            repo_url: "https://github.com/lorenzolfm/elo",
            commit_sha: SAMPLE_COMMIT_LOWER,
            target: "parse_pgn",
            kind: artifacts::libfuzzer::CrashKind::Panic,
            sha256: &sha256,
            crash_path: &unsafe_path,
            error_summary: None,
            crash_bytes: bytes,
        })
        .unwrap_err();
        assert_eq!(err, artifacts::report::ReportError::InvalidCrashPath, "{unsafe_path_raw:?}");
        assert!(err.to_string().contains("crash path"));
    }

    let mismatch = artifacts::report::CrashReportInput::new(artifacts::report::CrashReportParams {
        project_slug: "elo",
        repo_url: "https://github.com/lorenzolfm/elo",
        commit_sha: SAMPLE_COMMIT_LOWER,
        target: "parse_pgn",
        kind: artifacts::libfuzzer::CrashKind::Panic,
        sha256: &wrong_sha256,
        crash_path: &path,
        error_summary: None,
        crash_bytes: bytes,
    })
    .unwrap_err();
    assert_eq!(
        mismatch,
        artifacts::report::ReportError::DigestMismatch {
            expected: wrong_sha256.clone(),
            actual: sha256.clone(),
        }
    );
    assert!(mismatch.to_string().contains(wrong_sha256.as_str()));
    assert!(mismatch.to_string().contains(sha256.as_str()));

    let max_summary = "e".repeat(artifacts::report::ERROR_SUMMARY_BYTES_MAX);
    assert!(
        artifacts::report::CrashReportInput::new(artifacts::report::CrashReportParams {
            project_slug: "elo",
            repo_url: "https://github.com/lorenzolfm/elo",
            commit_sha: SAMPLE_COMMIT_LOWER,
            target: "parse_pgn",
            kind: artifacts::libfuzzer::CrashKind::Panic,
            sha256: &sha256,
            crash_path: &path,
            error_summary: Some(&max_summary),
            crash_bytes: bytes,
        })
        .is_ok()
    );

    let too_long_summary = "e".repeat(artifacts::report::ERROR_SUMMARY_BYTES_MAX + 1);
    let summary_err =
        artifacts::report::CrashReportInput::new(artifacts::report::CrashReportParams {
            project_slug: "elo",
            repo_url: "https://github.com/lorenzolfm/elo",
            commit_sha: SAMPLE_COMMIT_LOWER,
            target: "parse_pgn",
            kind: artifacts::libfuzzer::CrashKind::Panic,
            sha256: &sha256,
            crash_path: &path,
            error_summary: Some(&too_long_summary),
            crash_bytes: bytes,
        })
        .unwrap_err();
    assert_eq!(
        summary_err,
        artifacts::report::ReportError::ErrorSummaryTooLong {
            len: artifacts::report::ERROR_SUMMARY_BYTES_MAX + 1,
            max: artifacts::report::ERROR_SUMMARY_BYTES_MAX,
        }
    );
    assert!(summary_err.to_string().contains("error summary"));

    let oversized = vec![0_u8; artifacts::report::CRASH_PAYLOAD_BYTES_MAX + 1];
    let payload_err =
        artifacts::report::CrashReportInput::new(artifacts::report::CrashReportParams {
            project_slug: "elo",
            repo_url: "https://github.com/lorenzolfm/elo",
            commit_sha: SAMPLE_COMMIT_LOWER,
            target: "parse_pgn",
            kind: artifacts::libfuzzer::CrashKind::Panic,
            sha256: &sha256,
            crash_path: &path,
            error_summary: None,
            crash_bytes: &oversized,
        })
        .unwrap_err();
    assert_eq!(
        payload_err,
        artifacts::report::ReportError::PayloadTooLarge {
            len: artifacts::report::CRASH_PAYLOAD_BYTES_MAX + 1,
            max: artifacts::report::CRASH_PAYLOAD_BYTES_MAX,
        }
    );
    assert!(payload_err.to_string().contains("crash payload"));
}

#[test]
fn validates_https_repo_urls_strictly() {
    let bytes = b"a";
    let sha256 = artifacts::layout::Sha256Hex::digest(bytes);
    let path =
        sample_crash_path("parse_pgn", artifacts::libfuzzer::CrashKind::Panic, &sha256).unwrap();

    let max_label = "a".repeat(63);
    let max_path = "a".repeat(artifacts::report::REPO_URL_MAX_LEN - "https://example.com/".len());
    for good in [
        "https://github.com/lorenzolfm/elo",
        "https://github.com/lorenzolfm/elo.git",
        "https://git.internal:8443/org/repo",
        "https://git-host.example.com:65535/a/b",
        &format!("https://{max_label}.com/a"),
        &format!("https://example.com/{max_path}"),
    ] {
        assert!(
            artifacts::report::CrashReportInput::new(artifacts::report::CrashReportParams {
                project_slug: "elo",
                repo_url: good,
                commit_sha: SAMPLE_COMMIT_LOWER,
                target: "parse_pgn",
                kind: artifacts::libfuzzer::CrashKind::Panic,
                sha256: &sha256,
                crash_path: &path,
                error_summary: None,
                crash_bytes: bytes,
            })
            .is_ok(),
            "expected valid repo_url {good:?}"
        );
    }

    let over_label = "a".repeat(64);
    let over_path =
        "a".repeat(artifacts::report::REPO_URL_MAX_LEN - "https://example.com/".len() + 1);
    for bad in [
        "http://github.com/org/repo",
        "https://",
        "https://github.com",
        "https://github.com/",
        "https://:",
        "https://github.com:/org/repo",
        "https://github.com:0/org/repo",
        "https://github.com:080/org/repo",
        "https://github.com:+80/org/repo",
        "https://github.com:65536/org/repo",
        "https://github.com:abc/org/repo",
        "https://github.com:80:90/org/repo",
        "https://.github.com/org/repo",
        "https://github.com./org/repo",
        "https://a..b.com/org/repo",
        "https://-bad.com/org/repo",
        "https://bad-.com/org/repo",
        "https://bad_host.com/org/repo",
        "https://user:pass@github.com/org/repo",
        "https://github.com/org//repo",
        "https://github.com/org/./repo",
        "https://github.com/org/../repo",
        "https://github.com/org/repo?token=1",
        "https://github.com/org/repo#frag",
        "https://github.com/org/repo space",
        "https://github.com/org/repo'quote",
        "https://github.com/org/repo\"quote",
        "https://github.com/org/repo<tag>",
        "https://github.com/org/repo>tag",
        "https://github.com/org/repo`tick`",
        "https://github.com/org/repo\\back",
        "https://github.com/org/repo(paren)",
        "https://github.com/org/repo)paren",
        &format!("https://{over_label}.com/a"),
        &format!("https://example.com/{over_path}"),
    ] {
        let err = artifacts::report::CrashReportInput::new(artifacts::report::CrashReportParams {
            project_slug: "elo",
            repo_url: bad,
            commit_sha: SAMPLE_COMMIT_LOWER,
            target: "parse_pgn",
            kind: artifacts::libfuzzer::CrashKind::Panic,
            sha256: &sha256,
            crash_path: &path,
            error_summary: None,
            crash_bytes: bytes,
        })
        .unwrap_err();
        assert_eq!(err, artifacts::report::ReportError::InvalidRepoUrl, "{bad:?}");
        assert!(err.to_string().contains("https://"));
    }
}

#[test]
fn preview_byte_limit_enforces_bounds_and_serde_invariants() {
    assert_eq!(
        artifacts::report::PreviewByteLimit::DEFAULT_PREVIEW.get(),
        artifacts::report::DEFAULT_PREVIEW_BYTES_MAX
    );
    assert_eq!(
        artifacts::report::PreviewByteLimit::DEFAULT_INLINE_TEST.get(),
        artifacts::report::DEFAULT_INLINE_TEST_BYTES_MAX
    );
    assert_eq!(
        artifacts::report::PreviewByteLimit::MAX.get(),
        artifacts::report::PREVIEW_BYTES_HARD_MAX
    );

    let min = artifacts::report::PreviewByteLimit::new(1).unwrap();
    assert_eq!(min.get(), 1);
    let max = artifacts::report::PreviewByteLimit::new(artifacts::report::PREVIEW_BYTES_HARD_MAX)
        .unwrap();
    assert_eq!(max, artifacts::report::PreviewByteLimit::MAX);

    let encoded = serde_json::to_string(&min).unwrap();
    assert_eq!(encoded, "1");
    let decoded: artifacts::report::PreviewByteLimit = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, min);

    for bad_limit in [0, artifacts::report::PREVIEW_BYTES_HARD_MAX + 1] {
        let err = artifacts::report::PreviewByteLimit::new(bad_limit).unwrap_err();
        assert_eq!(
            err,
            artifacts::report::ReportError::InvalidPreviewLimit {
                limit: bad_limit,
                min: 1,
                max: artifacts::report::PREVIEW_BYTES_HARD_MAX,
            }
        );
        assert!(err.to_string().contains("preview byte limit"));
        assert!(
            serde_json::from_str::<artifacts::report::PreviewByteLimit>(&bad_limit.to_string())
                .is_err()
        );
    }
    assert!(serde_json::from_str::<artifacts::report::PreviewByteLimit>("-1").is_err());
    assert!(
        serde_json::from_str::<artifacts::report::PreviewByteLimit>(&u64::MAX.to_string()).is_err()
    );
}

#[test]
fn payload_preview_handles_rfc4648_vectors_hex_dump_truncation_and_serde() {
    let rfc_vectors: [(&[u8], &str); 7] = [
        (b"", ""),
        (b"f", "Zg=="),
        (b"fo", "Zm8="),
        (b"foo", "Zm9v"),
        (b"foob", "Zm9vYg=="),
        (b"fooba", "Zm9vYmE="),
        (b"foobar", "Zm9vYmFy"),
    ];
    for (raw, expected_b64) in rfc_vectors {
        let preview = artifacts::report::format_payload_preview(
            raw,
            artifacts::report::PreviewByteLimit::DEFAULT_PREVIEW,
        );
        assert_eq!(preview.base64(), expected_b64);
        assert_eq!(preview.total_bytes(), u64::try_from(raw.len()).unwrap());
        assert_eq!(preview.shown_bytes(), u64::try_from(raw.len()).unwrap());
        assert!(!preview.is_truncated());

        let json = serde_json::to_string(&preview).unwrap();
        let roundtripped: artifacts::report::PayloadPreview = serde_json::from_str(&json).unwrap();
        assert_eq!(roundtripped, preview);
    }

    let min_limit = artifacts::report::PreviewByteLimit::new(1).unwrap();
    let empty = artifacts::report::format_payload_preview(b"", min_limit);
    assert_eq!(empty.hex_dump(), "");
    assert_eq!(empty.base64(), "");
    assert_eq!(empty.summary(), "0 bytes (empty)");

    let sample = b"\x00\x1f ~abc\x7f\x80\xff01234567";
    let exact_limit = artifacts::report::PreviewByteLimit::new(sample.len()).unwrap();
    let full = artifacts::report::format_payload_preview(sample, exact_limit);
    assert!(!full.is_truncated());
    assert_eq!(full.summary(), "18 bytes (complete)");
    assert_eq!(
        full.hex_dump(),
        "00000000: 00 1f 20 7e 61 62 63 7f  80 ff 30 31 32 33 34 35  |.. ~abc...012345|\n\
         00000010: 36 37                                             |67|"
    );
    assert_eq!(decode_base64(full.base64()).unwrap(), sample);

    let limit_16 = artifacts::report::PreviewByteLimit::new(16).unwrap();
    let truncated = artifacts::report::format_payload_preview(sample, limit_16);
    assert!(truncated.is_truncated());
    assert_eq!(truncated.total_bytes(), 18);
    assert_eq!(truncated.shown_bytes(), 16);
    assert_eq!(truncated.summary(), "showing first 16 of 18 bytes (truncated)");
    assert_eq!(decode_base64(truncated.base64()).unwrap(), &sample[..16]);
    assert_eq!(
        truncated.hex_dump(),
        "00000000: 00 1f 20 7e 61 62 63 7f  80 ff 30 31 32 33 34 35  |.. ~abc...012345|\n\
         ... (truncated: showing 16 of 18 bytes)"
    );

    let max_bytes = vec![b'a'; artifacts::report::PREVIEW_BYTES_HARD_MAX];
    let max_ok = artifacts::report::format_payload_preview(
        &max_bytes,
        artifacts::report::PreviewByteLimit::MAX,
    );
    assert_eq!(
        max_ok.shown_bytes(),
        u64::try_from(artifacts::report::PREVIEW_BYTES_HARD_MAX).unwrap()
    );
    let max_json = serde_json::to_string(&max_ok).unwrap();
    let max_roundtrip: artifacts::report::PayloadPreview = serde_json::from_str(&max_json).unwrap();
    assert_eq!(max_roundtrip, max_ok);

    let over_max_json = format!(
        "{{\"total_bytes\":{},\"shown_bytes\":{},\"hex_dump\":\"x\",\"base64\":\"\"}}",
        artifacts::report::PREVIEW_BYTES_HARD_MAX + 2,
        artifacts::report::PREVIEW_BYTES_HARD_MAX + 2,
    );
    let over_max_err =
        serde_json::from_str::<artifacts::report::PayloadPreview>(&over_max_json).unwrap_err();
    assert!(over_max_err.to_string().contains("PREVIEW_BYTES_HARD_MAX"));

    let invalid_previews = [
        r#"{"total_bytes":5,"shown_bytes":6,"hex_dump":"x","base64":"AAAAAAAA"}"#,
        r#"{"total_bytes":0,"shown_bytes":0,"hex_dump":"x","base64":""}"#,
        r#"{"total_bytes":0,"shown_bytes":0,"hex_dump":"","base64":"AA=="}"#,
        r#"{"total_bytes":5,"shown_bytes":0,"hex_dump":"","base64":""}"#,
        r#"{"total_bytes":1,"shown_bytes":1,"hex_dump":"","base64":"Zg=="}"#,
        r#"{"total_bytes":1,"shown_bytes":1,"hex_dump":"x","base64":"Zg="}"#,
        r#"{"total_bytes":1,"shown_bytes":1,"hex_dump":"x","base64":"Z==="}"#,
        r#"{"total_bytes":1,"shown_bytes":1,"hex_dump":"x","base64":"Zg=a"}"#,
        r#"{"total_bytes":1,"shown_bytes":1,"hex_dump":"x","base64":"Z*=="}"#,
        r#"{"total_bytes":2,"shown_bytes":2,"hex_dump":"x","base64":"Zm8a"}"#,
        r#"{"total_bytes":3,"shown_bytes":3,"hex_dump":"x","base64":"Zm9="}"#,
    ];
    for bad_json in invalid_previews {
        assert!(
            serde_json::from_str::<artifacts::report::PayloadPreview>(bad_json).is_err(),
            "expected invalid PayloadPreview JSON to fail: {bad_json}"
        );
    }

    let non_alnum_b64 = artifacts::report::format_payload_preview(
        b"\xfb\xff\xfe",
        artifacts::report::PreviewByteLimit::DEFAULT_PREVIEW,
    );
    assert!(non_alnum_b64.base64().contains('+'));
    assert!(non_alnum_b64.base64().contains('/'));
    let non_alnum_json = serde_json::to_string(&non_alnum_b64).unwrap();
    let non_alnum_decoded: artifacts::report::PayloadPreview =
        serde_json::from_str(&non_alnum_json).unwrap();
    assert_eq!(non_alnum_decoded, non_alnum_b64);
}

#[test]
fn reproducer_command_quotes_posix_safely_respects_inline_cap_and_serde() {
    let empty_input =
        build_input("parse_pgn", artifacts::libfuzzer::CrashKind::Panic, None, b"").unwrap();
    let empty_cmd = artifacts::report::format_reproducer_command(&empty_input);
    let file_name = empty_input.crash_path().file_name();
    assert_eq!(empty_cmd.run_command(), format!("cargo fuzz run 'parse_pgn' '{file_name}'"));
    assert_eq!(
        empty_cmd.inline_script(),
        Some(
            format!(
                "printf '%s' '' | base64 -d > '{file_name}' && \
                 cargo fuzz run 'parse_pgn' '{file_name}'"
            )
            .as_str(),
        )
    );
    assert_eq!(empty_cmd.preferred(), empty_cmd.inline_script().unwrap());

    let cmd_json = serde_json::to_string(&empty_cmd).unwrap();
    let cmd_roundtrip: artifacts::report::ReproducerCommand =
        serde_json::from_str(&cmd_json).unwrap();
    assert_eq!(cmd_roundtrip, empty_cmd);

    for bad_cmd in [
        r#"{"run_command":"","inline_script":null}"#,
        r#"{"run_command":"cargo fuzz run 'a' 'b'","inline_script":""}"#,
    ] {
        assert!(
            serde_json::from_str::<artifacts::report::ReproducerCommand>(bad_cmd).is_err(),
            "expected invalid ReproducerCommand JSON to fail: {bad_cmd}"
        );
    }

    let bytes = b"crash!";
    let sha256 = artifacts::layout::Sha256Hex::digest(bytes);
    let weird_path =
        artifacts::layout::RelativePath::parse("crashes/it's $(rm -rf tmp); `id`").unwrap();
    let weird_input =
        artifacts::report::CrashReportInput::new(artifacts::report::CrashReportParams {
            project_slug: "elo",
            repo_url: "https://github.com/lorenzolfm/elo",
            commit_sha: SAMPLE_COMMIT_LOWER,
            target: "parse-pgn",
            kind: artifacts::libfuzzer::CrashKind::Crash,
            sha256: &sha256,
            crash_path: &weird_path,
            error_summary: None,
            crash_bytes: bytes,
        })
        .unwrap();
    let weird_cmd = artifacts::report::format_reproducer_command(&weird_input);
    assert_eq!(
        weird_cmd.run_command(),
        "cargo fuzz run 'parse-pgn' 'it'\\''s $(rm -rf tmp); `id`'"
    );
    assert_eq!(
        weird_cmd.inline_script(),
        Some(
            "printf '%s' 'Y3Jhc2gh' | base64 -d > 'it'\\''s $(rm -rf tmp); `id`' && \
             cargo fuzz run 'parse-pgn' 'it'\\''s $(rm -rf tmp); `id`'"
        )
    );

    let dash_path = artifacts::layout::RelativePath::parse("crashes/-evil-flag").unwrap();
    let dash_input =
        artifacts::report::CrashReportInput::new(artifacts::report::CrashReportParams {
            project_slug: "elo",
            repo_url: "https://github.com/lorenzolfm/elo",
            commit_sha: SAMPLE_COMMIT_LOWER,
            target: "parse_pgn",
            kind: artifacts::libfuzzer::CrashKind::Panic,
            sha256: &sha256,
            crash_path: &dash_path,
            error_summary: None,
            crash_bytes: bytes,
        })
        .unwrap();
    let dash_cmd = artifacts::report::format_reproducer_command(&dash_input);
    assert_eq!(dash_cmd.run_command(), "cargo fuzz run 'parse_pgn' './-evil-flag'");

    let exact_cap = artifacts::report::PreviewByteLimit::new(bytes.len()).unwrap();
    let exact_fit = artifacts::report::format_reproducer_command_with_limit(&dash_input, exact_cap);
    assert!(exact_fit.inline_script().is_some());

    let small_cap = artifacts::report::PreviewByteLimit::new(bytes.len() - 1).unwrap();
    let over_cap = artifacts::report::format_reproducer_command_with_limit(&dash_input, small_cap);
    assert_eq!(over_cap.inline_script(), None);
    assert_eq!(over_cap.preferred(), over_cap.run_command());
}

#[test]
fn github_issue_renders_all_sections_and_handles_escaping_and_truncation() {
    let bytes = b"hello crash";
    let input = build_input(
        "parse_pgn",
        artifacts::libfuzzer::CrashKind::Panic,
        Some("thread 'main' panicked at src/pgn.rs:10:5:\nindex out of bounds"),
        bytes,
    )
    .unwrap();
    let issue = artifacts::report::render_github_issue(&input);
    let issue_again = artifacts::report::render_github_issue(&input);
    assert_eq!(issue, issue_again);

    let sha_prefix = &input.sha256().as_str()[..artifacts::report::SHA256_PREFIX_LEN];
    assert_eq!(issue.title, format!("fuzz(parse_pgn): panic ({sha_prefix})"));
    assert_eq!(issue.dedup_key, input.dedup_key());
    assert!(issue.body.contains("- **Project:** `elo`\n"));
    assert!(issue.body.contains("- **Target:** `parse_pgn`\n"));
    assert!(issue.body.contains("- **Kind:** `panic`\n"));
    assert!(issue.body.contains(&format!(
        "- **Commit:** [`{SAMPLE_COMMIT_LOWER}`]\
         (https://github.com/lorenzolfm/elo/commit/{SAMPLE_COMMIT_LOWER})\n"
    )));
    assert!(issue.body.contains(&format!("- **SHA-256:** `{}`\n", input.sha256())));
    assert!(issue.body.contains(&format!("- **Dedup key:** `{}`\n", input.dedup_key())));
    assert!(issue.body.contains("### Error Summary\n\n```text\n"));
    assert!(issue.body.contains("index out of bounds\n```\n"));
    assert!(issue.body.contains("### Reproducer\n\n```sh\nprintf '%s' 'aGVsbG8gY3Jhc2g='"));
    assert!(issue.body.contains(
        "### Payload (Base64)\n\n11 bytes (complete)\n\n```text\naGVsbG8gY3Jhc2g=\n```\n"
    ));
    assert_balanced_backtick_fences(&issue.body);

    let empty_input =
        build_input("parse_pgn", artifacts::libfuzzer::CrashKind::Oom, None, b"").unwrap();
    let empty_issue = artifacts::report::render_github_issue(&empty_input);
    assert!(!empty_issue.body.contains("### Error Summary"));
    assert!(empty_issue.body.contains("### Payload (Base64)\n\n0 bytes (empty)\n"));
    assert!(!empty_issue.body.contains("0 bytes (empty)\n\n```"));
    assert_balanced_backtick_fences(&empty_issue.body);

    let large = vec![0x42_u8; 32];
    let large_input =
        build_input("parse_pgn", artifacts::libfuzzer::CrashKind::Timeout, None, &large).unwrap();
    let exact_issue = artifacts::report::render_github_issue_with_limit(
        &large_input,
        artifacts::report::PreviewByteLimit::new(large.len()).unwrap(),
    );
    assert!(!exact_issue.body.contains("Payload exceeds inline limit"));
    assert!(exact_issue.body.contains("base64 -d"));
    assert!(exact_issue.body.contains("32 bytes (complete)"));
    assert_balanced_backtick_fences(&exact_issue.body);

    let limit_16 = artifacts::report::PreviewByteLimit::new(16).unwrap();
    let truncated_issue = artifacts::report::render_github_issue_with_limit(&large_input, limit_16);
    assert!(
        truncated_issue
            .body
            .contains("Payload exceeds inline limit (16 bytes); download the crash artifact first")
    );
    assert!(!truncated_issue.body.contains("base64 -d"));
    assert!(truncated_issue.body.contains("showing first 16 of 32 bytes (truncated)"));
    assert_balanced_backtick_fences(&truncated_issue.body);
}

#[test]
fn github_issue_sanitizes_control_chars_and_avoids_markdown_fence_collisions() {
    let bytes = b"payload";
    let sha256 = artifacts::layout::Sha256Hex::digest(bytes);
    let tick_path = artifacts::layout::RelativePath::parse("crashes/```weird```/ `file` ").unwrap();
    let hostile_summary = "line1\r\nline2\rline3\twith\x00nul\x1b[31mred\x7fdel\
                           \u{0085}nel\u{2028}ls\u{2029}ps\u{202e}bidi\n````\nstill inside\n";

    let input = artifacts::report::CrashReportInput::new(artifacts::report::CrashReportParams {
        project_slug: "elo",
        repo_url: "https://github.com/lorenzolfm/elo",
        commit_sha: SAMPLE_COMMIT_LOWER,
        target: "parse_pgn",
        kind: artifacts::libfuzzer::CrashKind::Asan,
        sha256: &sha256,
        crash_path: &tick_path,
        error_summary: Some(hostile_summary),
        crash_bytes: bytes,
    })
    .unwrap();

    let issue = artifacts::report::render_github_issue(&input);
    assert!(issue.body.contains("`````text\n"));
    assert!(issue.body.contains(
        "line1\nline2\nline3\twith\\x00nul\\x1b[31mred\\x7fdel\
         \\u{0085}nel\\u{2028}ls\\u{2029}ps\\u{202e}bidi\n\
         ````\nstill inside\n`````\n"
    ));
    assert!(!issue.body.contains('\r'));
    assert!(!issue.body.contains('\x00'));
    assert!(!issue.body.contains('\x1b'));
    assert!(!issue.body.contains('\x7f'));
    assert!(!issue.body.contains('\u{0085}'));
    assert!(!issue.body.contains('\u{2028}'));
    assert!(!issue.body.contains('\u{2029}'));
    assert!(!issue.body.contains('\u{202e}'));
    assert!(issue.body.contains("- **Artifact:** ````crashes/```weird```/ `file` ````\n"));
    assert_balanced_backtick_fences(&issue.body);

    for (raw_path, expected_artifact_line) in [
        ("`lead", "- **Artifact:** `` `lead ``\n"),
        ("trail`", "- **Artifact:** `` trail` ``\n"),
        (" spaced ", "- **Artifact:** `  spaced  `\n"),
        ("  ", "- **Artifact:** `  `\n"),
    ] {
        let custom_path = artifacts::layout::RelativePath::parse(raw_path).unwrap();
        let custom_input =
            artifacts::report::CrashReportInput::new(artifacts::report::CrashReportParams {
                project_slug: "elo",
                repo_url: "https://github.com/lorenzolfm/elo",
                commit_sha: SAMPLE_COMMIT_LOWER,
                target: "parse_pgn",
                kind: artifacts::libfuzzer::CrashKind::Panic,
                sha256: &sha256,
                crash_path: &custom_path,
                error_summary: None,
                crash_bytes: bytes,
            })
            .unwrap();
        let custom_issue = artifacts::report::render_github_issue(&custom_input);
        assert!(custom_issue.body.contains(expected_artifact_line), "{raw_path:?}");
    }
}

#[test]
fn regression_test_derives_valid_snake_case_identifiers_and_literals() {
    let bytes = b"hi\\\n\r\t\"\x00\x7f\xff";
    let digest = artifacts::layout::Sha256Hex::digest(bytes);
    let sha_prefix = &digest.as_str()[..artifacts::report::SHA256_PREFIX_LEN];

    let target_cases = [
        ("parse-pgn", "parse_pgn", "parse_pgn"),
        ("ParsePgn", "parse_pgn", "parse_pgn"),
        ("PGNParser", "pgn_parser", "pgn_parser"),
        ("A-Bc", "a_bc", "a_bc"),
        ("parse.v2--target", "parse_v2_target", "parse_v2_target"),
        ("123target", "123target", "fuzz_target"),
        ("match", "match", "fuzz_target"),
        ("___", "target", "target"),
    ];
    for (target, expected_seg, expected_call) in target_cases {
        let input =
            build_input(target, artifacts::libfuzzer::CrashKind::SlowUnit, None, bytes).unwrap();
        let expected_name = format!("regression_{expected_seg}_slow_unit_{sha_prefix}");
        assert_eq!(artifacts::report::regression_test_name(&input), expected_name);
        let snippet = artifacts::report::render_regression_test(&input);
        assert!(snippet.contains(&format!("#[test]\nfn {expected_name}() {{\n")));
        assert!(
            snippet.contains("    let input: &[u8] = b\"hi\\\\\\n\\r\\t\\\"\\x00\\x7f\\xff\";\n")
        );
        assert!(snippet.contains(&format!("    {expected_call}(input);\n")));
        assert_eq!(parse_rust_byte_literal_from_snippet(&snippet).unwrap(), bytes);
    }

    let empty_input =
        build_input("parse_pgn", artifacts::libfuzzer::CrashKind::Leak, None, b"").unwrap();
    let empty_snippet = artifacts::report::render_regression_test(&empty_input);
    assert!(empty_snippet.contains("    let input: &[u8] = b\"\";\n"));

    let single_line_max_bytes = [b'a'; 64];
    let single_line_input = build_input(
        "parse_pgn",
        artifacts::libfuzzer::CrashKind::Panic,
        None,
        &single_line_max_bytes,
    )
    .unwrap();
    let single_line_snippet = artifacts::report::render_regression_test(&single_line_input);
    assert!(
        single_line_snippet.contains(&format!("    let input: &[u8] = b\"{}\";\n", "a".repeat(64)))
    );
    assert!(!single_line_snippet.contains("\\\n"));

    let mut multiline_bytes = vec![b' '; 1];
    multiline_bytes.extend_from_slice(&[b'a'; 60]);
    multiline_bytes.push(b' ');
    multiline_bytes.extend_from_slice(b"tail");
    let multiline_input =
        build_input("parse_pgn", artifacts::libfuzzer::CrashKind::Panic, None, &multiline_bytes)
            .unwrap();
    let multiline_snippet = artifacts::report::render_regression_test(&multiline_input);
    assert!(multiline_snippet.contains("b\"\\\n        \\x20"));
    assert!(multiline_snippet.contains("\\\n        \\x20tail\""));
    assert!(multiline_snippet.lines().all(|line| line.len() <= 100));
    assert_eq!(parse_rust_byte_literal_from_snippet(&multiline_snippet).unwrap(), multiline_bytes);

    let exact_limit = artifacts::report::PreviewByteLimit::new(multiline_bytes.len()).unwrap();
    let exact_inline =
        artifacts::report::render_regression_test_with_limit(&multiline_input, exact_limit);
    assert!(!exact_inline.contains("include_bytes!"));

    let sha256 = artifacts::layout::Sha256Hex::digest(&multiline_bytes);
    let quoted_path = artifacts::layout::RelativePath::parse("crashes/weird\"name.bin").unwrap();
    let large_input =
        artifacts::report::CrashReportInput::new(artifacts::report::CrashReportParams {
            project_slug: "elo",
            repo_url: "https://github.com/lorenzolfm/elo",
            commit_sha: SAMPLE_COMMIT_LOWER,
            target: "parse_pgn",
            kind: artifacts::libfuzzer::CrashKind::Panic,
            sha256: &sha256,
            crash_path: &quoted_path,
            error_summary: None,
            crash_bytes: &multiline_bytes,
        })
        .unwrap();
    let small_limit = artifacts::report::PreviewByteLimit::new(multiline_bytes.len() - 1).unwrap();
    let include_snippet =
        artifacts::report::render_regression_test_with_limit(&large_input, small_limit);
    assert!(
        include_snippet.contains("    let input: &[u8] = include_bytes!(\"weird\\\"name.bin\");\n")
    );
}

#[test]
fn property_payload_preview_and_byte_literal_roundtrip_arbitrary_bytes() {
    let mut test_runner = runner();
    let strategy =
        (proptest::collection::vec(proptest::arbitrary::any::<u8>(), 0..=260), 1_usize..=128_usize);
    test_runner
        .run(&strategy, |(bytes, cap)| {
            let limit = artifacts::report::PreviewByteLimit::new(cap).unwrap();
            let preview = artifacts::report::format_payload_preview(&bytes, limit);
            let expected_shown = bytes.len().min(cap);
            proptest::prop_assert_eq!(preview.total_bytes(), u64::try_from(bytes.len()).unwrap());
            proptest::prop_assert_eq!(
                preview.shown_bytes(),
                u64::try_from(expected_shown).unwrap()
            );
            proptest::prop_assert_eq!(preview.is_truncated(), bytes.len() > cap);
            proptest::prop_assert_eq!(
                decode_base64(preview.base64()).unwrap(),
                &bytes[..expected_shown]
            );
            proptest::prop_assert!(
                preview.hex_dump().bytes().all(|b| b == b'\n' || (0x20..=0x7e).contains(&b))
            );

            let input =
                build_input("parse_pgn", artifacts::libfuzzer::CrashKind::Panic, None, &bytes)
                    .unwrap();
            let snippet = artifacts::report::render_regression_test(&input);
            proptest::prop_assert_eq!(
                parse_rust_byte_literal_from_snippet(&snippet).unwrap(),
                bytes
            );
            proptest::prop_assert!(snippet.lines().all(|line| line.len() <= 100));
            Ok(())
        })
        .unwrap();
}

#[test]
fn property_github_issue_and_posix_quoting_handle_hostile_inputs_safely() {
    let mut test_runner = runner();
    let strategy = (
        proptest::string::string_regex("[A-Za-z0-9_][A-Za-z0-9._-]{0,24}[A-Za-z0-9_.]").unwrap(),
        proptest::string::string_regex(
            "[\\x00-\\x7f\u{0085}\u{2028}\u{202e}`~'\"\\r\\n\\t]{0,200}",
        )
        .unwrap(),
        proptest::string::string_regex("[A-Za-z0-9'\"` $();|&_-]{1,40}").unwrap(),
    );
    test_runner
        .run(&strategy, |(target, summary, file_name)| {
            let bytes = b"prop";
            let sha256 = artifacts::layout::Sha256Hex::digest(bytes);
            let path =
                artifacts::layout::RelativePath::parse(&format!("crashes/{file_name}")).unwrap();
            let input =
                artifacts::report::CrashReportInput::new(artifacts::report::CrashReportParams {
                    project_slug: "elo",
                    repo_url: "https://github.com/lorenzolfm/elo",
                    commit_sha: SAMPLE_COMMIT_LOWER,
                    target: &target,
                    kind: artifacts::libfuzzer::CrashKind::Crash,
                    sha256: &sha256,
                    crash_path: &path,
                    error_summary: Some(&summary),
                    crash_bytes: bytes,
                })
                .unwrap();

            let issue = artifacts::report::render_github_issue(&input);
            assert_balanced_backtick_fences(&issue.body);
            let all_safe = issue.body.chars().all(|ch| {
                ch == '\n'
                    || ch == '\t'
                    || (!ch.is_control() && !matches!(ch, '\u{2028}' | '\u{2029}' | '\u{202e}'))
            });
            proptest::prop_assert!(all_safe);

            let quoted = artifacts::report::posix_single_quote(&file_name);
            proptest::prop_assert_eq!(unquote_posix_single_quoted(&quoted).unwrap(), file_name);

            let fn_name = artifacts::report::regression_test_name(&input);
            proptest::prop_assert!(fn_name.starts_with("regression_"));
            proptest::prop_assert!(!fn_name.ends_with('_'));
            proptest::prop_assert!(!fn_name.contains("__"));
            Ok(())
        })
        .unwrap();
}
