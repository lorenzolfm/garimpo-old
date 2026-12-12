DROP TABLE run_artifacts;
DROP TABLE run_targets;
DROP TABLE runs;
DROP TABLE slots;
DROP TABLE targets;
DROP TABLE projects;

DROP FUNCTION targets_keep_runs_aligned();
DROP FUNCTION runs_keep_targets_aligned();
DROP FUNCTION run_targets_match_run_and_target();
DROP FUNCTION slots_no_overlap();

DROP DOMAIN artifact_relative_path;
DROP DOMAIN target_name;
DROP DOMAIN capacity_unit;
DROP DOMAIN project_slug;

DROP TYPE artifact_kind;
DROP TYPE run_target_status;
DROP TYPE run_status;
DROP TYPE slot_status;
DROP TYPE test_kind;
