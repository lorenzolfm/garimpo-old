fn timestamp(
    year: i32,
    month: time::Month,
    day: u8,
    hour: u8,
    minute: u8,
    second: u8,
) -> Result<time::OffsetDateTime, time::error::ComponentRange> {
    let date = time::Date::from_calendar_date(year, month, day)?;
    Ok(date.with_hms(hour, minute, second)?.assume_utc())
}

fn base_stats() -> artifacts::corpus::CorpusStats {
    artifacts::corpus::CorpusStats {
        project: "elo".to_owned(),
        target: "parse_pgn".to_owned(),
        entry_count: 100,
        total_bytes: 1_024,
        runs_since_last_merge: 1,
        last_minimized_at: None,
    }
}

#[test]
fn policy_validates_exact_bounds_and_serde_deserialization() {
    let default = artifacts::corpus::MinimizationPolicy::default();
    assert_eq!(default.max_runs_since_merge(), artifacts::corpus::DEFAULT_MAX_RUNS_SINCE_MERGE);
    assert_eq!(default.max_entries(), artifacts::corpus::DEFAULT_MAX_ENTRIES);
    assert_eq!(default.max_total_bytes(), artifacts::corpus::DEFAULT_MAX_TOTAL_BYTES);
    assert_eq!(default.min_interval_seconds(), artifacts::corpus::DEFAULT_MIN_INTERVAL_SECONDS);

    let min_valid = artifacts::corpus::MinimizationPolicy::new(1, 1, 1, 0).unwrap();
    assert_eq!(min_valid.max_runs_since_merge(), 1);
    assert_eq!(min_valid.max_entries(), 1);
    assert_eq!(min_valid.max_total_bytes(), 1);
    assert_eq!(min_valid.min_interval_seconds(), 0);

    let max_valid = artifacts::corpus::MinimizationPolicy::new(
        artifacts::corpus::MAX_RUNS_SINCE_MERGE_LIMIT,
        artifacts::corpus::MAX_ENTRIES_LIMIT,
        artifacts::corpus::MAX_TOTAL_BYTES_LIMIT,
        artifacts::corpus::MIN_INTERVAL_SECONDS_LIMIT,
    )
    .unwrap();
    let encoded = serde_json::to_string(&max_valid).unwrap();
    let decoded: artifacts::corpus::MinimizationPolicy = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, max_valid);

    assert_eq!(
        artifacts::corpus::MinimizationPolicy::new(0, 1, 1, 0),
        Err(artifacts::corpus::MinimizationPolicyError::ZeroRunsThreshold),
    );
    assert_eq!(
        artifacts::corpus::MinimizationPolicy::new(
            artifacts::corpus::MAX_RUNS_SINCE_MERGE_LIMIT + 1,
            1,
            1,
            0,
        ),
        Err(artifacts::corpus::MinimizationPolicyError::RunsThresholdTooHigh {
            value: artifacts::corpus::MAX_RUNS_SINCE_MERGE_LIMIT + 1,
            max: artifacts::corpus::MAX_RUNS_SINCE_MERGE_LIMIT,
        }),
    );
    assert_eq!(
        artifacts::corpus::MinimizationPolicy::new(1, 0, 1, 0),
        Err(artifacts::corpus::MinimizationPolicyError::ZeroEntriesThreshold),
    );
    assert_eq!(
        artifacts::corpus::MinimizationPolicy::new(
            1,
            artifacts::corpus::MAX_ENTRIES_LIMIT + 1,
            1,
            0,
        ),
        Err(artifacts::corpus::MinimizationPolicyError::EntriesThresholdTooHigh {
            value: artifacts::corpus::MAX_ENTRIES_LIMIT + 1,
            max: artifacts::corpus::MAX_ENTRIES_LIMIT,
        }),
    );
    assert_eq!(
        artifacts::corpus::MinimizationPolicy::new(1, 1, 0, 0),
        Err(artifacts::corpus::MinimizationPolicyError::ZeroBytesThreshold),
    );
    assert_eq!(
        artifacts::corpus::MinimizationPolicy::new(
            1,
            1,
            artifacts::corpus::MAX_TOTAL_BYTES_LIMIT + 1,
            0,
        ),
        Err(artifacts::corpus::MinimizationPolicyError::BytesThresholdTooHigh {
            value: artifacts::corpus::MAX_TOTAL_BYTES_LIMIT + 1,
            max: artifacts::corpus::MAX_TOTAL_BYTES_LIMIT,
        }),
    );
    assert_eq!(
        artifacts::corpus::MinimizationPolicy::new(
            1,
            1,
            1,
            artifacts::corpus::MIN_INTERVAL_SECONDS_LIMIT + 1,
        ),
        Err(artifacts::corpus::MinimizationPolicyError::IntervalTooLong {
            value: artifacts::corpus::MIN_INTERVAL_SECONDS_LIMIT + 1,
            max: artifacts::corpus::MIN_INTERVAL_SECONDS_LIMIT,
        }),
    );

    let zero_json = r#"{
        "max_runs_since_merge": 0,
        "max_entries": 100,
        "max_total_bytes": 1024,
        "min_interval_seconds": 60
    }"#;
    assert!(serde_json::from_str::<artifacts::corpus::MinimizationPolicy>(zero_json).is_err());

    let unknown_field_json = r#"{
        "max_runs_since_merge": 10,
        "max_entries": 100,
        "max_total_bytes": 1024,
        "min_interval_seconds": 60,
        "extra_field": 1
    }"#;
    assert!(
        serde_json::from_str::<artifacts::corpus::MinimizationPolicy>(unknown_field_json).is_err()
    );

    let zero_cooldown_json = r#"{"cooldown_active":{"remaining_seconds":0}}"#;
    assert!(serde_json::from_str::<artifacts::corpus::SkipReason>(zero_cooldown_json).is_err());

    let valid_cooldown_json = r#"{"cooldown_active":{"remaining_seconds":42}}"#;
    assert_eq!(
        serde_json::from_str::<artifacts::corpus::SkipReason>(valid_cooldown_json).unwrap(),
        artifacts::corpus::SkipReason::CooldownActive {
            remaining_seconds: std::num::NonZeroU64::new(42).unwrap(),
        },
    );
}

#[test]
fn threshold_boundaries_trigger_exact_reasons() {
    let policy = artifacts::corpus::MinimizationPolicy::new(10, 500, 4_096, 3_600).unwrap();
    let now = timestamp(2026, time::Month::December, 12, 12, 0, 0).unwrap();

    let below_all = artifacts::corpus::CorpusStats {
        runs_since_last_merge: 9,
        entry_count: 499,
        total_bytes: 4_095,
        ..base_stats()
    };
    assert_eq!(
        artifacts::corpus::plan_minimization(policy, &below_all, now, "run-001").unwrap(),
        artifacts::corpus::MinimizationDecision::Skip(
            artifacts::corpus::SkipReason::BelowThresholds,
        ),
    );

    let runs_exact =
        artifacts::corpus::CorpusStats { runs_since_last_merge: 10, ..below_all.clone() };
    let decision =
        artifacts::corpus::plan_minimization(policy, &runs_exact, now, "run-001").unwrap();
    let artifacts::corpus::MinimizationDecision::Minimize(plan) = decision else {
        panic!("expected Minimize for exact runs threshold");
    };
    assert_eq!(plan.reasons(), &[artifacts::corpus::MinimizationTrigger::RunsThreshold]);
    assert_eq!(plan.source_corpus_dir().as_str(), "projects/elo/corpus/parse_pgn");
    assert_eq!(plan.staging_corpus_dir().as_str(), "projects/elo/corpus/.merge-run-001-parse_pgn");
    assert_eq!(
        plan.merge_control_file().as_str(),
        "projects/elo/corpus/.merge-run-001-parse_pgn.control",
    );

    let entries_exact = artifacts::corpus::CorpusStats { entry_count: 500, ..below_all.clone() };
    let decision =
        artifacts::corpus::plan_minimization(policy, &entries_exact, now, "run-002").unwrap();
    let artifacts::corpus::MinimizationDecision::Minimize(plan) = decision else {
        panic!("expected Minimize for exact entry count threshold");
    };
    assert_eq!(plan.reasons(), &[artifacts::corpus::MinimizationTrigger::EntryCountThreshold]);

    let bytes_exact = artifacts::corpus::CorpusStats { total_bytes: 4_096, ..below_all.clone() };
    let decision =
        artifacts::corpus::plan_minimization(policy, &bytes_exact, now, "run-003").unwrap();
    let artifacts::corpus::MinimizationDecision::Minimize(plan) = decision else {
        panic!("expected Minimize for exact byte size threshold");
    };
    assert_eq!(plan.reasons(), &[artifacts::corpus::MinimizationTrigger::ByteSizeThreshold]);

    let all_exceeded = artifacts::corpus::CorpusStats {
        runs_since_last_merge: 25,
        entry_count: 1_200,
        total_bytes: 16_384,
        ..base_stats()
    };
    let decision =
        artifacts::corpus::plan_minimization(policy, &all_exceeded, now, "run-004").unwrap();
    let artifacts::corpus::MinimizationDecision::Minimize(plan) = decision else {
        panic!("expected Minimize when all thresholds exceeded");
    };
    assert_eq!(
        plan.reasons(),
        &[
            artifacts::corpus::MinimizationTrigger::RunsThreshold,
            artifacts::corpus::MinimizationTrigger::EntryCountThreshold,
            artifacts::corpus::MinimizationTrigger::ByteSizeThreshold,
        ],
    );
}

#[test]
fn empty_corpus_and_inconsistent_stats_are_handled() {
    let policy = artifacts::corpus::MinimizationPolicy::new(1, 1, 1, 0).unwrap();
    let now = timestamp(2026, time::Month::December, 12, 12, 0, 0).unwrap();

    let empty = artifacts::corpus::CorpusStats {
        entry_count: 0,
        total_bytes: 0,
        runs_since_last_merge: 99,
        ..base_stats()
    };
    assert_eq!(
        artifacts::corpus::plan_minimization(policy, &empty, now, "run-010").unwrap(),
        artifacts::corpus::MinimizationDecision::Skip(artifacts::corpus::SkipReason::EmptyCorpus),
    );

    let inconsistent = artifacts::corpus::CorpusStats {
        entry_count: 0,
        total_bytes: 1,
        runs_since_last_merge: 0,
        ..base_stats()
    };
    assert_eq!(
        artifacts::corpus::plan_minimization(policy, &inconsistent, now, "run-011"),
        Err(artifacts::corpus::MinimizationPlanError::InconsistentStats {
            entry_count: 0,
            total_bytes: 1,
        }),
    );

    let zero_byte_entry = artifacts::corpus::CorpusStats {
        entry_count: 1,
        total_bytes: 0,
        runs_since_last_merge: 1,
        ..base_stats()
    };
    let decision =
        artifacts::corpus::plan_minimization(policy, &zero_byte_entry, now, "run-012").unwrap();
    assert!(matches!(decision, artifacts::corpus::MinimizationDecision::Minimize(_)));
}

#[test]
fn cooldown_enforces_exact_interval_and_rounds_subsecond_remaining_up() {
    let policy = artifacts::corpus::MinimizationPolicy::new(5, 500, 4_096, 3_600).unwrap();
    let last = timestamp(2026, time::Month::December, 12, 10, 0, 0).unwrap();
    let stats = artifacts::corpus::CorpusStats {
        runs_since_last_merge: 5,
        last_minimized_at: Some(last),
        ..base_stats()
    };

    let one_second_short = timestamp(2026, time::Month::December, 12, 10, 59, 59).unwrap();
    assert_eq!(
        artifacts::corpus::plan_minimization(policy, &stats, one_second_short, "run-020").unwrap(),
        artifacts::corpus::MinimizationDecision::Skip(
            artifacts::corpus::SkipReason::CooldownActive {
                remaining_seconds: std::num::NonZeroU64::new(1).unwrap(),
            },
        ),
    );

    let half_second_short = last + time::Duration::milliseconds(3_599_500);
    assert_eq!(
        artifacts::corpus::plan_minimization(policy, &stats, half_second_short, "run-021").unwrap(),
        artifacts::corpus::MinimizationDecision::Skip(
            artifacts::corpus::SkipReason::CooldownActive {
                remaining_seconds: std::num::NonZeroU64::new(1).unwrap(),
            },
        ),
    );

    let exact_elapsed = timestamp(2026, time::Month::December, 12, 11, 0, 0).unwrap();
    let decision =
        artifacts::corpus::plan_minimization(policy, &stats, exact_elapsed, "run-022").unwrap();
    assert!(matches!(decision, artifacts::corpus::MinimizationDecision::Minimize(_)));

    let clock_skew_past = timestamp(2026, time::Month::December, 12, 9, 59, 50).unwrap();
    assert_eq!(
        artifacts::corpus::plan_minimization(policy, &stats, clock_skew_past, "run-023").unwrap(),
        artifacts::corpus::MinimizationDecision::Skip(
            artifacts::corpus::SkipReason::CooldownActive {
                remaining_seconds: std::num::NonZeroU64::new(3_610).unwrap(),
            },
        ),
    );

    let no_cooldown = artifacts::corpus::MinimizationPolicy::new(5, 500, 4_096, 0).unwrap();
    let immediate = artifacts::corpus::plan_minimization(no_cooldown, &stats, last, "run-024");
    assert!(matches!(immediate.unwrap(), artifacts::corpus::MinimizationDecision::Minimize(_)));

    let skewed_zero =
        artifacts::corpus::plan_minimization(no_cooldown, &stats, clock_skew_past, "run-025")
            .unwrap();
    assert_eq!(
        skewed_zero,
        artifacts::corpus::MinimizationDecision::Skip(
            artifacts::corpus::SkipReason::CooldownActive {
                remaining_seconds: std::num::NonZeroU64::new(10).unwrap(),
            },
        ),
    );
}

#[test]
fn invalid_paths_and_overlong_staging_segments_are_rejected_even_when_below_threshold() {
    let policy = artifacts::corpus::MinimizationPolicy::default();
    let now = timestamp(2026, time::Month::December, 12, 12, 0, 0).unwrap();

    let bad_components = [
        "",
        ".",
        "..",
        ".hidden",
        ".merge-sneaky",
        "-leading-dash",
        "a/b",
        "a\\b",
        "has space",
        "has\0nul",
        "has\nnewline",
    ];

    for bad in bad_components {
        let mut stats = base_stats();
        stats.project = bad.to_owned();
        assert!(
            matches!(
                artifacts::corpus::plan_minimization(policy, &stats, now, "run-030"),
                Err(artifacts::corpus::MinimizationPlanError::InvalidPath(_)),
            ),
            "expected invalid project {bad:?} to fail",
        );

        let mut stats = base_stats();
        stats.target = bad.to_owned();
        assert!(
            matches!(
                artifacts::corpus::plan_minimization(policy, &stats, now, "run-030"),
                Err(artifacts::corpus::MinimizationPlanError::InvalidPath(_)),
            ),
            "expected invalid target {bad:?} to fail",
        );

        assert!(
            matches!(
                artifacts::corpus::plan_minimization(policy, &base_stats(), now, bad),
                Err(artifacts::corpus::MinimizationPlanError::InvalidPath(_)),
            ),
            "expected invalid merge_run_id {bad:?} to fail",
        );
    }

    let overhead = artifacts::corpus::STAGING_DIR_PREFIX.len()
        + 1
        + artifacts::corpus::MERGE_CONTROL_SUFFIX.len();
    let max_run_id = "r".repeat(artifacts::layout::SEGMENT_BYTES_MAX - overhead - 4);
    let mut stats = artifacts::corpus::CorpusStats {
        target: "t123".to_owned(),
        runs_since_last_merge: 10,
        ..base_stats()
    };
    let decision = artifacts::corpus::plan_minimization(policy, &stats, now, &max_run_id).unwrap();
    let artifacts::corpus::MinimizationDecision::Minimize(plan) = decision else {
        panic!("expected exact max control segment length to succeed");
    };
    assert_eq!(plan.merge_control_file().file_name().len(), artifacts::layout::SEGMENT_BYTES_MAX);

    stats.target = "t1234".to_owned();
    assert_eq!(
        artifacts::corpus::plan_minimization(policy, &stats, now, &max_run_id),
        Err(artifacts::corpus::MinimizationPlanError::InvalidPath(
            artifacts::layout::PathError::TooLong {
                len: artifacts::layout::SEGMENT_BYTES_MAX + 1,
                max: artifacts::layout::SEGMENT_BYTES_MAX,
            },
        )),
    );
}

#[test]
fn staging_and_control_paths_never_collide_with_source_corpus() {
    let policy = artifacts::corpus::MinimizationPolicy::new(1, 1, 1, 0).unwrap();
    let now = timestamp(2026, time::Month::December, 12, 12, 0, 0).unwrap();

    let mut runner = proptest::test_runner::TestRunner::new(proptest::test_runner::Config {
        failure_persistence: None,
        cases: 128,
        ..proptest::test_runner::Config::default()
    });
    let ident = "[a-zA-Z0-9][a-zA-Z0-9._-]{0,31}";
    let strategy = (ident, ident, ident);
    let result = runner.run(&strategy, |(project, target, run_id)| {
        let stats = artifacts::corpus::CorpusStats {
            project: project.clone(),
            target: target.clone(),
            entry_count: 10,
            total_bytes: 512,
            runs_since_last_merge: 2,
            last_minimized_at: None,
        };
        let decision = artifacts::corpus::plan_minimization(policy, &stats, now, &run_id).unwrap();
        let artifacts::corpus::MinimizationDecision::Minimize(plan) = decision else {
            panic!("expected Minimize");
        };
        let corpus_root =
            artifacts::layout::RelativePath::parse(&format!("projects/{project}/corpus")).unwrap();
        assert_eq!(
            plan.source_corpus_dir().as_str(),
            format!("projects/{project}/corpus/{target}")
        );
        assert_eq!(
            plan.staging_corpus_dir().as_str(),
            format!("projects/{project}/corpus/.merge-{run_id}-{target}"),
        );
        assert_eq!(
            plan.merge_control_file().as_str(),
            format!("projects/{project}/corpus/.merge-{run_id}-{target}.control"),
        );
        assert!(plan.source_corpus_dir().starts_with_dir(&corpus_root));
        assert!(plan.staging_corpus_dir().starts_with_dir(&corpus_root));
        assert!(plan.merge_control_file().starts_with_dir(&corpus_root));
        assert_ne!(plan.source_corpus_dir(), plan.staging_corpus_dir());
        assert_ne!(plan.source_corpus_dir(), plan.merge_control_file());
        assert_ne!(plan.staging_corpus_dir(), plan.merge_control_file());
        assert!(!plan.staging_corpus_dir().starts_with_dir(plan.source_corpus_dir()));
        assert!(!plan.source_corpus_dir().starts_with_dir(plan.staging_corpus_dir()));
        assert!(!plan.merge_control_file().starts_with_dir(plan.source_corpus_dir()));
        assert!(!plan.merge_control_file().starts_with_dir(plan.staging_corpus_dir()));
        Ok(())
    });
    assert!(result.is_ok(), "{result:?}");
}
