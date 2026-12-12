use runner::Runner as _;

struct TempDir(std::path::PathBuf);

impl TempDir {
    fn new(prefix: &str) -> std::io::Result<Self> {
        let dir = std::env::temp_dir()
            .join(format!("garimpo-{prefix}-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir)?;
        Ok(Self(dir))
    }

    fn path(&self) -> &std::path::Path {
        self.0.as_path()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let removed = std::fs::remove_dir_all(&self.0);
        drop(removed);
    }
}

fn test_local_config(base_dir: std::path::PathBuf) -> runner::LocalRunnerConfig {
    let mut config = runner::LocalRunnerConfig::new(base_dir);
    #[expect(
        clippy::disallowed_methods,
        reason = "Nix build sandbox provides coreutils such as sleep only on PATH"
    )]
    if let Ok(path) = std::env::var("PATH")
        && !path.is_empty()
    {
        config.path = Some(path);
    }
    config
}

const fn nonzero(value: u32) -> std::num::NonZeroU32 {
    match std::num::NonZeroU32::new(value) {
        Some(non_zero) => non_zero,
        None => unreachable!(),
    }
}

fn sh_spec(script: &str, deadline_seconds: u32) -> runner::RunSpec {
    let mut env = std::collections::BTreeMap::new();
    env.insert("CUSTOM_VAR".to_owned(), "custom-value".to_owned());
    runner::RunSpec {
        run_id: uuid::Uuid::new_v4(),
        project_slug: "elo".to_owned(),
        target_name: "local_target".to_owned(),
        kind: runner::RunKind::Mutation,
        image: String::new(),
        command: vec!["/bin/sh".to_owned(), "-c".to_owned(), script.to_owned()],
        args: Vec::new(),
        env,
        commit_ref: "abc1234".to_owned(),
        cpu_millicores: nonzero(1_000),
        memory_mib: nonzero(512),
        deadline_seconds: nonzero(deadline_seconds),
        data_mount_path: "/data".to_owned(),
    }
}

async fn wait_until_terminal(
    local: &runner::LocalRunner,
    handle: &runner::JobHandle,
    timeout: std::time::Duration,
) -> Result<runner::JobState, Box<dyn std::error::Error + Send + Sync>> {
    let started = tokio::time::Instant::now();
    loop {
        let state = local.poll(handle).await?;
        if state.is_terminal() {
            return Ok(state);
        }
        if started.elapsed() >= timeout {
            return Err(format!("job {handle} did not finish within {timeout:?}").into());
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn local_runner_succeeds_captures_logs_and_isolates_directories_and_env() {
    let temp = TempDir::new("local-ok").unwrap();
    let local = runner::LocalRunner::new(test_local_config(temp.path().to_path_buf())).unwrap();

    let script = concat!(
        "printf 'out:%s:%s:%s:%s\\n' ",
        "\"$GARIMPO_PROJECT\" \"$GARIMPO_TARGET\" \"$GARIMPO_KIND\" \"$CUSTOM_VAR\"; ",
        "printf 'err:%s\\n' \"$GARIMPO_COMMIT_REF\" >&2; ",
        "printf 'secret_leaked=%s\\n' \"${CARGO_PKG_NAME:-none}\"; ",
        "printf 'artifact' > \"$GARIMPO_DATA_DIR/result.txt\"; ",
        "printf 'scratch' > \"$TMPDIR/temp.txt\"",
    );
    let spec = sh_spec(script, 10);
    let handle = local.submit(&spec).await.unwrap();

    let state =
        wait_until_terminal(&local, &handle, std::time::Duration::from_secs(5)).await.unwrap();
    assert_eq!(state, runner::JobState::Succeeded);

    let zero = local.read_logs(&handle, 0, 0).await.unwrap();
    assert_eq!(zero.bytes, b"");
    assert_eq!(zero.next_offset, 0);
    assert!(!zero.complete);

    let first = local.read_logs(&handle, 0, 12).await.unwrap();
    assert_eq!(first.bytes.len(), 12);
    assert_eq!(first.next_offset, 12);
    assert!(!first.complete);

    let rest = local.read_logs(&handle, first.next_offset, 4_096).await.unwrap();
    assert!(rest.complete);

    let past_end = local.read_logs(&handle, rest.next_offset + 50, 4_096).await.unwrap();
    assert_eq!(past_end.bytes, Vec::<u8>::new());
    assert_eq!(past_end.next_offset, rest.next_offset + 50);
    assert!(past_end.complete);

    let mut combined = first.bytes;
    combined.extend_from_slice(&rest.bytes);
    let log_text = String::from_utf8(combined).unwrap();
    assert!(log_text.contains("out:elo:local_target:mutation:custom-value"), "{log_text}");
    assert!(log_text.contains("err:abc1234"), "{log_text}");
    assert!(log_text.contains("secret_leaked=none"), "{log_text}");

    let job_dir = local.job_dir(&handle).await.unwrap();
    let artifact = std::fs::read_to_string(job_dir.join("data/result.txt")).unwrap();
    assert_eq!(artifact, "artifact");
    let scratch = std::fs::read_to_string(job_dir.join("tmp/temp.txt")).unwrap();
    assert_eq!(scratch, "scratch");
}

#[tokio::test]
async fn local_runner_reports_nonzero_exit_code_and_stderr() {
    let temp = TempDir::new("local-fail").unwrap();
    let local = runner::LocalRunner::new(test_local_config(temp.path().to_path_buf())).unwrap();

    let spec = sh_spec("printf 'boom\\n' >&2; exit 42", 10);
    let handle = local.submit(&spec).await.unwrap();

    let state =
        wait_until_terminal(&local, &handle, std::time::Duration::from_secs(5)).await.unwrap();
    assert!(
        matches!(
            state,
            runner::JobState::Failed { exit_code: Some(42), ref reason }
                if reason.contains("42")
        ),
        "{state:?}",
    );

    let logs = local.read_logs(&handle, 0, 4_096).await.unwrap();
    assert!(logs.complete);
    assert_eq!(logs.text_lossy(), "boom\n");
}

#[tokio::test]
async fn local_runner_enforces_deadline_timeout() {
    let temp = TempDir::new("local-timeout").unwrap();
    let local = runner::LocalRunner::new(test_local_config(temp.path().to_path_buf())).unwrap();

    let spec = sh_spec("printf 'starting\\n'; exec sleep 30", 1);
    let handle = local.submit(&spec).await.unwrap();

    let started = tokio::time::Instant::now();
    let state =
        wait_until_terminal(&local, &handle, std::time::Duration::from_secs(5)).await.unwrap();
    assert_eq!(state, runner::JobState::TimedOut);
    assert!(started.elapsed() >= std::time::Duration::from_millis(900));
    assert!(started.elapsed() < std::time::Duration::from_secs(5));

    let logs = local.read_logs(&handle, 0, 4_096).await.unwrap();
    assert!(logs.complete);
    assert!(logs.text_lossy().contains("starting"), "{}", logs.text_lossy());
}

#[tokio::test]
async fn local_runner_cancels_running_job_and_is_idempotent() {
    let temp = TempDir::new("local-cancel").unwrap();
    let local = runner::LocalRunner::new(test_local_config(temp.path().to_path_buf())).unwrap();

    let spec = sh_spec("printf 'running\\n'; exec sleep 30", 60);
    let handle = local.submit(&spec).await.unwrap();
    assert_eq!(local.poll(&handle).await.unwrap(), runner::JobState::Running);

    let running_eof = local.read_logs(&handle, 10_000, 100).await.unwrap();
    assert_eq!(running_eof.bytes, b"");
    assert!(!running_eof.complete);

    local.cancel(&handle).await.unwrap();
    assert_eq!(local.poll(&handle).await.unwrap(), runner::JobState::Cancelled);

    local.cancel(&handle).await.unwrap();
    assert_eq!(local.poll(&handle).await.unwrap(), runner::JobState::Cancelled);
}

#[tokio::test]
async fn local_runner_enforces_concurrency_cap_and_releases_slots() {
    let temp = TempDir::new("local-cap").unwrap();
    let mut config = test_local_config(temp.path().to_path_buf());
    config.budget.max_concurrent_jobs = std::num::NonZeroU32::new(1).unwrap();
    let local = runner::LocalRunner::new(config).unwrap();

    let first_spec = sh_spec("exec sleep 30", 60);
    let first_handle = local.submit(&first_spec).await.unwrap();

    let second_spec = sh_spec("printf 'ok\\n'", 10);
    let rejected = local.submit(&second_spec).await.unwrap_err();
    assert!(
        matches!(rejected, runner::RunnerError::CapacityExceeded { active: 1, max: 1 }),
        "{rejected:?}",
    );

    local.cancel(&first_handle).await.unwrap();
    let second_handle = local.submit(&second_spec).await.unwrap();
    let state = wait_until_terminal(&local, &second_handle, std::time::Duration::from_secs(5))
        .await
        .unwrap();
    assert_eq!(state, runner::JobState::Succeeded);
}

#[tokio::test]
async fn local_runner_rejects_reserved_runner_environment_overrides() {
    let temp = TempDir::new("local-env").unwrap();
    let local = runner::LocalRunner::new(test_local_config(temp.path().to_path_buf())).unwrap();

    let mut spec = sh_spec("printf 'should-not-run\\n'", 10);
    spec.env.insert("GARIMPO_DATA_DIR".to_owned(), "/etc".to_owned());
    let err = local.submit(&spec).await.unwrap_err();
    assert!(matches!(err, runner::RunnerError::InvalidSpec { field: "env", .. }), "{err:?}");
}

#[tokio::test]
async fn local_runner_rejects_preexisting_log_file_and_caps_large_reads() {
    let temp = TempDir::new("local-bounds").unwrap();
    let local = runner::LocalRunner::new(test_local_config(temp.path().to_path_buf())).unwrap();

    let occupied_spec = sh_spec("printf 'never\\n'", 10);
    let occupied_handle = runner::JobHandle::for_run(occupied_spec.run_id);
    let occupied_dir = temp.path().join(occupied_handle.as_str());
    std::fs::create_dir_all(&occupied_dir).unwrap();
    std::fs::write(occupied_dir.join("run.log"), b"existing").unwrap();

    let occupied_err = local.submit(&occupied_spec).await.unwrap_err();
    assert!(matches!(occupied_err, runner::RunnerError::AlreadyExists { .. }), "{occupied_err:?}");

    let big_spec = sh_spec("true", 10);
    let big_handle = local.submit(&big_spec).await.unwrap();
    let state =
        wait_until_terminal(&local, &big_handle, std::time::Duration::from_secs(5)).await.unwrap();
    assert_eq!(state, runner::JobState::Succeeded);

    let job_dir = local.job_dir(&big_handle).await.unwrap();
    let cap = 4 * 1024 * 1024;
    std::fs::write(job_dir.join("run.log"), vec![b'x'; cap + 1]).unwrap();

    let first = local.read_logs(&big_handle, 0, usize::MAX).await.unwrap();
    assert_eq!(first.bytes.len(), cap);
    assert_eq!(first.next_offset, u64::try_from(cap).unwrap());
    assert!(!first.complete);

    let second = local.read_logs(&big_handle, first.next_offset, usize::MAX).await.unwrap();
    assert_eq!(second.bytes, b"x");
    assert!(second.complete);
}
