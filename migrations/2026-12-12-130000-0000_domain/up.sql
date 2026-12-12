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

CREATE DOMAIN capacity_unit AS TEXT
  CONSTRAINT capacity_unit_kebab_case CHECK (
    VALUE ~ '^[a-z0-9]+(-[a-z0-9]+)*$' AND octet_length(VALUE) <= 64
  );

CREATE DOMAIN target_name AS TEXT
  CONSTRAINT target_name_words CHECK (
    VALUE ~ '^[a-z0-9]+([_-][a-z0-9]+)*$' AND octet_length(VALUE) <= 64
  );

CREATE DOMAIN artifact_relative_path AS non_empty_text
  CONSTRAINT artifact_relative_path_safe CHECK (
    octet_length(VALUE) <= 1024
    AND VALUE !~ '^/'
    AND VALUE !~ '/$'
    AND VALUE !~ '//'
    AND VALUE !~ '(^|/)\.\.?(/|$)'
    AND VALUE !~ '[\\\x01-\x1f\x7f-\x9f]'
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
  capacity_unit capacity_unit NOT NULL,
  project_id BIGINT NOT NULL REFERENCES projects (id) ON DELETE RESTRICT,
  kind test_kind NOT NULL,
  starts_at TIMESTAMPTZ NOT NULL,
  ends_at TIMESTAMPTZ NOT NULL,
  commit_ref non_empty_text NOT NULL,
  status slot_status NOT NULL,
  created_by_admin_user_id INTEGER NOT NULL REFERENCES admin_users (id) ON DELETE RESTRICT,
  created_at TIMESTAMPTZ NOT NULL,
  cancelled_at TIMESTAMPTZ,
  CONSTRAINT slots_id_project_kind_unique UNIQUE (id, project_id, kind),
  CONSTRAINT slots_window_ordered CHECK (ends_at > starts_at),
  CONSTRAINT slots_state CHECK (
    CASE status
      WHEN 'scheduled' THEN cancelled_at IS NULL
      WHEN 'active' THEN cancelled_at IS NULL
      WHEN 'completed' THEN cancelled_at IS NULL
      WHEN 'cancelled' THEN cancelled_at IS NOT NULL
      ELSE FALSE
    END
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
  slot_id BIGINT,
  project_id BIGINT NOT NULL REFERENCES projects (id) ON DELETE RESTRICT,
  kind test_kind NOT NULL,
  commit_sha git_commit NOT NULL,
  status run_status NOT NULL,
  k8s_job_name non_empty_text CONSTRAINT runs_k8s_job_name_unique UNIQUE,
  started_at TIMESTAMPTZ,
  stopping_at TIMESTAMPTZ,
  finished_at TIMESTAMPTZ,
  summary_json JSONB NOT NULL,
  created_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT runs_slot_matches_project_and_kind
    FOREIGN KEY (slot_id, project_id, kind)
    REFERENCES slots (id, project_id, kind) ON DELETE RESTRICT,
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
    AND (
      stopping_at IS NULL OR (
        started_at IS NOT NULL AND isfinite(stopping_at) AND stopping_at >= started_at
      )
    )
    AND (
      finished_at IS NULL OR (
        isfinite(finished_at)
        AND finished_at >= created_at
        AND (started_at IS NULL OR finished_at >= started_at)
        AND (stopping_at IS NULL OR finished_at >= stopping_at)
      )
    )
  ),
  CONSTRAINT runs_summary_json_object CHECK (jsonb_typeof(summary_json) = 'object')
);

CREATE TABLE run_targets (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  run_id BIGINT NOT NULL REFERENCES runs (id) ON DELETE RESTRICT,
  target_id BIGINT NOT NULL REFERENCES targets (id) ON DELETE RESTRICT,
  status run_target_status NOT NULL,
  elapsed_seconds non_negative_integer NOT NULL,
  summary_json JSONB NOT NULL,
  CONSTRAINT run_targets_run_target_unique UNIQUE (run_id, target_id),
  CONSTRAINT run_targets_state CHECK (
    CASE status
      WHEN 'pending' THEN elapsed_seconds = 0
      WHEN 'skipped' THEN elapsed_seconds = 0
      WHEN 'running' THEN TRUE
      WHEN 'completed' THEN TRUE
      WHEN 'crashed' THEN TRUE
      WHEN 'preempted' THEN TRUE
      WHEN 'failed' THEN TRUE
      ELSE FALSE
    END
  ),
  CONSTRAINT run_targets_summary_json_object CHECK (jsonb_typeof(summary_json) = 'object')
);

CREATE TABLE run_artifacts (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT run_artifacts_public_id_unique UNIQUE,
  run_id BIGINT NOT NULL REFERENCES runs (id) ON DELETE RESTRICT,
  target_id BIGINT,
  kind artifact_kind NOT NULL,
  relative_path artifact_relative_path NOT NULL,
  size_bytes non_negative_bigint NOT NULL,
  sha256 sha256 NOT NULL,
  metadata_json JSONB NOT NULL,
  acknowledged_at TIMESTAMPTZ,
  created_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT run_artifacts_target_of_its_run
    FOREIGN KEY (run_id, target_id)
    REFERENCES run_targets (run_id, target_id) ON DELETE RESTRICT,
  CONSTRAINT run_artifacts_run_path_unique UNIQUE (run_id, relative_path),
  CONSTRAINT run_artifacts_state CHECK (
    CASE kind
      WHEN 'crash' THEN TRUE
      WHEN 'corpus_summary' THEN acknowledged_at IS NULL
      WHEN 'mutation_report' THEN acknowledged_at IS NULL
      WHEN 'log' THEN acknowledged_at IS NULL
      ELSE FALSE
    END
  ),
  CONSTRAINT run_artifacts_acknowledged_after_created CHECK (acknowledged_at >= created_at),
  CONSTRAINT run_artifacts_metadata_json_object CHECK (jsonb_typeof(metadata_json) = 'object'),
  CONSTRAINT run_artifacts_timestamps_finite CHECK (
    isfinite(created_at) AND (acknowledged_at IS NULL OR isfinite(acknowledged_at))
  )
);

CREATE FUNCTION slots_no_overlap() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.status IN ('scheduled', 'active') AND EXISTS (
    SELECT 1
      FROM slots
     WHERE capacity_unit = NEW.capacity_unit
       AND status IN ('scheduled', 'active')
       AND id <> NEW.id
       AND starts_at < NEW.ends_at
       AND ends_at > NEW.starts_at
  ) THEN
    RAISE EXCEPTION 'a capacity unit holds one slot at a time'
      USING ERRCODE = 'exclusion_violation', CONSTRAINT = 'slots_no_overlap';
  END IF;
  RETURN NULL;
END
$$;

CREATE CONSTRAINT TRIGGER slots_no_overlap
  AFTER INSERT OR UPDATE OF capacity_unit, starts_at, ends_at, status ON slots
  DEFERRABLE INITIALLY IMMEDIATE
  FOR EACH ROW EXECUTE FUNCTION slots_no_overlap();

CREATE FUNCTION run_targets_match_run_and_target() RETURNS TRIGGER LANGUAGE plpgsql AS $$
DECLARE
  run_project_id BIGINT;
  run_kind test_kind;
  target_project_id BIGINT;
  target_kind test_kind;
BEGIN
  SELECT project_id, kind INTO run_project_id, run_kind FROM runs WHERE id = NEW.run_id;
  SELECT project_id, kind INTO target_project_id, target_kind FROM targets WHERE id = NEW.target_id;
  IF run_project_id <> target_project_id OR run_kind <> target_kind THEN
    RAISE EXCEPTION 'a run target matches its run''s project and kind'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'run_targets_match_run_and_target';
  END IF;
  IF NEW.status = 'crashed' AND run_kind <> 'fuzz' THEN
    RAISE EXCEPTION 'only a fuzz run target can be crashed'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'run_targets_crashed_only_fuzz';
  END IF;
  RETURN NULL;
END
$$;

CREATE CONSTRAINT TRIGGER run_targets_match_run_and_target
  AFTER INSERT OR UPDATE OF run_id, target_id, status ON run_targets
  DEFERRABLE INITIALLY IMMEDIATE
  FOR EACH ROW EXECUTE FUNCTION run_targets_match_run_and_target();

CREATE FUNCTION runs_keep_targets_aligned() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF (NEW.project_id <> OLD.project_id OR NEW.kind <> OLD.kind) AND EXISTS (
    SELECT 1
      FROM run_targets
      JOIN targets ON targets.id = run_targets.target_id
     WHERE run_targets.run_id = NEW.id
       AND (
         targets.project_id <> NEW.project_id
         OR targets.kind <> NEW.kind
         OR (run_targets.status = 'crashed' AND NEW.kind <> 'fuzz')
       )
  ) THEN
    RAISE EXCEPTION 'a run''s project and kind stay aligned with its run targets'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_keep_targets_aligned';
  END IF;
  RETURN NULL;
END
$$;

CREATE CONSTRAINT TRIGGER runs_keep_targets_aligned
  AFTER UPDATE OF project_id, kind ON runs
  DEFERRABLE INITIALLY IMMEDIATE
  FOR EACH ROW EXECUTE FUNCTION runs_keep_targets_aligned();

CREATE FUNCTION targets_keep_runs_aligned() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF (NEW.project_id <> OLD.project_id OR NEW.kind <> OLD.kind) AND EXISTS (
    SELECT 1
      FROM run_targets
      JOIN runs ON runs.id = run_targets.run_id
     WHERE run_targets.target_id = NEW.id
       AND (runs.project_id <> NEW.project_id OR runs.kind <> NEW.kind)
  ) THEN
    RAISE EXCEPTION 'a target''s project and kind stay aligned with its runs'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'targets_keep_runs_aligned';
  END IF;
  RETURN NULL;
END
$$;

CREATE CONSTRAINT TRIGGER targets_keep_runs_aligned
  AFTER UPDATE OF project_id, kind ON targets
  DEFERRABLE INITIALLY IMMEDIATE
  FOR EACH ROW EXECUTE FUNCTION targets_keep_runs_aligned();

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
