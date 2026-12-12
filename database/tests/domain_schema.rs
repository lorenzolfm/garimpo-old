#![expect(clippy::disallowed_types, reason = "integration tests use database_runtime")]

use database::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

const CONNECTION_WAIT_MAX: database::WaitTimeout =
    database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();

const FIXTURES: &str = "
    INSERT INTO admin_users (
      public_id, created_at, email, email_blind_index, created_on_host
    ) VALUES (
      '01a1bb07-9a00-7e5f-8a6b-000000000001', '2026-11-08 12:00:00+00',
      decode(rpad('0001', 66, '0'), 'hex'), decode('0003' || repeat('01', 32), 'hex'),
      'garimpo-7d9f8b6c4-x2k8q'
    );
    INSERT INTO projects (
      public_id, slug, repo_url, default_branch, config_toml, created_at, updated_at
    ) VALUES
      (
        '01a1bb07-9a00-7e5f-8a6b-000000000010', 'elo', 'https://github.com/lorenzolfm/elo',
        'main', '[project]\nslug = \"elo\"\n',
        '2026-11-08 12:00:00+00', '2026-11-08 12:00:00+00'
      ),
      (
        '01a1bb07-9a00-7e5f-8a6b-000000000012', 'other', 'https://github.com/lorenzolfm/other',
        'main', '', '2026-11-08 12:00:00+00', '2026-11-08 12:00:00+00'
      );
    INSERT INTO targets (
      public_id, project_id, name, kind, image, cpu_millicores, memory_mib,
      default_duration_seconds, enabled, created_at, updated_at
    )
    SELECT '01a1bb07-9a00-7e5f-8a6b-000000000020', id, 'compact_size', 'fuzz',
      'ghcr.io/lorenzolfm/elo-fuzz:main', 1000, 1024, 1800, TRUE, created_at, updated_at
    FROM projects WHERE slug = 'elo';
    INSERT INTO targets (
      public_id, project_id, name, kind, image, cpu_millicores, memory_mib,
      default_duration_seconds, enabled, created_at, updated_at
    )
    SELECT '01a1bb07-9a00-7e5f-8a6b-000000000022', id, 'unused_fuzz', 'fuzz',
      'ghcr.io/lorenzolfm/elo-fuzz:main', 1000, 1024, 1800, TRUE, created_at, updated_at
    FROM projects WHERE slug = 'elo';
    INSERT INTO targets (
      public_id, project_id, name, kind, image, cpu_millicores, memory_mib,
      default_duration_seconds, enabled, created_at, updated_at
    )
    SELECT '01a1bb07-9a00-7e5f-8a6b-000000000023', id, 'mutation_suite', 'mutation',
      'ghcr.io/lorenzolfm/elo-mut:main', 1000, 1024, 1800, TRUE, created_at, updated_at
    FROM projects WHERE slug = 'elo';
    INSERT INTO targets (
      public_id, project_id, name, kind, image, cpu_millicores, memory_mib,
      default_duration_seconds, enabled, created_at, updated_at
    )
    SELECT '01a1bb07-9a00-7e5f-8a6b-000000000024', id, 'other_fuzz', 'fuzz',
      'ghcr.io/lorenzolfm/other-fuzz:main', 1000, 1024, 1800, TRUE, created_at, updated_at
    FROM projects WHERE slug = 'other';
    INSERT INTO slots (
      public_id, capacity_unit, project_id, kind, starts_at, ends_at, commit_ref, status,
      created_by_admin_user_id, created_at
    )
    SELECT '01a1bb07-9a00-7e5f-8a6b-000000000030', 'homelab-2-slot-1', projects.id, 'fuzz',
      '2026-11-08 13:00:00+00', '2026-11-08 14:00:00+00', 'main', 'scheduled',
      admin_users.id, '2026-11-08 12:00:00+00'
    FROM projects, admin_users
    WHERE projects.slug = 'elo';
    INSERT INTO runs (
      public_id, slot_id, project_id, kind, commit_sha, status, k8s_job_name, summary_json,
      created_at
    )
    SELECT '01a1bb07-9a00-7e5f-8a6b-000000000040', slots.id, projects.id, 'fuzz',
      '0123456789abcdef0123456789abcdef01234567', 'scheduled', 'garimpo-run-1', '{}'::jsonb,
      '2026-11-08 12:30:00+00'
    FROM slots JOIN projects ON projects.id = slots.project_id;
    INSERT INTO run_targets (run_id, target_id, status, elapsed_seconds, summary_json)
    SELECT runs.id, targets.id, 'pending', 0, '{}'::jsonb
    FROM runs JOIN targets ON targets.name = 'compact_size';
    INSERT INTO run_artifacts (
      public_id, run_id, target_id, kind, relative_path, size_bytes, sha256,
      metadata_json, created_at
    )
    SELECT '01a1bb07-9a00-7e5f-8a6b-000000000050', runs.id, targets.id, 'crash',
      'projects/elo/crashes/crash-1', 128, decode(repeat('ab', 32), 'hex'),
      '{}'::jsonb, '2026-11-08 12:35:00+00'
    FROM runs JOIN targets ON targets.name = 'compact_size'";

async fn setup()
-> Result<(database::testing::TestDatabase, tokio_postgres::Client), tokio_postgres::Error> {
    let test_database = database::testing::test_database().await;
    let (client, connection) =
        tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await?;
    tokio::spawn(connection);
    client.batch_execute(FIXTURES).await?;
    Ok((test_database, client))
}

const REFUSALS: &[(&str, &str, tokio_postgres::error::SqlState)] = &[
    (
        "project slug with uppercase",
        "UPDATE projects SET slug = 'Elo' WHERE slug = 'elo'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "project slug with underscore",
        "UPDATE projects SET slug = 'elo_core' WHERE slug = 'elo'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "duplicate project slug",
        "INSERT INTO projects (
           public_id, slug, repo_url, default_branch, config_toml, created_at, updated_at
         ) VALUES (
           '01a1bb07-9a00-7e5f-8a6b-000000000011', 'elo', 'https://example.com/elo',
           'main', '', '2026-11-08 12:00:00+00', '2026-11-08 12:00:00+00'
         )",
        tokio_postgres::error::SqlState::UNIQUE_VIOLATION,
    ),
    (
        "project updated before created",
        "UPDATE projects SET updated_at = created_at - INTERVAL '1 second' WHERE slug = 'elo'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "project archived before created",
        "UPDATE projects SET archived_at = created_at - INTERVAL '1 second' WHERE slug = 'elo'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "project empty repo_url",
        "UPDATE projects SET repo_url = '' WHERE slug = 'elo'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "target invalid name",
        "UPDATE targets SET name = 'Invalid Name' WHERE name = 'compact_size'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "duplicate target per project",
        "INSERT INTO targets (
           public_id, project_id, name, kind, image, cpu_millicores, memory_mib,
           default_duration_seconds, enabled, created_at, updated_at
         )
         SELECT '01a1bb07-9a00-7e5f-8a6b-000000000021', project_id, name, kind, image,
           cpu_millicores, memory_mib, default_duration_seconds, enabled, created_at, updated_at
         FROM targets WHERE name = 'compact_size'",
        tokio_postgres::error::SqlState::UNIQUE_VIOLATION,
    ),
    (
        "target zero cpu",
        "UPDATE targets SET cpu_millicores = 0 WHERE name = 'compact_size'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "target negative memory",
        "UPDATE targets SET memory_mib = -64 WHERE name = 'compact_size'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "target zero default duration",
        "UPDATE targets SET default_duration_seconds = 0 WHERE name = 'compact_size'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "slot invalid capacity_unit",
        "UPDATE slots SET capacity_unit = 'Homelab_1'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "slot ends_at equals starts_at",
        "UPDATE slots SET ends_at = starts_at",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "slot ends_at before starts_at",
        "UPDATE slots SET ends_at = starts_at - INTERVAL '1 minute'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "slot cancelled without cancelled_at",
        "UPDATE slots SET status = 'cancelled'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "slot active with cancelled_at",
        "UPDATE slots SET status = 'active', cancelled_at = created_at",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "slot cancelled before created",
        "UPDATE slots SET status = 'cancelled', cancelled_at = created_at - INTERVAL '1 second'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "overlapping scheduled slot on same capacity unit",
        "INSERT INTO slots (
           public_id, capacity_unit, project_id, kind, starts_at, ends_at, commit_ref, status,
           created_by_admin_user_id, created_at
         )
         SELECT '01a1bb07-9a00-7e5f-8a6b-000000000031', capacity_unit, project_id, kind,
           '2026-11-08 13:30:00+00', '2026-11-08 14:30:00+00', 'main', 'scheduled',
           created_by_admin_user_id, created_at
         FROM slots",
        tokio_postgres::error::SqlState::EXCLUSION_VIOLATION,
    ),
    (
        "run with slot of another project",
        "INSERT INTO runs (
           public_id, slot_id, project_id, kind, commit_sha, status, finished_at, summary_json,
           created_at
         )
         SELECT '01a1bb07-9a00-7e5f-8a6b-000000000042', slots.id, projects.id, 'fuzz',
           '0123456789abcdef0123456789abcdef01234567', 'failed', slots.created_at, '{}'::jsonb,
           slots.created_at
         FROM slots, projects WHERE projects.slug = 'other'",
        tokio_postgres::error::SqlState::FOREIGN_KEY_VIOLATION,
    ),
    (
        "run with slot of another kind",
        "INSERT INTO runs (
           public_id, slot_id, project_id, kind, commit_sha, status, finished_at, summary_json,
           created_at
         )
         SELECT '01a1bb07-9a00-7e5f-8a6b-000000000043', slots.id, slots.project_id, 'mutation',
           '0123456789abcdef0123456789abcdef01234567', 'failed', slots.created_at, '{}'::jsonb,
           slots.created_at
         FROM slots",
        tokio_postgres::error::SqlState::FOREIGN_KEY_VIOLATION,
    ),
    (
        "run empty commit_sha",
        "UPDATE runs SET commit_sha = ''",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "run non-hex commit_sha",
        "UPDATE runs SET commit_sha = 'not-a-40-hex-commit-sha'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "run uppercase commit_sha",
        "UPDATE runs SET commit_sha = '0123456789ABCDEF0123456789abcdef01234567'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "scheduled run with started_at",
        "UPDATE runs SET started_at = created_at",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "running run without started_at",
        "UPDATE runs SET status = 'running'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "stopping run without stopping_at",
        "UPDATE runs SET status = 'stopping', started_at = created_at",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "completed run without finished_at",
        "UPDATE runs SET status = 'completed', started_at = created_at",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "completed run without started_at",
        "UPDATE runs SET status = 'completed', finished_at = created_at",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "crashed mutation run",
        "UPDATE runs SET slot_id = NULL, kind = 'mutation', status = 'crashed',
           started_at = created_at, finished_at = created_at",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "incomplete fuzz run",
        "UPDATE runs SET kind = 'fuzz', status = 'incomplete',
           started_at = created_at, finished_at = created_at",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "preempted run with stopping_at but no started_at",
        "UPDATE runs SET status = 'preempted', stopping_at = created_at, finished_at = created_at",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "run finished before stopping",
        "UPDATE runs SET status = 'preempted', started_at = created_at,
           stopping_at = created_at + INTERVAL '10 seconds',
           finished_at = created_at + INTERVAL '5 seconds'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "run empty k8s_job_name",
        "UPDATE runs SET k8s_job_name = ''",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "duplicate k8s_job_name across runs",
        "INSERT INTO runs (
           public_id, slot_id, project_id, kind, commit_sha, status, k8s_job_name, summary_json,
           created_at
         )
         SELECT '01a1bb07-9a00-7e5f-8a6b-000000000044', NULL, project_id, kind, commit_sha,
           'scheduled', k8s_job_name, '{}'::jsonb, created_at
         FROM runs",
        tokio_postgres::error::SqlState::UNIQUE_VIOLATION,
    ),
    (
        "run non-object summary_json array",
        "UPDATE runs SET summary_json = '[]'::jsonb",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "run non-object summary_json null",
        "UPDATE runs SET summary_json = 'null'::jsonb",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "second active run for same slot",
        "INSERT INTO runs (
           public_id, slot_id, project_id, kind, commit_sha, status, summary_json, created_at
         )
         SELECT '01a1bb07-9a00-7e5f-8a6b-000000000041', slot_id, project_id, kind, commit_sha,
           'scheduled', '{}'::jsonb, created_at
         FROM runs",
        tokio_postgres::error::SqlState::UNIQUE_VIOLATION,
    ),
    (
        "pending run target with elapsed seconds",
        "UPDATE run_targets SET elapsed_seconds = 1",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "skipped run target with elapsed seconds",
        "UPDATE run_targets SET status = 'skipped', elapsed_seconds = 5",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "run target negative elapsed seconds",
        "UPDATE run_targets SET status = 'running', elapsed_seconds = -1",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "run target non-object summary_json",
        "UPDATE run_targets SET summary_json = '123'::jsonb",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "duplicate run_target per run and target",
        "INSERT INTO run_targets (run_id, target_id, status, elapsed_seconds, summary_json)
         SELECT run_id, target_id, 'pending', 0, '{}'::jsonb FROM run_targets",
        tokio_postgres::error::SqlState::UNIQUE_VIOLATION,
    ),
    (
        "run_target with target from another project",
        "INSERT INTO run_targets (run_id, target_id, status, elapsed_seconds, summary_json)
         SELECT runs.id, targets.id, 'pending', 0, '{}'::jsonb
         FROM runs, targets WHERE targets.name = 'other_fuzz'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "run_target with target of another kind",
        "INSERT INTO run_targets (run_id, target_id, status, elapsed_seconds, summary_json)
         SELECT runs.id, targets.id, 'pending', 0, '{}'::jsonb
         FROM runs, targets WHERE targets.name = 'mutation_suite'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "updating run kind away from its run_targets",
        "UPDATE runs SET slot_id = NULL, kind = 'mutation'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "updating target kind away from its run_targets",
        "UPDATE targets SET kind = 'mutation' WHERE name = 'compact_size'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "crashed mutation run_target",
        "INSERT INTO runs (
           public_id, slot_id, project_id, kind, commit_sha, status, summary_json, created_at
         )
         SELECT '01a1bb07-9a00-7e5f-8a6b-000000000045', NULL, id, 'mutation',
           '0123456789abcdef0123456789abcdef01234567', 'scheduled', '{}'::jsonb, created_at
         FROM projects WHERE slug = 'elo';
         INSERT INTO run_targets (run_id, target_id, status, elapsed_seconds, summary_json)
         SELECT runs.id, targets.id, 'crashed', 1, '{}'::jsonb
         FROM runs, targets
         WHERE runs.public_id = '01a1bb07-9a00-7e5f-8a6b-000000000045'
           AND targets.name = 'mutation_suite'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "non-crash artifact acknowledged",
        "UPDATE run_artifacts SET kind = 'log', acknowledged_at = created_at",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "crash artifact acknowledged before created",
        "UPDATE run_artifacts SET acknowledged_at = created_at - INTERVAL '1 second'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "artifact referencing target not in run_targets",
        "UPDATE run_artifacts SET target_id = (SELECT id FROM targets WHERE name = 'unused_fuzz')",
        tokio_postgres::error::SqlState::FOREIGN_KEY_VIOLATION,
    ),
    (
        "duplicate artifact relative_path in same run",
        "INSERT INTO run_artifacts (
           public_id, run_id, target_id, kind, relative_path, size_bytes, sha256,
           metadata_json, created_at
         )
         SELECT '01a1bb07-9a00-7e5f-8a6b-000000000051', run_id, target_id, 'log',
           relative_path, size_bytes, sha256, '{}'::jsonb, created_at
         FROM run_artifacts",
        tokio_postgres::error::SqlState::UNIQUE_VIOLATION,
    ),
    (
        "artifact non-object metadata_json",
        "UPDATE run_artifacts SET metadata_json = '\"text\"'::jsonb",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "artifact absolute relative_path",
        "UPDATE run_artifacts SET relative_path = '/etc/passwd'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "artifact traversal relative_path",
        "UPDATE run_artifacts SET relative_path = 'projects/../secrets'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "artifact dot segment relative_path",
        "UPDATE run_artifacts SET relative_path = 'projects/./crash-1'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "artifact single dot relative_path",
        "UPDATE run_artifacts SET relative_path = '.'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "artifact double slash relative_path",
        "UPDATE run_artifacts SET relative_path = 'projects//crash-1'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "artifact trailing slash relative_path",
        "UPDATE run_artifacts SET relative_path = 'projects/elo/'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "artifact backslash relative_path",
        r"UPDATE run_artifacts SET relative_path = 'projects\..\secrets'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "artifact newline relative_path",
        "UPDATE run_artifacts SET relative_path = E'projects/elo/crash\\n1'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "artifact delete control char relative_path",
        "UPDATE run_artifacts SET relative_path = E'projects/elo/crash\\x7f'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "artifact over 1024 byte relative_path",
        "UPDATE run_artifacts SET relative_path = repeat('a', 1025)",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "artifact wrong sha256 length",
        "UPDATE run_artifacts SET sha256 = decode('deadbeef', 'hex')",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "artifact negative size_bytes",
        "UPDATE run_artifacts SET size_bytes = -1",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
];

#[tokio::test]
async fn domain_schema_refuses_every_illegal_state() {
    let (_test_database, client) = setup().await.unwrap();
    let mut wrong = Vec::new();
    for &(label, statement, ref expected) in REFUSALS {
        client.batch_execute("BEGIN").await.unwrap();
        let result = client.batch_execute(statement).await;
        client.batch_execute("ROLLBACK").await.unwrap();
        let actual = result.as_ref().err().and_then(|error| error.code());
        if actual != Some(expected) {
            wrong.push(format!("{label}: expected {expected:?}, got {result:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[tokio::test]
async fn unknown_enum_values_are_refused_by_state_checks() {
    let (_test_database, client) = setup().await.unwrap();
    client
        .batch_execute(
            "ALTER TYPE slot_status ADD VALUE 'unknown_slot';
             ALTER TYPE run_status ADD VALUE 'unknown_run';
             ALTER TYPE run_target_status ADD VALUE 'unknown_target';
             ALTER TYPE artifact_kind ADD VALUE 'unknown_artifact';",
        )
        .await
        .unwrap();

    let cases = [
        ("slots_state", "UPDATE slots SET status = 'unknown_slot'"),
        ("runs_state", "UPDATE runs SET status = 'unknown_run'"),
        ("run_targets_state", "UPDATE run_targets SET status = 'unknown_target'"),
        ("run_artifacts_state", "UPDATE run_artifacts SET kind = 'unknown_artifact'"),
    ];
    for (constraint, statement) in cases {
        let refused = client.batch_execute(statement).await.unwrap_err();
        let actual = refused.as_db_error().map(|error| (error.code(), error.constraint()));
        assert_eq!(
            actual,
            Some((&tokio_postgres::error::SqlState::CHECK_VIOLATION, Some(constraint))),
            "{statement}"
        );
    }
}

#[derive(diesel::Queryable, diesel::Selectable)]
#[diesel(table_name = database::schema::projects)]
struct ProjectRow {
    id: database::types::ProjectId,
    slug: database::types::ProjectSlug,
    repo_url: database::types::NonEmptyText,
}

#[derive(diesel::Queryable, diesel::Selectable)]
#[diesel(table_name = database::schema::targets)]
struct TargetRow {
    id: database::types::TargetId,
    name: database::types::TargetName,
    kind: database::types::TestKind,
}

#[derive(diesel::Queryable, diesel::Selectable)]
#[diesel(table_name = database::schema::slots)]
struct SlotRow {
    id: database::types::SlotId,
    capacity_unit: database::types::CapacityUnit,
    status: database::types::SlotStatus,
}

#[derive(diesel::Queryable, diesel::Selectable)]
#[diesel(table_name = database::schema::runs)]
struct RunRow {
    id: database::types::RunId,
    commit_sha: database::types::Commit,
    k8s_job_name: Option<database::types::NonEmptyText>,
    status: database::types::RunStatus,
}

#[derive(diesel::Queryable, diesel::Selectable)]
#[diesel(table_name = database::schema::run_targets)]
struct RunTargetRow {
    id: database::types::RunTargetId,
    status: database::types::RunTargetStatus,
}

#[derive(diesel::Queryable, diesel::Selectable)]
#[diesel(table_name = database::schema::run_artifacts)]
struct RunArtifactRow {
    id: database::types::RunArtifactId,
    kind: database::types::ArtifactKind,
    relative_path: database::types::ArtifactRelativePath,
    sha256: database::types::Sha256Digest,
}

#[tokio::test]
async fn domain_schema_allows_valid_run_lifecycle_and_diesel_type_round_trips() {
    let (test_database, client) = setup().await.unwrap();

    client
        .batch_execute(
            "INSERT INTO slots (
               public_id, capacity_unit, project_id, kind, starts_at, ends_at, commit_ref, status,
               created_by_admin_user_id, created_at
             )
             SELECT '01a1bb07-9a00-7e5f-8a6b-000000000032', capacity_unit, project_id, 'mutation',
               '2026-11-08 14:00:00+00', '2026-11-08 15:00:00+00', 'main', 'scheduled',
               created_by_admin_user_id, created_at
             FROM slots;
             INSERT INTO slots (
               public_id, capacity_unit, project_id, kind, starts_at, ends_at, commit_ref, status,
               created_by_admin_user_id, created_at, cancelled_at
             )
             SELECT '01a1bb07-9a00-7e5f-8a6b-000000000033', capacity_unit, project_id, kind,
               '2026-11-08 13:00:00+00', '2026-11-08 14:00:00+00', 'main', 'cancelled',
               created_by_admin_user_id, created_at, created_at + INTERVAL '1 minute'
             FROM slots WHERE public_id = '01a1bb07-9a00-7e5f-8a6b-000000000030';
             UPDATE runs
               SET status = 'running',
                   started_at = created_at + INTERVAL '5 seconds';
             UPDATE runs
               SET status = 'stopping',
                   stopping_at = started_at + INTERVAL '60 seconds';
             UPDATE runs
               SET status = 'crashed',
                   finished_at = stopping_at + INTERVAL '5 seconds';
             UPDATE run_targets
               SET status = 'crashed',
                   elapsed_seconds = 65;
             UPDATE run_artifacts
               SET acknowledged_at = created_at + INTERVAL '120 seconds';
             INSERT INTO run_artifacts (
               public_id, run_id, target_id, kind, relative_path, size_bytes, sha256,
               metadata_json, created_at
             )
             SELECT '01a1bb07-9a00-7e5f-8a6b-000000000052', id, NULL, 'log',
               'projects/elo/run.log', 64, decode(repeat('cd', 32), 'hex'),
               '{}'::jsonb, created_at
             FROM runs;",
        )
        .await
        .unwrap();

    client
        .batch_execute(
            "INSERT INTO runs (
               public_id, slot_id, project_id, kind, commit_sha, status, finished_at,
               summary_json, created_at
             )
             SELECT '01a1bb07-9a00-7e5f-8a6b-000000000049', NULL, project_id, 'mutation',
               commit_sha, 'preempted', created_at + INTERVAL '1 second', '{}'::jsonb, created_at
             FROM runs",
        )
        .await
        .unwrap();

    let (database, _close) = database_runtime::Database::build_with_budgeting(
        test_database.database_url(),
        database_runtime::PoolOptions::new("test", std::num::NonZeroU16::MIN, CONNECTION_WAIT_MAX),
        database::Budgeting::WhenScoped,
    );

    let slug: database::types::ProjectSlug = "elo".parse().unwrap();
    let (project, target) = database
        .read(async |connection| {
            let project = database::schema::projects::table
                .filter(database::schema::projects::slug.eq(&slug))
                .select(ProjectRow::as_select())
                .load_one(connection)
                .await?;
            let target = database::schema::targets::table
                .filter(database::schema::targets::project_id.eq(project.id))
                .filter(
                    database::schema::targets::name
                        .eq("compact_size".parse::<database::types::TargetName>().unwrap()),
                )
                .select(TargetRow::as_select())
                .load_one(connection)
                .await?;
            Ok((project, target))
        })
        .await
        .unwrap();

    assert_eq!(&*project.slug, "elo");
    assert_eq!(&*project.repo_url, "https://github.com/lorenzolfm/elo");
    assert_eq!(&*target.name, "compact_size");
    assert_eq!(target.kind, database::types::TestKind::Fuzz);

    let (slot, run, run_target) = database
        .read(async |connection| {
            let slot = database::schema::slots::table
                .filter(database::schema::slots::project_id.eq(project.id))
                .filter(database::schema::slots::kind.eq(database::types::TestKind::Fuzz))
                .filter(database::schema::slots::status.eq(database::types::SlotStatus::Scheduled))
                .select(SlotRow::as_select())
                .load_one(connection)
                .await?;
            let run = database::schema::runs::table
                .filter(database::schema::runs::status.eq(database::types::RunStatus::Crashed))
                .select(RunRow::as_select())
                .load_one(connection)
                .await?;
            let run_target = database::schema::run_targets::table
                .filter(database::schema::run_targets::run_id.eq(run.id))
                .filter(database::schema::run_targets::target_id.eq(target.id))
                .filter(
                    database::schema::run_targets::status
                        .eq(database::types::RunTargetStatus::Crashed),
                )
                .select(RunTargetRow::as_select())
                .load_one(connection)
                .await?;
            Ok((slot, run, run_target))
        })
        .await
        .unwrap();

    assert!(*slot.id > 0);
    assert_eq!(&*slot.capacity_unit, "homelab-2-slot-1");
    assert_eq!(slot.status, database::types::SlotStatus::Scheduled);
    assert!(*run.id > 0);
    assert_eq!(run.commit_sha.as_str(), "0123456789abcdef0123456789abcdef01234567");
    assert_eq!(run.k8s_job_name.as_deref(), Some("garimpo-run-1"));
    assert_eq!(run.status, database::types::RunStatus::Crashed);
    assert!(*run_target.id > 0);
    assert_eq!(run_target.status, database::types::RunTargetStatus::Crashed);

    let artifact = database
        .read(async |connection| {
            database::schema::run_artifacts::table
                .filter(database::schema::run_artifacts::run_id.eq(run.id))
                .filter(
                    database::schema::run_artifacts::kind.eq(database::types::ArtifactKind::Crash),
                )
                .select(RunArtifactRow::as_select())
                .load_one(connection)
                .await
        })
        .await
        .unwrap();

    assert!(*artifact.id > 0);
    assert_eq!(artifact.kind, database::types::ArtifactKind::Crash);
    assert_eq!(&*artifact.relative_path, "projects/elo/crashes/crash-1");
    assert_eq!(artifact.sha256.as_bytes(), &[0xab; 32]);
}
