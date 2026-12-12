CREATE TYPE test_kind AS ENUM (
  'fuzz',
  'mutation'
);

CREATE TYPE slot_status AS ENUM (
  'scheduled',
  'active',
  'completed',
  'cancelled'
);

CREATE TYPE run_status AS ENUM (
  'scheduled',
  'running',
  'stopping',
  'completed',
  'crashed',
  'incomplete',
  'preempted',
  'failed'
);

CREATE TYPE run_target_status AS ENUM (
  'pending',
  'running',
  'completed',
  'crashed',
  'preempted',
  'skipped',
  'failed'
);

CREATE TYPE artifact_kind AS ENUM (
  'crash',
  'corpus_summary',
  'mutation_report',
  'log'
);

CREATE DOMAIN project_slug AS TEXT
  CONSTRAINT project_slug_kebab_case CHECK (
    VALUE ~ '^[a-z0-9]+(-[a-z0-9]+)*$' AND octet_length(VALUE) <= 64
  );

CREATE DOMAIN target_name AS TEXT
  CONSTRAINT target_name_words CHECK (
    VALUE ~ '^[a-z0-9]+([_-][a-z0-9]+)*$' AND octet_length(VALUE) <= 64
  );

CREATE TABLE projects (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT projects_public_id_unique UNIQUE,
  slug project_slug NOT NULL CONSTRAINT projects_slug_unique UNIQUE,
  repo_url non_empty_text NOT NULL,
  default_branch non_empty_text NOT NULL,
  config_toml TEXT NOT NULL,
  created_at TIMESTAMPTZ NOT NULL,
  updated_at TIMESTAMPTZ NOT NULL,
  archived_at TIMESTAMPTZ,
  CONSTRAINT projects_updated_after_created CHECK (updated_at >= created_at),
  CONSTRAINT projects_archived_after_created CHECK (archived_at >= created_at),
  CONSTRAINT projects_timestamps_finite CHECK (
    isfinite(created_at)
    AND isfinite(updated_at)
    AND (archived_at IS NULL OR isfinite(archived_at))
  )
);

CREATE TABLE targets (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT targets_public_id_unique UNIQUE,
  project_id BIGINT NOT NULL REFERENCES projects (id) ON DELETE RESTRICT,
  name target_name NOT NULL,
  kind test_kind NOT NULL,
  image non_empty_text NOT NULL,
  cpu_millicores positive_integer NOT NULL,
  memory_mib positive_integer NOT NULL,
  default_duration_seconds positive_integer NOT NULL,
  enabled BOOLEAN NOT NULL,
  created_at TIMESTAMPTZ NOT NULL,
  updated_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT targets_project_name_unique UNIQUE (project_id, name),
  CONSTRAINT targets_updated_after_created CHECK (updated_at >= created_at),
  CONSTRAINT targets_timestamps_finite CHECK (
    isfinite(created_at) AND isfinite(updated_at)
  )
);

CREATE TABLE slots (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT slots_public_id_unique UNIQUE,
  capacity_unit project_slug NOT NULL,
  project_id BIGINT NOT NULL REFERENCES projects (id) ON DELETE RESTRICT,
  kind test_kind NOT NULL,
  starts_at TIMESTAMPTZ NOT NULL,
  ends_at TIMESTAMPTZ NOT NULL,
  commit_ref non_empty_text NOT NULL,
  status slot_status NOT NULL,
  created_by_admin_user_id INTEGER NOT NULL REFERENCES admin_users (id) ON DELETE RESTRICT,
  created_at TIMESTAMPTZ NOT NULL,
  cancelled_at TIMESTAMPTZ,
  CONSTRAINT slots_window_ordered CHECK (ends_at > starts_at),
  CONSTRAINT slots_cancelled_matches_status CHECK (
    (status = 'cancelled') = (cancelled_at IS NOT NULL)
  ),
  CONSTRAINT slots_cancelled_after_created CHECK (cancelled_at >= created_at),
  CONSTRAINT slots_timestamps_finite CHECK (
    isfinite(starts_at)
    AND isfinite(ends_at)
    AND isfinite(created_at)
    AND (cancelled_at IS NULL OR isfinite(cancelled_at))
  )
);

CREATE TABLE runs (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT runs_public_id_unique UNIQUE,
  slot_id BIGINT REFERENCES slots (id) ON DELETE RESTRICT,
  project_id BIGINT NOT NULL REFERENCES projects (id) ON DELETE RESTRICT,
  kind test_kind NOT NULL,
  commit_sha TEXT NOT NULL,
  status run_status NOT NULL,
  k8s_job_name TEXT,
  started_at TIMESTAMPTZ,
  stopping_at TIMESTAMPTZ,
  finished_at TIMESTAMPTZ,
  summary_json JSONB NOT NULL,
  created_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT runs_state CHECK (
    CASE status
      WHEN 'scheduled' THEN
        started_at IS NULL AND stopping_at IS NULL AND finished_at IS NULL
      WHEN 'running' THEN
        started_at IS NOT NULL AND stopping_at IS NULL AND finished_at IS NULL
      WHEN 'stopping' THEN
        started_at IS NOT NULL AND stopping_at IS NOT NULL AND finished_at IS NULL
      WHEN 'completed' THEN
        started_at IS NOT NULL AND finished_at IS NOT NULL
      WHEN 'crashed' THEN
        kind = 'fuzz' AND started_at IS NOT NULL AND finished_at IS NOT NULL
      WHEN 'incomplete' THEN
        kind = 'mutation' AND started_at IS NOT NULL AND finished_at IS NOT NULL
      WHEN 'preempted' THEN
        finished_at IS NOT NULL AND (stopping_at IS NULL OR started_at IS NOT NULL)
      WHEN 'failed' THEN
        finished_at IS NOT NULL AND (stopping_at IS NULL OR started_at IS NOT NULL)
      ELSE FALSE
    END
  ),
  CONSTRAINT runs_timestamps_ordered CHECK (
    isfinite(created_at)
    AND (started_at IS NULL OR (isfinite(started_at) AND started_at >= created_at))
    AND (stopping_at IS NULL OR (isfinite(stopping_at) AND stopping_at >= started_at))
    AND (
      finished_at IS NULL OR (
        isfinite(finished_at)
        AND finished_at >= created_at
        AND (started_at IS NULL OR finished_at >= started_at)
        AND (stopping_at IS NULL OR finished_at >= stopping_at)
      )
    )
  ),
  CONSTRAINT runs_k8s_job_name_not_empty CHECK (
    k8s_job_name IS NULL OR length(k8s_job_name) > 0
  )
);

CREATE TABLE run_targets (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  run_id BIGINT NOT NULL REFERENCES runs (id) ON DELETE RESTRICT,
  target_id BIGINT NOT NULL REFERENCES targets (id) ON DELETE RESTRICT,
  status run_target_status NOT NULL,
  elapsed_seconds non_negative_integer NOT NULL,
  summary_json JSONB NOT NULL,
  CONSTRAINT run_targets_run_target_unique UNIQUE (run_id, target_id),
  CONSTRAINT run_targets_unstarted_zero_elapsed CHECK (
    status NOT IN ('pending', 'skipped') OR elapsed_seconds = 0
  )
);

CREATE TABLE run_artifacts (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT run_artifacts_public_id_unique UNIQUE,
  run_id BIGINT NOT NULL REFERENCES runs (id) ON DELETE RESTRICT,
  target_id BIGINT REFERENCES targets (id) ON DELETE RESTRICT,
  kind artifact_kind NOT NULL,
  relative_path non_empty_text NOT NULL,
  size_bytes non_negative_bigint NOT NULL,
  sha256 sha256 NOT NULL,
  metadata_json JSONB NOT NULL,
  acknowledged_at TIMESTAMPTZ,
  created_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT run_artifacts_only_crashes_acknowledged CHECK (
    acknowledged_at IS NULL OR kind = 'crash'
  ),
  CONSTRAINT run_artifacts_acknowledged_after_created CHECK (acknowledged_at >= created_at),
  CONSTRAINT run_artifacts_relative_path_safe CHECK (
    relative_path NOT LIKE '/%' AND relative_path !~ '(^|/)\.\.(/|$)'
  ),
  CONSTRAINT run_artifacts_timestamps_finite CHECK (
    isfinite(created_at) AND (acknowledged_at IS NULL OR isfinite(acknowledged_at))
  )
);

CREATE INDEX targets_of_a_project ON targets (project_id, kind, name);

CREATE INDEX slots_schedule_window
  ON slots (capacity_unit, starts_at, ends_at)
  WHERE status IN ('scheduled', 'active');

CREATE INDEX slots_by_starts_at ON slots (starts_at, id);

CREATE INDEX slots_of_a_project ON slots (project_id, starts_at, id);

CREATE INDEX runs_active
  ON runs (status, created_at, id)
  WHERE status IN ('scheduled', 'running', 'stopping');

CREATE UNIQUE INDEX runs_one_active_per_slot
  ON runs (slot_id)
  WHERE slot_id IS NOT NULL AND status IN ('scheduled', 'running', 'stopping');

CREATE INDEX runs_of_a_project ON runs (project_id, id DESC);

CREATE INDEX run_targets_of_a_run ON run_targets (run_id, id);

CREATE INDEX run_artifacts_of_a_run ON run_artifacts (run_id, id);

CREATE INDEX run_artifacts_unacknowledged_crashes
  ON run_artifacts (created_at, id)
  WHERE kind = 'crash' AND acknowledged_at IS NULL;
