CREATE TYPE admin_auth_kind AS ENUM (
  'sign_in',
  'change_password',
  'confirm_totp',
  'remove_totp',
  'grant_permission',
  'revoke_permission',
  'add_passkey',
  'remove_passkey'
);

CREATE TYPE admin_auth_method AS ENUM (
  'password',
  'password_and_totp',
  'password_and_recovery_code',
  'passkey'
);

CREATE TYPE admin_auth_outcome AS ENUM (
  'succeeded',
  'wrong_password',
  'wrong_second_factor',
  'missing_second_factor',
  'wrong_passkey',
  'locked_out',
  'deactivated',
  'no_admin'
);

CREATE TYPE admin_passkey_ceremony AS ENUM (
  'add_passkey',
  'step_up'
);

CREATE TYPE admin_password_source AS ENUM (
  'issued',
  'chosen'
);

CREATE TYPE admin_session_end AS ENUM (
  'signed_out',
  'replaced',
  'idle',
  'expired',
  'deactivated',
  'passkeys_removed'
);

CREATE TYPE admin_totp_enrolment_end AS ENUM (
  'confirmed',
  'replaced',
  'expired'
);

CREATE TYPE cron_outcome AS ENUM (
  'success',
  'failure',
  'interrupted',
  'abandoned'
);

CREATE TYPE outbox_concurrency AS ENUM (
  'concurrent',
  'serial'
);

CREATE TYPE outbox_kind AS ENUM (
  'expiring',
  'lasting'
);

CREATE DOMAIN blind_index AS BYTEA
  CONSTRAINT blind_index_34_bytes CHECK (
    length(VALUE) = 34 AND substring(VALUE FROM 1 FOR 1) = '\x00'::bytea
  );

CREATE DOMAIN admin_email_lower_blind_index AS blind_index
  CONSTRAINT admin_email_lower_blind_index_kind CHECK (
    substring(VALUE FROM 1 FOR 2) = '\x0003'::bytea
  );

CREATE DOMAIN admin_method AS TEXT
  CONSTRAINT admin_method_of_the_admin_service CHECK (
    VALUE ~ '^/garimpo\.admin\.v1\.AdminService/[A-Z][A-Za-z0-9]{0,63}$'
  );

CREATE DOMAIN non_empty_text AS TEXT
  CONSTRAINT non_empty_text_not_empty CHECK (length(VALUE) > 0);

CREATE DOMAIN admin_passkey_name AS non_empty_text
  CONSTRAINT admin_passkey_name_of_at_most_64_characters CHECK (char_length(VALUE) <= 64);

CREATE DOMAIN admin_permission_method AS admin_method
  CONSTRAINT admin_permission_method_of_a_permissioned_rpc CHECK (
    VALUE IN (
      '/garimpo.admin.v1.AdminService/GrantPermission',
      '/garimpo.admin.v1.AdminService/RevokePermission',
      '/garimpo.admin.v1.AdminService/ListPermissions',
      '/garimpo.admin.v1.AdminService/SetCronEnabled',
      '/garimpo.admin.v1.AdminService/ListCrons'
    )
  );

CREATE DOMAIN admin_recovery_code_blind_index AS blind_index
  CONSTRAINT admin_recovery_code_blind_index_kind CHECK (
    substring(VALUE FROM 1 FOR 2) = '\x0004'::bytea
  );

CREATE DOMAIN argon2id_hash AS TEXT
  CONSTRAINT argon2id_hash_phc CHECK (
    VALUE ~ (
      '^\$argon2id\$v=19\$m=65536,t=3,p=4'
      || '\$[A-Za-z0-9+/]{21}[AQgw]\$[A-Za-z0-9+/]{42}[AEIMQUYcgkosw048]$'
    )
  );

CREATE DOMAIN client_address AS INET
  CONSTRAINT client_address_not_ipv4_mapped CHECK (
    family(VALUE) = 4 OR NOT (VALUE <<= '::ffff:0.0.0.0/96'::inet)
  )
  CONSTRAINT client_address_one_host CHECK (
    masklen(VALUE) = CASE family(VALUE) WHEN 4 THEN 32 ELSE 128 END
  );

CREATE DOMAIN cron_error AS non_empty_text
  CONSTRAINT cron_error_size CHECK (octet_length(VALUE) <= 1024);

CREATE DOMAIN cron_key AS TEXT
  CONSTRAINT cron_key_words CHECK (
    VALUE ~ '^[a-z0-9]+(-[a-z0-9]+)*$' AND octet_length(VALUE) <= 64
  );

CREATE DOMAIN git_commit AS TEXT
  CONSTRAINT git_commit_of_40_hex_digits CHECK (VALUE ~ '^[0-9a-f]{40}$');

CREATE DOMAIN grpc_code AS SMALLINT
  CONSTRAINT grpc_code_known CHECK (VALUE >= 0 AND VALUE <= 16);

CREATE DOMAIN hostname AS TEXT
  CONSTRAINT hostname_of_a_host CHECK (
    VALUE ~ '^[A-Za-z0-9][A-Za-z0-9.-]*$' AND octet_length(VALUE) <= 64
  );

CREATE DOMAIN key_check_blind_index AS blind_index
  CONSTRAINT key_check_blind_index_kind CHECK (
    substring(VALUE FROM 1 FOR 2) = '\x0002'::bytea
  );

CREATE DOMAIN non_empty_bytea AS BYTEA
  CONSTRAINT non_empty_bytea_not_empty CHECK (length(VALUE) > 0);

CREATE DOMAIN non_negative_bigint AS BIGINT
  CONSTRAINT non_negative_bigint_not_negative CHECK (VALUE >= 0);

CREATE DOMAIN non_negative_integer AS INTEGER
  CONSTRAINT non_negative_integer_not_negative CHECK (VALUE >= 0);

CREATE DOMAIN non_negative_smallint AS SMALLINT
  CONSTRAINT non_negative_smallint_not_negative CHECK (VALUE >= 0);

CREATE DOMAIN outbox_address AS TEXT
  CONSTRAINT outbox_address_words CHECK (
    VALUE ~ '^[a-z0-9]+(-[a-z0-9]+)*$' AND octet_length(VALUE) <= 64
  );

CREATE DOMAIN outbox_error AS non_empty_text
  CONSTRAINT outbox_error_size CHECK (octet_length(VALUE) <= 1024);

CREATE DOMAIN positive_bigint AS BIGINT
  CONSTRAINT positive_bigint_positive CHECK (VALUE > 0);

CREATE DOMAIN positive_integer AS INTEGER
  CONSTRAINT positive_integer_positive CHECK (VALUE > 0);

CREATE DOMAIN positive_smallint AS SMALLINT
  CONSTRAINT positive_smallint_positive CHECK (VALUE > 0);

CREATE DOMAIN sealed_bytea AS BYTEA
  CONSTRAINT sealed_bytea_sealed CHECK (
    length(VALUE) > 30 AND substring(VALUE FROM 1 FOR 1) = '\x00'::bytea
  );

CREATE DOMAIN sealed_admin_log AS sealed_bytea
  CONSTRAINT sealed_admin_log_class CHECK (
    substring(VALUE FROM 1 FOR 2) = '\x0004'::bytea
  );

CREATE DOMAIN sealed_regular AS sealed_bytea
  CONSTRAINT sealed_regular_class CHECK (
    substring(VALUE FROM 1 FOR 2) = '\x0002'::bytea
  );

CREATE DOMAIN sealed_sensitive AS sealed_bytea
  CONSTRAINT sealed_sensitive_class CHECK (
    substring(VALUE FROM 1 FOR 2) = '\x0001'::bytea
  );

CREATE DOMAIN sealed_totp AS sealed_bytea
  CONSTRAINT sealed_totp_class CHECK (
    substring(VALUE FROM 1 FOR 2) = '\x0003'::bytea
  );

CREATE DOMAIN sha256 AS BYTEA
  CONSTRAINT sha256_32_bytes CHECK (octet_length(VALUE) = 32);

CREATE DOMAIN tautology AS BOOLEAN
  CONSTRAINT tautology_true CHECK (VALUE);

CREATE DOMAIN trace_id AS BYTEA
  CONSTRAINT trace_id_not_all_zero CHECK (VALUE <> '\x00000000000000000000000000000000'::bytea)
  CONSTRAINT trace_id_of_16_bytes CHECK (octet_length(VALUE) = 16);

CREATE DOMAIN uuidv7 AS UUID
  CONSTRAINT uuidv7_version_7 CHECK (
    VALUE IS NULL OR NOT (uuid_extract_version(VALUE) IS DISTINCT FROM 7)
  );

CREATE DOMAIN webauthn_challenge AS BYTEA
  CONSTRAINT webauthn_challenge_of_32_bytes CHECK (octet_length(VALUE) = 32);

CREATE DOMAIN webauthn_counter AS BIGINT
  CONSTRAINT webauthn_counter_of_32_bits CHECK (VALUE >= 0 AND VALUE <= 4294967295);

CREATE DOMAIN webauthn_credential_id AS BYTEA
  CONSTRAINT webauthn_credential_id_of_1_to_1023_bytes CHECK (
    octet_length(VALUE) >= 1 AND octet_length(VALUE) <= 1023
  );

CREATE DOMAIN webauthn_public_key AS BYTEA
  CONSTRAINT webauthn_public_key_within_an_attestation_object CHECK (
    octet_length(VALUE) >= 1 AND octet_length(VALUE) <= 2048
  );

CREATE FUNCTION admin_logs_kept() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'TRUNCATE' AND NOT EXISTS (SELECT FROM admin_logs) THEN
    RETURN NULL;
  END IF;
  RAISE EXCEPTION 'an admin log and its answer are never changed or deleted'
    USING ERRCODE = 'check_violation', CONSTRAINT = 'admin_logs_kept';
END
$$;

CREATE FUNCTION admin_user_auth_attempts_kept() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  RAISE EXCEPTION 'an attempt is never changed or deleted'
    USING ERRCODE = 'check_violation', CONSTRAINT = 'admin_user_auth_attempts_kept';
END
$$;

CREATE FUNCTION admin_user_permissions_kept() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'TRUNCATE' AND NOT EXISTS (SELECT FROM admin_user_permissions) THEN
    RETURN NULL;
  END IF;
  RAISE EXCEPTION 'a grant is kept once made'
    USING ERRCODE = 'check_violation', CONSTRAINT = 'admin_user_permissions_kept';
END
$$;

CREATE FUNCTION crons_kept() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'TRUNCATE' AND NOT EXISTS (SELECT FROM crons) THEN
    RETURN NULL;
  END IF;
  RAISE EXCEPTION 'a cron''s switch is kept once made'
    USING ERRCODE = 'check_violation', CONSTRAINT = 'crons_kept';
END
$$;

CREATE FUNCTION key_checks_fixed() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  RAISE EXCEPTION 'the key checks are written once, by the first boot'
    USING ERRCODE = 'check_violation', CONSTRAINT = 'key_checks_fixed';
END
$$;

CREATE TABLE admin_users (
  id INTEGER GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT admin_users_public_id_unique UNIQUE,
  created_at TIMESTAMPTZ NOT NULL,
  email sealed_sensitive NOT NULL,
  email_blind_index admin_email_lower_blind_index NOT NULL
    CONSTRAINT admin_users_email_blind_index_unique UNIQUE,
  created_on_host hostname NOT NULL,
  deactivated_at TIMESTAMPTZ,
  active tautology GENERATED ALWAYS AS (
    CASE WHEN deactivated_at IS NULL THEN TRUE ELSE NULL END
  ) STORED,
  CONSTRAINT admin_users_active_id UNIQUE (id, active),
  CONSTRAINT admin_users_deactivated_after_created CHECK (deactivated_at >= created_at),
  CONSTRAINT admin_users_email_length CHECK (
    octet_length(email::bytea) >= 33 AND octet_length(email::bytea) <= 284
  ),
  CONSTRAINT admin_users_public_id_of_created_at CHECK (
    created_at >= uuid_extract_timestamp(public_id::uuid)
    AND created_at < uuid_extract_timestamp(public_id::uuid) + INTERVAL '1 millisecond'
  )
);

CREATE TABLE admin_user_passwords (
  admin_user_id INTEGER PRIMARY KEY REFERENCES admin_users (id) ON DELETE CASCADE,
  source admin_password_source NOT NULL,
  password_hash argon2id_hash NOT NULL,
  set_at TIMESTAMPTZ NOT NULL
);

CREATE TABLE admin_user_auth_attempts (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  admin_user_id INTEGER REFERENCES admin_users (id) ON DELETE RESTRICT,
  email_blind_index admin_email_lower_blind_index,
  kind admin_auth_kind NOT NULL,
  method admin_auth_method NOT NULL,
  outcome admin_auth_outcome NOT NULL,
  client_address client_address NOT NULL,
  at TIMESTAMPTZ NOT NULL,
  passkey_challenge webauthn_challenge,
  passkey_id INTEGER,
  succeeded_sign_in tautology GENERATED ALWAYS AS (
    CASE WHEN kind = 'sign_in' AND outcome = 'succeeded' THEN TRUE ELSE NULL END
  ) STORED,
  CONSTRAINT admin_user_auth_attempts_succeeded_sign_in UNIQUE (
    id, admin_user_id, at, succeeded_sign_in
  ),
  CONSTRAINT admin_user_auth_attempts_confirm_totp_with_its_code CHECK (
    kind <> 'confirm_totp' OR method = 'password_and_totp'
  ),
  CONSTRAINT admin_user_auth_attempts_fresh_sign_in_on_a_session CHECK (
    kind = 'sign_in' OR outcome IN (
      'succeeded',
      'wrong_password',
      'wrong_second_factor',
      'missing_second_factor',
      'wrong_passkey',
      'locked_out'
    )
  ),
  CONSTRAINT admin_user_auth_attempts_no_admin_of_an_email CHECK (
    (outcome = 'no_admin') = (admin_user_id IS NULL)
  ),
  CONSTRAINT admin_user_auth_attempts_of_an_admin_or_an_email CHECK (
    method = 'passkey' OR (admin_user_id IS NULL) <> (email_blind_index IS NULL)
  ),
  CONSTRAINT admin_user_auth_attempts_passkey_changes_no_password CHECK (
    method <> 'passkey' OR kind <> 'change_password'
  ),
  CONSTRAINT admin_user_auth_attempts_passkey_id_of_a_checked_passkey CHECK (
    passkey_id IS NULL
    OR (method = 'passkey' AND outcome IN ('succeeded', 'wrong_passkey'))
  ),
  CONSTRAINT admin_user_auth_attempts_passkey_of_no_email CHECK (
    method <> 'passkey' OR email_blind_index IS NULL
  ),
  CONSTRAINT admin_user_auth_attempts_passkey_outcomes CHECK (
    method <> 'passkey'
    OR outcome IN ('succeeded', 'wrong_passkey', 'deactivated', 'no_admin')
  ),
  CONSTRAINT admin_user_auth_attempts_passkey_with_its_challenge CHECK (
    (passkey_challenge IS NOT NULL) = (method = 'passkey')
  ),
  CONSTRAINT admin_user_auth_attempts_second_factor_of_its_method CHECK (
    (outcome <> 'missing_second_factor' OR method = 'password')
    AND (
      outcome <> 'wrong_second_factor'
      OR method IN ('password_and_totp', 'password_and_recovery_code')
    )
  ),
  CONSTRAINT admin_user_auth_attempts_succeeded_by_its_passkey CHECK (
    method <> 'passkey' OR outcome <> 'succeeded' OR passkey_id IS NOT NULL
  ),
  CONSTRAINT admin_user_auth_attempts_wrong_passkey_of_a_passkey CHECK (
    outcome <> 'wrong_passkey' OR method = 'passkey'
  )
);

CREATE TABLE admin_user_passkeys (
  id INTEGER GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  admin_user_id INTEGER NOT NULL REFERENCES admin_users (id) ON DELETE CASCADE,
  name admin_passkey_name NOT NULL,
  credential_id webauthn_credential_id CONSTRAINT admin_user_passkeys_credential_id_unique UNIQUE,
  public_key webauthn_public_key,
  counter webauthn_counter NOT NULL,
  added_at TIMESTAMPTZ NOT NULL,
  added_by_attempt_id BIGINT NOT NULL
    CONSTRAINT admin_user_passkeys_added_by_attempt_id_unique UNIQUE
    REFERENCES admin_user_auth_attempts (id),
  removed_at TIMESTAMPTZ,
  removed_by_attempt_id BIGINT
    CONSTRAINT admin_user_passkeys_removed_by_attempt_id_unique UNIQUE
    REFERENCES admin_user_auth_attempts (id),
  removed_on_host hostname,
  CONSTRAINT admin_user_passkeys_id_of_its_admin UNIQUE (id, admin_user_id),
  CONSTRAINT admin_user_passkeys_removed_after_added CHECK (removed_at >= added_at),
  CONSTRAINT admin_user_passkeys_removed_by_an_attempt_or_on_a_host CHECK (
    (removed_at IS NULL) = (removed_by_attempt_id IS NULL AND removed_on_host IS NULL)
  ),
  CONSTRAINT admin_user_passkeys_removed_by_one CHECK (
    removed_by_attempt_id IS NULL OR removed_on_host IS NULL
  ),
  CONSTRAINT admin_user_passkeys_removed_without_its_credential_id CHECK (
    (removed_at IS NULL) = (credential_id IS NOT NULL)
  ),
  CONSTRAINT admin_user_passkeys_removed_without_its_public_key CHECK (
    (removed_at IS NULL) = (public_key IS NOT NULL)
  )
);

ALTER TABLE admin_user_auth_attempts
  ADD CONSTRAINT admin_user_auth_attempts_passkey_of_its_admin
  FOREIGN KEY (passkey_id, admin_user_id)
  REFERENCES admin_user_passkeys (id, admin_user_id);

CREATE TABLE admin_passkey_challenges (
  challenge webauthn_challenge PRIMARY KEY,
  admin_user_id INTEGER NOT NULL REFERENCES admin_users (id) ON DELETE CASCADE,
  ceremony admin_passkey_ceremony NOT NULL,
  created_at TIMESTAMPTZ NOT NULL
);

CREATE TABLE admin_sessions (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  admin_user_id INTEGER NOT NULL REFERENCES admin_users (id) ON DELETE CASCADE,
  token_sha256 sha256 CONSTRAINT admin_sessions_token_sha256_unique UNIQUE,
  created_at TIMESTAMPTZ NOT NULL,
  last_seen_at TIMESTAMPTZ NOT NULL,
  ended_at TIMESTAMPTZ,
  ended_by admin_session_end,
  sign_in_attempt_id BIGINT NOT NULL
    CONSTRAINT admin_sessions_sign_in_attempt_id_unique UNIQUE,
  open tautology GENERATED ALWAYS AS (
    CASE WHEN ended_at IS NULL THEN TRUE ELSE NULL END
  ) STORED,
  sign_in_succeeded tautology GENERATED ALWAYS AS (TRUE) STORED NOT NULL,
  CONSTRAINT admin_sessions_ended_after_seen CHECK (ended_at >= last_seen_at),
  CONSTRAINT admin_sessions_ended_for_its_reason CHECK (
    CASE
      WHEN ended_by IS NULL THEN TRUE
      WHEN ended_by = 'expired' THEN ended_at >= created_at + INTERVAL '8 hours'
      WHEN ended_by = 'idle' THEN ended_at >= last_seen_at + INTERVAL '30 minutes'
      WHEN ended_by IN ('signed_out', 'replaced', 'deactivated', 'passkeys_removed') THEN
        ended_at < created_at + INTERVAL '8 hours'
        AND ended_at < last_seen_at + INTERVAL '30 minutes'
      ELSE FALSE
    END
  ),
  CONSTRAINT admin_sessions_ended_without_its_token CHECK (
    (ended_at IS NULL) = (ended_by IS NULL)
    AND (ended_at IS NULL) = (token_sha256 IS NOT NULL)
  ),
  CONSTRAINT admin_sessions_seen_within_its_life CHECK (
    last_seen_at >= created_at AND last_seen_at < created_at + INTERVAL '8 hours'
  ),
  CONSTRAINT admin_sessions_of_its_sign_in
    FOREIGN KEY (sign_in_attempt_id, admin_user_id, created_at, sign_in_succeeded)
    REFERENCES admin_user_auth_attempts (id, admin_user_id, at, succeeded_sign_in),
  CONSTRAINT admin_sessions_open_of_an_active_admin
    FOREIGN KEY (admin_user_id, open)
    REFERENCES admin_users (id, active) ON DELETE CASCADE
);

CREATE TABLE admin_logs (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  admin_session_id BIGINT REFERENCES admin_sessions (id) ON DELETE RESTRICT,
  method admin_method NOT NULL,
  body sealed_admin_log,
  commit git_commit,
  trace_id trace_id,
  at TIMESTAMPTZ NOT NULL
);

CREATE TABLE admin_log_answers (
  admin_log_id BIGINT PRIMARY KEY REFERENCES admin_logs (id) ON DELETE RESTRICT,
  code grpc_code NOT NULL
);

CREATE TABLE admin_user_permissions (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  admin_user_id INTEGER NOT NULL REFERENCES admin_users (id) ON DELETE RESTRICT,
  method admin_permission_method NOT NULL,
  granted_at TIMESTAMPTZ NOT NULL,
  granted_by_admin_user_id INTEGER REFERENCES admin_users (id) ON DELETE RESTRICT,
  expires_at TIMESTAMPTZ,
  revoked_at TIMESTAMPTZ,
  revoked_by_admin_user_id INTEGER REFERENCES admin_users (id) ON DELETE RESTRICT,
  CONSTRAINT admin_user_permissions_at_creation_never_expires CHECK (
    granted_by_admin_user_id IS NOT NULL OR expires_at IS NULL
  ),
  CONSTRAINT admin_user_permissions_expires_within_a_year CHECK (
    expires_at > granted_at AND expires_at <= granted_at + INTERVAL '8760 hours'
  ),
  CONSTRAINT admin_user_permissions_granted_by_an_admin_or_at_creation CHECK (
    granted_by_admin_user_id IS NOT NULL
    OR method = '/garimpo.admin.v1.AdminService/GrantPermission'
  ),
  CONSTRAINT admin_user_permissions_not_granted_to_oneself CHECK (
    granted_by_admin_user_id <> admin_user_id
  ),
  CONSTRAINT admin_user_permissions_revoked_after_granted CHECK (revoked_at >= granted_at),
  CONSTRAINT admin_user_permissions_revoked_before_expired CHECK (revoked_at < expires_at),
  CONSTRAINT admin_user_permissions_revoked_by_an_admin CHECK (
    (revoked_at IS NULL) = (revoked_by_admin_user_id IS NULL)
  )
);

CREATE TABLE admin_user_totp_enrolments (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  admin_user_id INTEGER NOT NULL REFERENCES admin_users (id) ON DELETE CASCADE,
  secret sealed_totp,
  created_at TIMESTAMPTZ NOT NULL,
  ended_at TIMESTAMPTZ,
  ended_by admin_totp_enrolment_end,
  CONSTRAINT admin_user_totp_enrolments_ended_for_its_reason CHECK (
    CASE
      WHEN ended_by IS NULL THEN TRUE
      WHEN ended_by = 'expired' THEN ended_at >= created_at + INTERVAL '10 minutes'
      WHEN ended_by IN ('confirmed', 'replaced') THEN
        ended_at >= created_at AND ended_at < created_at + INTERVAL '10 minutes'
      ELSE FALSE
    END
  ),
  CONSTRAINT admin_user_totp_enrolments_ended_without_its_secret CHECK (
    (ended_at IS NULL) = (ended_by IS NULL)
    AND (ended_at IS NULL) = (secret IS NOT NULL)
  ),
  CONSTRAINT admin_user_totp_enrolments_secret_of_20_bytes CHECK (
    octet_length(secret::bytea) = 50
  )
);

CREATE TABLE admin_user_totps (
  id INTEGER GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  admin_user_id INTEGER NOT NULL REFERENCES admin_users (id) ON DELETE CASCADE,
  enrolment_id BIGINT NOT NULL
    CONSTRAINT admin_user_totps_enrolment_id_unique UNIQUE
    REFERENCES admin_user_totp_enrolments (id),
  secret sealed_totp,
  confirmed_at TIMESTAMPTZ NOT NULL,
  last_step non_negative_bigint NOT NULL,
  last_step_at TIMESTAMPTZ NOT NULL,
  removed_at TIMESTAMPTZ,
  CONSTRAINT admin_user_totps_removed_after_confirmed CHECK (removed_at >= confirmed_at),
  CONSTRAINT admin_user_totps_removed_without_its_secret CHECK (
    (removed_at IS NULL) = (secret IS NOT NULL)
  ),
  CONSTRAINT admin_user_totps_secret_of_20_bytes CHECK (octet_length(secret::bytea) = 50),
  CONSTRAINT admin_user_totps_step_of_its_time CHECK (
    last_step::numeric >= floor(EXTRACT(EPOCH FROM last_step_at) / 30) - 1
    AND last_step::numeric <= floor(EXTRACT(EPOCH FROM last_step_at) / 30) + 1
  ),
  CONSTRAINT admin_user_totps_stepped_after_confirmed CHECK (last_step_at >= confirmed_at)
);

CREATE TABLE admin_user_recovery_codes (
  admin_user_totp_id INTEGER NOT NULL REFERENCES admin_user_totps (id) ON DELETE CASCADE,
  slot SMALLINT NOT NULL,
  code_blind_index admin_recovery_code_blind_index
    CONSTRAINT admin_user_recovery_codes_code_blind_index_unique UNIQUE,
  used_by_attempt_id BIGINT
    CONSTRAINT admin_user_recovery_codes_used_by_attempt_id_unique UNIQUE
    REFERENCES admin_user_auth_attempts (id),
  PRIMARY KEY (admin_user_totp_id, slot),
  CONSTRAINT admin_user_recovery_codes_slot_of_ten CHECK (slot >= 1 AND slot <= 10),
  CONSTRAINT admin_user_recovery_codes_used_without_its_tag CHECK (
    used_by_attempt_id IS NULL OR code_blind_index IS NULL
  )
);

CREATE TABLE crons (
  key cron_key PRIMARY KEY,
  enabled BOOLEAN NOT NULL,
  changed_at TIMESTAMPTZ NOT NULL,
  changed_by_admin_user_id INTEGER NOT NULL REFERENCES admin_users (id) ON DELETE RESTRICT
);

CREATE TABLE cron_runs (
  id BIGINT GENERATED ALWAYS AS IDENTITY CONSTRAINT cron_runs_id_unique UNIQUE,
  key cron_key NOT NULL REFERENCES crons (key) ON DELETE RESTRICT,
  interval_ms positive_integer NOT NULL,
  slot TIMESTAMPTZ NOT NULL,
  started_at TIMESTAMPTZ NOT NULL,
  deadline TIMESTAMPTZ NOT NULL,
  finished_at TIMESTAMPTZ,
  outcome cron_outcome,
  error cron_error,
  PRIMARY KEY (key, slot),
  CONSTRAINT cron_runs_deadline_after_start CHECK (deadline > started_at),
  CONSTRAINT cron_runs_deadline_max CHECK (deadline <= started_at + INTERVAL '24 hours'),
  CONSTRAINT cron_runs_finished_after_start CHECK (finished_at >= started_at),
  CONSTRAINT cron_runs_interval_max CHECK (interval_ms <= 604800000),
  CONSTRAINT cron_runs_started_in_slot CHECK (
    started_at >= slot
    AND started_at < slot + interval_ms * INTERVAL '1 millisecond'
    AND (EXTRACT(EPOCH FROM slot) * 1000) % interval_ms = 0
  ),
  CONSTRAINT cron_runs_state CHECK (
    CASE
      WHEN outcome IS NULL THEN finished_at IS NULL AND error IS NULL
      WHEN outcome = 'failure' THEN finished_at IS NOT NULL AND error IS NOT NULL
      WHEN outcome = 'interrupted' THEN
        finished_at IS NOT NULL AND error IS NULL AND finished_at <= deadline + INTERVAL '2 minutes'
      WHEN outcome = 'abandoned' THEN
        finished_at IS NOT NULL AND error IS NULL AND finished_at > deadline + INTERVAL '2 minutes'
      WHEN outcome = 'success' THEN finished_at IS NOT NULL AND error IS NULL
      ELSE FALSE
    END
  )
);

CREATE TABLE key_checks (
  id tautology PRIMARY KEY,
  created_at TIMESTAMPTZ NOT NULL,
  sensitive sealed_sensitive NOT NULL,
  regular sealed_regular NOT NULL,
  blind_index key_check_blind_index NOT NULL,
  totp sealed_totp NOT NULL,
  admin_log sealed_admin_log NOT NULL
);

CREATE TABLE outbox (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  address outbox_address NOT NULL,
  payload JSONB NOT NULL,
  created_at TIMESTAMPTZ NOT NULL,
  attempts non_negative_smallint NOT NULL,
  available_at TIMESTAMPTZ NOT NULL,
  claim uuidv7,
  last_error outbox_error,
  dead_at TIMESTAMPTZ,
  expires_at TIMESTAMPTZ,
  expired_at TIMESTAMPTZ,
  tries_max positive_smallint NOT NULL,
  pause_first_ms positive_integer NOT NULL,
  pause_max_ms positive_integer NOT NULL,
  revivals non_negative_integer NOT NULL,
  kind outbox_kind NOT NULL,
  concurrency outbox_concurrency NOT NULL,
  CONSTRAINT outbox_attempts_max CHECK (attempts <= tries_max),
  CONSTRAINT outbox_expires_after_sent CHECK (
    expires_at >= created_at + INTERVAL '1 second'
    AND expires_at <= created_at + INTERVAL '168 hours'
    AND (expires_at - created_at) = date_trunc('second', expires_at - created_at)
  ),
  CONSTRAINT outbox_expiry_of_its_kind CHECK (
    CASE kind
      WHEN 'expiring' THEN expires_at IS NOT NULL
      WHEN 'lasting' THEN expires_at IS NULL
      ELSE FALSE
    END
  ),
  CONSTRAINT outbox_id_positive CHECK (id > 0),
  CONSTRAINT outbox_pause_max_bounds CHECK (pause_max_ms <= 86400000),
  CONSTRAINT outbox_pauses_ordered CHECK (pause_first_ms <= pause_max_ms),
  CONSTRAINT outbox_state CHECK (
    CASE
      WHEN dead_at IS NOT NULL THEN
        expired_at IS NULL
        AND claim IS NULL
        AND last_error IS NOT NULL
        AND attempts = tries_max
        AND CASE kind
          WHEN 'expiring' THEN dead_at < expires_at
          WHEN 'lasting' THEN TRUE
          ELSE FALSE
        END
      WHEN expired_at IS NOT NULL THEN
        claim IS NULL
        AND kind = 'expiring'
        AND ((attempts = 0 AND revivals = 0) = (last_error IS NULL))
        AND ((attempts > 0 AND attempts < tries_max) OR expired_at >= expires_at)
      WHEN claim IS NOT NULL THEN
        attempts > 0
        AND (revivals = 0 OR last_error IS NOT NULL)
        AND (attempts > 1 OR revivals > 0 OR last_error IS NULL)
        AND (uuid_extract_timestamp(claim::uuid) < expires_at) IS NOT FALSE
      WHEN attempts = 0 THEN
        ((revivals = 0) = (last_error IS NULL))
        AND (available_at < expires_at) IS NOT FALSE
      WHEN attempts < tries_max THEN
        last_error IS NOT NULL
        AND (available_at < expires_at) IS NOT FALSE
      ELSE FALSE
    END
  ),
  CONSTRAINT outbox_timestamps_ordered CHECK (
    isfinite(created_at)
    AND isfinite(available_at)
    AND available_at >= created_at
    AND (dead_at IS NULL OR (isfinite(dead_at) AND dead_at >= created_at))
    AND (expired_at IS NULL OR (isfinite(expired_at) AND expired_at >= created_at))
  ),
  CONSTRAINT outbox_tries_max_bounds CHECK (tries_max <= 100)
);

CREATE INDEX admin_logs_of_a_session ON admin_logs (admin_session_id, id);

CREATE INDEX admin_passkey_challenges_by_age ON admin_passkey_challenges (created_at);

CREATE UNIQUE INDEX admin_passkey_challenges_one_pending_per_admin_and_ceremony
  ON admin_passkey_challenges (admin_user_id, ceremony);

CREATE UNIQUE INDEX admin_sessions_one_per_admin
  ON admin_sessions (admin_user_id) WHERE ended_at IS NULL;

CREATE INDEX admin_sessions_open_of_an_admin
  ON admin_sessions (admin_user_id, open) WHERE open IS NOT NULL;

CREATE INDEX admin_user_auth_attempts_of_an_admin
  ON admin_user_auth_attempts (admin_user_id, outcome, id);

CREATE INDEX admin_user_auth_attempts_of_an_email
  ON admin_user_auth_attempts (email_blind_index, outcome, id);

CREATE UNIQUE INDEX admin_user_auth_attempts_passkey_challenge_used_once
  ON admin_user_auth_attempts (passkey_challenge);

CREATE UNIQUE INDEX admin_user_passkeys_name_unique_among_live
  ON admin_user_passkeys (admin_user_id, name) WHERE removed_at IS NULL;

CREATE INDEX admin_user_permissions_of_an_admin
  ON admin_user_permissions (admin_user_id, method, id);

CREATE INDEX admin_user_permissions_unrevoked_of_a_method
  ON admin_user_permissions (method, admin_user_id) WHERE revoked_at IS NULL;

CREATE UNIQUE INDEX admin_user_totp_enrolments_one_pending_per_admin
  ON admin_user_totp_enrolments (admin_user_id) WHERE ended_at IS NULL;

CREATE INDEX admin_user_totp_enrolments_pending_by_age
  ON admin_user_totp_enrolments (created_at) WHERE ended_at IS NULL;

CREATE UNIQUE INDEX admin_user_totps_one_on_per_admin
  ON admin_user_totps (admin_user_id) WHERE removed_at IS NULL;

CREATE INDEX cron_runs_finished ON cron_runs (finished_at) WHERE finished_at IS NOT NULL;

CREATE UNIQUE INDEX cron_runs_one_open ON cron_runs (key) WHERE finished_at IS NULL;

CREATE INDEX crons_of_an_admin ON crons (changed_by_admin_user_id);

CREATE INDEX outbox_available
  ON outbox (available_at) WHERE dead_at IS NULL AND expired_at IS NULL;

CREATE INDEX outbox_available_of_address
  ON outbox (address, available_at, id)
  WHERE claim IS NULL AND dead_at IS NULL AND expired_at IS NULL;

CREATE INDEX outbox_claimed_of_address
  ON outbox (address, available_at)
  WHERE claim IS NOT NULL AND dead_at IS NULL AND expired_at IS NULL;

CREATE INDEX outbox_dead ON outbox (id) WHERE dead_at IS NOT NULL;

CREATE INDEX outbox_dead_of_address ON outbox (address, id) WHERE dead_at IS NOT NULL;

CREATE INDEX outbox_expired ON outbox (expired_at) WHERE expired_at IS NOT NULL;

CREATE INDEX outbox_expiring
  ON outbox (expires_at) WHERE expires_at IS NOT NULL AND dead_at IS NULL AND expired_at IS NULL;

CREATE UNIQUE INDEX outbox_serial_claimed
  ON outbox (address)
  WHERE concurrency = 'serial' AND claim IS NOT NULL AND dead_at IS NULL AND expired_at IS NULL;

CREATE TRIGGER admin_log_answers_kept BEFORE UPDATE OR DELETE ON admin_log_answers
  FOR EACH ROW EXECUTE FUNCTION admin_logs_kept();

CREATE TRIGGER admin_log_answers_kept_truncate BEFORE TRUNCATE ON admin_log_answers
  FOR EACH STATEMENT EXECUTE FUNCTION admin_logs_kept();

CREATE TRIGGER admin_logs_kept BEFORE UPDATE OR DELETE ON admin_logs
  FOR EACH ROW EXECUTE FUNCTION admin_logs_kept();

CREATE TRIGGER admin_logs_kept_truncate BEFORE TRUNCATE ON admin_logs
  FOR EACH STATEMENT EXECUTE FUNCTION admin_logs_kept();

CREATE TRIGGER admin_user_auth_attempts_kept BEFORE UPDATE OR DELETE ON admin_user_auth_attempts
  FOR EACH ROW EXECUTE FUNCTION admin_user_auth_attempts_kept();

CREATE TRIGGER admin_user_permissions_kept BEFORE DELETE ON admin_user_permissions
  FOR EACH ROW EXECUTE FUNCTION admin_user_permissions_kept();

CREATE TRIGGER admin_user_permissions_kept_truncate BEFORE TRUNCATE ON admin_user_permissions
  FOR EACH STATEMENT EXECUTE FUNCTION admin_user_permissions_kept();

CREATE TRIGGER crons_kept BEFORE DELETE ON crons
  FOR EACH ROW EXECUTE FUNCTION crons_kept();

CREATE TRIGGER crons_kept_truncate BEFORE TRUNCATE ON crons
  FOR EACH STATEMENT EXECUTE FUNCTION crons_kept();

CREATE TRIGGER key_checks_fixed BEFORE UPDATE OR DELETE ON key_checks
  FOR EACH ROW EXECUTE FUNCTION key_checks_fixed();

CREATE TRIGGER key_checks_fixed_truncate BEFORE TRUNCATE ON key_checks
  FOR EACH STATEMENT EXECUTE FUNCTION key_checks_fixed();
