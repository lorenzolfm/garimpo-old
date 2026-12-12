use tokio::io::AsyncReadExt as _;
use tokio::io::AsyncSeekExt as _;

const DEFAULT_LOCAL_PATH: &str = "/run/current-system/sw/bin:/usr/local/bin:/usr/bin:/bin";
const RETAINED_TERMINAL_JOBS_MAX: usize = 1_024;

const _: () = assert!(RETAINED_TERMINAL_JOBS_MAX > 0);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LocalRunnerConfig {
    pub base_dir: std::path::PathBuf,
    pub path: Option<String>,
    pub budget: crate::spec::ResourceBudget,
}

impl LocalRunnerConfig {
    #[must_use]
    pub fn new(base_dir: std::path::PathBuf) -> Self {
        Self {
            base_dir,
            path: Some(DEFAULT_LOCAL_PATH.to_owned()),
            budget: crate::spec::ResourceBudget::default(),
        }
    }

    pub fn validate(&self) -> Result<(), crate::error::RunnerError> {
        if self.base_dir.as_os_str().is_empty() {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "base_dir",
                reason: "must not be empty".to_owned(),
            });
        }
        if let Some(path) = &self.path
            && path.contains('\0')
        {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "path",
                reason: "must not contain NUL bytes".to_owned(),
            });
        }
        Ok(())
    }
}

enum LocalJobLifecycle {
    Spawning { cancel_requested: bool },
    Running { cancel_tx: tokio::sync::oneshot::Sender<()> },
    Cancelling,
    Terminal(crate::spec::JobState),
}

impl LocalJobLifecycle {
    const fn is_terminal(&self) -> bool {
        matches!(self, Self::Terminal(_))
    }

    const fn is_spawning(&self) -> bool {
        matches!(self, Self::Spawning { .. })
    }

    fn job_state(&self) -> crate::spec::JobState {
        match self {
            Self::Spawning { .. } => crate::spec::JobState::Pending,
            Self::Running { .. } | Self::Cancelling => crate::spec::JobState::Running,
            Self::Terminal(state) => state.clone(),
        }
    }
}

struct LocalJobEntry {
    lifecycle: LocalJobLifecycle,
    log_path: std::path::PathBuf,
    job_dir: std::path::PathBuf,
    done_rx: tokio::sync::watch::Receiver<bool>,
}

struct LocalJobStore {
    entries: std::collections::HashMap<crate::spec::JobHandle, LocalJobEntry>,
    terminal_order: std::collections::VecDeque<crate::spec::JobHandle>,
}

impl LocalJobStore {
    fn new() -> Self {
        Self {
            entries: std::collections::HashMap::new(),
            terminal_order: std::collections::VecDeque::new(),
        }
    }

    fn active_count(&self) -> u32 {
        let count = self.entries.values().filter(|entry| !entry.lifecycle.is_terminal()).count();
        u32::try_from(count).unwrap_or(u32::MAX)
    }

    fn record_terminal(
        &mut self,
        handle: &crate::spec::JobHandle,
        final_state: crate::spec::JobState,
    ) {
        assert!(final_state.is_terminal());
        if let Some(entry) = self.entries.get_mut(handle) {
            assert!(!entry.lifecycle.is_terminal());
            entry.lifecycle = LocalJobLifecycle::Terminal(final_state);
            self.terminal_order.push_back(handle.clone());
            while self.terminal_order.len() > RETAINED_TERMINAL_JOBS_MAX {
                let Some(oldest) = self.terminal_order.pop_front() else {
                    break;
                };
                if self.entries.get(&oldest).is_some_and(|item| item.lifecycle.is_terminal()) {
                    let evicted = self.entries.remove(&oldest);
                    assert!(evicted.is_some());
                }
            }
            assert!(self.terminal_order.len() <= RETAINED_TERMINAL_JOBS_MAX);
        }
    }
}

#[derive(Clone)]
pub struct LocalRunner {
    config: LocalRunnerConfig,
    jobs: std::sync::Arc<tokio::sync::Mutex<LocalJobStore>>,
}

impl std::fmt::Debug for LocalRunner {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("LocalRunner").field("config", &self.config).finish_non_exhaustive()
    }
}

impl LocalRunner {
    pub fn new(config: LocalRunnerConfig) -> Result<Self, crate::error::RunnerError> {
        config.validate()?;
        Ok(Self {
            config,
            jobs: std::sync::Arc::new(tokio::sync::Mutex::new(LocalJobStore::new())),
        })
    }

    pub async fn job_dir(
        &self,
        handle: &crate::spec::JobHandle,
    ) -> Result<std::path::PathBuf, crate::error::RunnerError> {
        let store = self.jobs.lock().await;
        let Some(entry) = store.entries.get(handle) else {
            return Err(crate::error::RunnerError::NotFound { handle: handle.as_str().to_owned() });
        };
        Ok(entry.job_dir.clone())
    }
}

#[async_trait::async_trait]
impl crate::spec::Runner for LocalRunner {
    async fn submit(
        &self,
        spec: &crate::spec::RunSpec,
    ) -> Result<crate::spec::JobHandle, crate::error::RunnerError> {
        spec.validate_for_local(&self.config.budget)?;
        let Some((program, cmd_args)) = spec.command.split_first() else {
            unreachable!();
        };

        let handle = crate::spec::JobHandle::for_run(spec.run_id);
        let job_dir = self.config.base_dir.join(handle.as_str());
        let work_dir = job_dir.join("work");
        let tmp_dir = job_dir.join("tmp");
        let data_dir = job_dir.join("data");
        let log_path = job_dir.join("run.log");

        let (done_tx, done_rx) = tokio::sync::watch::channel(false);
        let max_jobs = self.config.budget.max_concurrent_jobs.get();
        {
            let mut store = self.jobs.lock().await;
            if store.entries.contains_key(&handle) {
                return Err(crate::error::RunnerError::AlreadyExists {
                    handle: handle.as_str().to_owned(),
                });
            }
            let active = store.active_count();
            assert!(active <= max_jobs);
            if active >= max_jobs {
                return Err(crate::error::RunnerError::CapacityExceeded { active, max: max_jobs });
            }
            let previous = store.entries.insert(
                handle.clone(),
                LocalJobEntry {
                    lifecycle: LocalJobLifecycle::Spawning { cancel_requested: false },
                    log_path: log_path.clone(),
                    job_dir: job_dir.clone(),
                    done_rx,
                },
            );
            assert!(previous.is_none());
            assert!(store.active_count() <= max_jobs);
        }

        let spawn_result = spawn_local_child(
            &self.config,
            spec,
            &handle,
            program,
            cmd_args,
            &work_dir,
            &tmp_dir,
            &data_dir,
            &log_path,
        )
        .await;
        let mut child = match spawn_result {
            Ok(child) => child,
            Err(error) => {
                let mut store = self.jobs.lock().await;
                let removed = store.entries.remove(&handle);
                assert!(removed.is_some());
                drop(done_tx);
                return Err(error);
            },
        };

        let (cancel_tx, cancel_rx) = tokio::sync::oneshot::channel();
        let cancelled_during_spawn = {
            let mut store = self.jobs.lock().await;
            let Some(entry) = store.entries.get_mut(&handle) else {
                unreachable!();
            };
            match entry.lifecycle {
                LocalJobLifecycle::Spawning { cancel_requested: true } => {
                    entry.lifecycle = LocalJobLifecycle::Cancelling;
                    true
                },
                LocalJobLifecycle::Spawning { cancel_requested: false } => {
                    entry.lifecycle = LocalJobLifecycle::Running { cancel_tx };
                    false
                },
                LocalJobLifecycle::Running { .. }
                | LocalJobLifecycle::Cancelling
                | LocalJobLifecycle::Terminal(_) => unreachable!(),
            }
        };

        if cancelled_during_spawn {
            terminate_child(&mut child).await;
            {
                let mut store = self.jobs.lock().await;
                store.record_terminal(&handle, crate::spec::JobState::Cancelled);
            }
            done_tx.send_modify(|done| *done = true);
            return Ok(handle);
        }

        let deadline = std::time::Duration::from_secs(u64::from(spec.deadline_seconds.get()));
        let jobs = std::sync::Arc::clone(&self.jobs);
        let monitor_handle = handle.clone();
        let monitor = tokio::spawn(async move {
            let final_state = monitor_child(child, deadline, cancel_rx).await;
            {
                let mut store = jobs.lock().await;
                store.record_terminal(&monitor_handle, final_state);
            }
            done_tx.send_modify(|done| *done = true);
        });
        drop(monitor);

        Ok(handle)
    }

    async fn poll(
        &self,
        handle: &crate::spec::JobHandle,
    ) -> Result<crate::spec::JobState, crate::error::RunnerError> {
        let store = self.jobs.lock().await;
        let Some(entry) = store.entries.get(handle) else {
            return Err(crate::error::RunnerError::NotFound { handle: handle.as_str().to_owned() });
        };
        Ok(entry.lifecycle.job_state())
    }

    async fn cancel(
        &self,
        handle: &crate::spec::JobHandle,
    ) -> Result<(), crate::error::RunnerError> {
        let (cancel_tx, mut done_rx) = {
            let mut store = self.jobs.lock().await;
            let Some(entry) = store.entries.get_mut(handle) else {
                return Err(crate::error::RunnerError::NotFound {
                    handle: handle.as_str().to_owned(),
                });
            };
            match &mut entry.lifecycle {
                LocalJobLifecycle::Terminal(_) => return Ok(()),
                LocalJobLifecycle::Spawning { cancel_requested } => {
                    *cancel_requested = true;
                    (None, entry.done_rx.clone())
                },
                LocalJobLifecycle::Cancelling => (None, entry.done_rx.clone()),
                LocalJobLifecycle::Running { .. } => {
                    let previous =
                        std::mem::replace(&mut entry.lifecycle, LocalJobLifecycle::Cancelling);
                    let LocalJobLifecycle::Running { cancel_tx } = previous else {
                        unreachable!();
                    };
                    (Some(cancel_tx), entry.done_rx.clone())
                },
            }
        };

        if let Some(tx) = cancel_tx
            && tx.send(()).is_err()
        {
            tracing::debug!(%handle, "local job finished before cancel signal arrived");
        }
        if let Err(error) = done_rx.wait_for(|&done| done).await {
            tracing::debug!(%handle, %error, "local job monitor closed before completion");
        }
        Ok(())
    }

    async fn read_logs(
        &self,
        handle: &crate::spec::JobHandle,
        offset: u64,
        max_bytes: usize,
    ) -> Result<crate::spec::LogChunk, crate::error::RunnerError> {
        let (log_path, is_spawning, is_terminal) = {
            let store = self.jobs.lock().await;
            let Some(entry) = store.entries.get(handle) else {
                return Err(crate::error::RunnerError::NotFound {
                    handle: handle.as_str().to_owned(),
                });
            };
            (entry.log_path.clone(), entry.lifecycle.is_spawning(), entry.lifecycle.is_terminal())
        };

        let capped = max_bytes.min(crate::spec::LOG_READ_MAX_BYTES);
        let mut file = match tokio::fs::File::open(&log_path).await {
            Ok(file) => file,
            Err(source) if is_spawning && source.kind() == std::io::ErrorKind::NotFound => {
                return Ok(crate::spec::LogChunk {
                    bytes: Vec::new(),
                    next_offset: offset,
                    complete: false,
                });
            },
            Err(source) => {
                return Err(crate::error::RunnerError::Io {
                    context: "open local run log file",
                    source,
                });
            },
        };
        let total_len = file
            .metadata()
            .await
            .map_err(|source| crate::error::RunnerError::Io {
                context: "stat local run log file",
                source,
            })?
            .len();

        if offset >= total_len || capped == 0 {
            return Ok(crate::spec::LogChunk {
                bytes: Vec::new(),
                next_offset: offset,
                complete: is_terminal && offset >= total_len,
            });
        }

        let sought = file.seek(std::io::SeekFrom::Start(offset)).await.map_err(|source| {
            crate::error::RunnerError::Io { context: "seek local run log file", source }
        })?;
        assert_eq!(sought, offset);

        let remaining = usize::try_from(total_len.saturating_sub(offset)).unwrap_or(capped);
        let to_read = remaining.min(capped);
        assert!(to_read > 0);
        assert!(to_read <= capped);

        let to_read_u64 = u64::try_from(to_read).unwrap_or(u64::MAX);
        let mut buffer = Vec::with_capacity(to_read);
        let read_bytes =
            file.take(to_read_u64).read_to_end(&mut buffer).await.map_err(|source| {
                crate::error::RunnerError::Io { context: "read local run log file", source }
            })?;
        assert_eq!(read_bytes, buffer.len());
        assert!(buffer.len() <= to_read);

        let delta = u64::try_from(buffer.len()).unwrap_or(u64::MAX);
        let next_offset = offset.saturating_add(delta);
        assert!(next_offset >= offset);
        let complete = is_terminal && next_offset >= total_len;
        Ok(crate::spec::LogChunk { bytes: buffer, next_offset, complete })
    }
}

async fn spawn_local_child(
    config: &LocalRunnerConfig,
    spec: &crate::spec::RunSpec,
    handle: &crate::spec::JobHandle,
    program: &str,
    cmd_args: &[String],
    work_dir: &std::path::Path,
    tmp_dir: &std::path::Path,
    data_dir: &std::path::Path,
    log_path: &std::path::Path,
) -> Result<tokio::process::Child, crate::error::RunnerError> {
    tokio::fs::create_dir_all(work_dir).await.map_err(|source| crate::error::RunnerError::Io {
        context: "create local job work directory",
        source,
    })?;
    tokio::fs::create_dir_all(tmp_dir).await.map_err(|source| crate::error::RunnerError::Io {
        context: "create local job tmp directory",
        source,
    })?;
    tokio::fs::create_dir_all(data_dir).await.map_err(|source| crate::error::RunnerError::Io {
        context: "create local job data directory",
        source,
    })?;

    let stdout_async =
        tokio::fs::OpenOptions::new().create_new(true).write(true).open(log_path).await.map_err(
            |source| {
                if source.kind() == std::io::ErrorKind::AlreadyExists {
                    crate::error::RunnerError::AlreadyExists { handle: handle.as_str().to_owned() }
                } else {
                    crate::error::RunnerError::Io { context: "create local run log file", source }
                }
            },
        )?;
    let stdout_file = stdout_async.into_std().await;
    let stderr_file = stdout_file.try_clone().map_err(|source| crate::error::RunnerError::Io {
        context: "clone local run log handle for stderr",
        source,
    })?;

    let mut command = tokio::process::Command::new(program);
    command
        .args(cmd_args)
        .args(&spec.args)
        .current_dir(work_dir)
        .env_clear()
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::from(stdout_file))
        .stderr(std::process::Stdio::from(stderr_file))
        .kill_on_drop(true);

    if let Some(path) = &config.path {
        command.env("PATH", path);
    }
    for (key, value) in &spec.env {
        assert!(!crate::spec::is_reserved_env_key(key));
        command.env(key, value);
    }
    command
        .env("HOME", work_dir)
        .env("TMPDIR", tmp_dir)
        .env("GARIMPO_RUN_ID", spec.run_id.to_string())
        .env("GARIMPO_PROJECT", &spec.project_slug)
        .env("GARIMPO_TARGET", &spec.target_name)
        .env("GARIMPO_KIND", spec.kind.as_str())
        .env("GARIMPO_COMMIT_REF", &spec.commit_ref)
        .env("GARIMPO_DATA_DIR", data_dir);

    command.spawn().map_err(|source| crate::error::RunnerError::Io {
        context: "spawn local runner subprocess",
        source,
    })
}

async fn monitor_child(
    mut child: tokio::process::Child,
    deadline: std::time::Duration,
    cancel_rx: tokio::sync::oneshot::Receiver<()>,
) -> crate::spec::JobState {
    let sleep = tokio::time::sleep(deadline);
    tokio::pin!(sleep);
    tokio::pin!(cancel_rx);

    tokio::select! {
        status = child.wait() => map_exit_status(status),
        () = &mut sleep => {
            terminate_child(&mut child).await;
            crate::spec::JobState::TimedOut
        },
        cancelled = &mut cancel_rx => {
            match cancelled {
                Ok(()) => {
                    terminate_child(&mut child).await;
                    crate::spec::JobState::Cancelled
                },
                Err(_dropped) => {
                    tokio::select! {
                        status = child.wait() => map_exit_status(status),
                        () = &mut sleep => {
                            terminate_child(&mut child).await;
                            crate::spec::JobState::TimedOut
                        },
                    }
                },
            }
        },
    }
}

async fn terminate_child(child: &mut tokio::process::Child) {
    if let Err(error) = child.kill().await {
        tracing::warn!(%error, "failed to kill local runner child process");
    }
    if let Err(error) = child.wait().await {
        tracing::warn!(%error, "failed to reap local runner child process");
    }
}

fn map_exit_status(
    status: Result<std::process::ExitStatus, std::io::Error>,
) -> crate::spec::JobState {
    match status {
        Ok(exit) if exit.success() => crate::spec::JobState::Succeeded,
        Ok(exit) => crate::spec::JobState::Failed {
            exit_code: exit.code(),
            reason: exit.code().map_or_else(
                || "terminated by signal".to_owned(),
                |code| format!("exited with status {code}"),
            ),
        },
        Err(error) => crate::spec::JobState::Failed {
            exit_code: None,
            reason: format!("wait failed: {error}"),
        },
    }
}

#[cfg(test)]
mod tests {
    use crate::spec::Runner as _;

    #[test]
    fn local_runner_config_validation_and_debug_format() {
        let empty = crate::local::LocalRunner::new(crate::local::LocalRunnerConfig::new(
            std::path::PathBuf::new(),
        ))
        .unwrap_err();
        assert!(matches!(
            empty,
            crate::error::RunnerError::InvalidConfig { field: "base_dir", .. }
        ));

        let mut bad_path =
            crate::local::LocalRunnerConfig::new(std::path::PathBuf::from("/tmp/garimpo-local"));
        bad_path.path = Some("/usr/bin\0evil".to_owned());
        let nul_err = crate::local::LocalRunner::new(bad_path).unwrap_err();
        assert!(matches!(nul_err, crate::error::RunnerError::InvalidConfig { field: "path", .. }));

        let valid = crate::local::LocalRunner::new(crate::local::LocalRunnerConfig::new(
            std::path::PathBuf::from("/tmp/garimpo-local-debug"),
        ))
        .unwrap();
        let debug = format!("{valid:?}");
        assert!(debug.contains("LocalRunner"));
        assert!(debug.contains("garimpo-local-debug"));
    }

    #[test]
    fn local_job_store_evicts_oldest_terminal_entries_past_cap() {
        let mut store = crate::local::LocalJobStore::new();
        let mut handles = Vec::with_capacity(crate::local::RETAINED_TERMINAL_JOBS_MAX + 1);

        for index in 0..=crate::local::RETAINED_TERMINAL_JOBS_MAX {
            let id = uuid::Uuid::from_u128(u128::try_from(index + 1).unwrap());
            let handle = crate::spec::JobHandle::for_run(id);
            let (_tx, done_rx) = tokio::sync::watch::channel(false);
            store.entries.insert(
                handle.clone(),
                crate::local::LocalJobEntry {
                    lifecycle: crate::local::LocalJobLifecycle::Spawning {
                        cancel_requested: false,
                    },
                    log_path: std::path::PathBuf::from("/tmp/run.log"),
                    job_dir: std::path::PathBuf::from("/tmp"),
                    done_rx,
                },
            );
            store.record_terminal(&handle, crate::spec::JobState::Succeeded);
            handles.push(handle);

            if index + 1 == crate::local::RETAINED_TERMINAL_JOBS_MAX {
                assert_eq!(store.entries.len(), crate::local::RETAINED_TERMINAL_JOBS_MAX);
                assert!(store.entries.contains_key(&handles[0]));
            }
        }

        assert_eq!(store.entries.len(), crate::local::RETAINED_TERMINAL_JOBS_MAX);
        assert!(!store.entries.contains_key(&handles[0]));
        assert!(store.entries.contains_key(&handles[1]));
        assert!(store.entries.contains_key(handles.last().unwrap()));
    }

    #[tokio::test]
    async fn read_logs_handles_spawning_missing_and_unreadable_log_paths() {
        let dir = std::env::temp_dir()
            .join(format!("garimpo-local-logs-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let blocker = dir.join("not-a-dir");
        std::fs::write(&blocker, b"x").unwrap();

        let local =
            crate::local::LocalRunner::new(crate::local::LocalRunnerConfig::new(dir.clone()))
                .unwrap();

        let spawning_missing = crate::spec::JobHandle::for_run(uuid::Uuid::from_u128(1));
        let spawning_not_dir = crate::spec::JobHandle::for_run(uuid::Uuid::from_u128(2));
        let terminal_missing = crate::spec::JobHandle::for_run(uuid::Uuid::from_u128(3));
        {
            let mut store = local.jobs.lock().await;
            let (_tx1, rx1) = tokio::sync::watch::channel(false);
            store.entries.insert(
                spawning_missing.clone(),
                crate::local::LocalJobEntry {
                    lifecycle: crate::local::LocalJobLifecycle::Spawning {
                        cancel_requested: false,
                    },
                    log_path: dir.join("missing-spawning.log"),
                    job_dir: dir.clone(),
                    done_rx: rx1,
                },
            );
            let (_tx2, rx2) = tokio::sync::watch::channel(false);
            store.entries.insert(
                spawning_not_dir.clone(),
                crate::local::LocalJobEntry {
                    lifecycle: crate::local::LocalJobLifecycle::Spawning {
                        cancel_requested: false,
                    },
                    log_path: blocker.join("run.log"),
                    job_dir: dir.clone(),
                    done_rx: rx2,
                },
            );
            let (_tx3, rx3) = tokio::sync::watch::channel(true);
            store.entries.insert(
                terminal_missing.clone(),
                crate::local::LocalJobEntry {
                    lifecycle: crate::local::LocalJobLifecycle::Terminal(
                        crate::spec::JobState::Succeeded,
                    ),
                    log_path: dir.join("missing-terminal.log"),
                    job_dir: dir.clone(),
                    done_rx: rx3,
                },
            );
        }

        let chunk = local.read_logs(&spawning_missing, 5, 100).await.unwrap();
        assert_eq!(chunk.bytes, b"");
        assert_eq!(chunk.next_offset, 5);
        assert!(!chunk.complete);

        let not_dir_err = local.read_logs(&spawning_not_dir, 0, 100).await.unwrap_err();
        assert!(matches!(not_dir_err, crate::error::RunnerError::Io { .. }), "{not_dir_err:?}");

        let missing_err = local.read_logs(&terminal_missing, 0, 100).await.unwrap_err();
        assert!(matches!(missing_err, crate::error::RunnerError::Io { .. }), "{missing_err:?}");

        let removed = std::fs::remove_dir_all(&dir);
        drop(removed);
    }

    #[tokio::test]
    async fn terminate_child_kills_and_reaps_running_process() {
        let mut command = tokio::process::Command::new("/bin/sh");
        command.args(["-c", "exec sleep 30"]).kill_on_drop(true);
        let mut child = command.spawn().unwrap();
        assert!(child.id().is_some());

        crate::local::terminate_child(&mut child).await;
        assert!(child.id().is_none());
    }
}
