use tokio::io::AsyncReadExt as _;
use tokio::io::AsyncSeekExt as _;

const DEFAULT_LOCAL_PATH: &str = "/run/current-system/sw/bin:/usr/local/bin:/usr/bin:/bin";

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
        self.budget.validate()?;
        if self.base_dir.as_os_str().is_empty() {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "base_dir",
                reason: "must not be empty".to_owned(),
            });
        }
        Ok(())
    }
}

struct LocalJobEntry {
    state: crate::spec::JobState,
    log_path: std::path::PathBuf,
    job_dir: std::path::PathBuf,
    cancel_tx: Option<tokio::sync::oneshot::Sender<()>>,
    done_rx: tokio::sync::watch::Receiver<bool>,
}

#[derive(Clone)]
pub struct LocalRunner {
    config: LocalRunnerConfig,
    jobs: std::sync::Arc<
        tokio::sync::Mutex<std::collections::HashMap<crate::spec::JobHandle, LocalJobEntry>>,
    >,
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
            jobs: std::sync::Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
        })
    }

    pub async fn job_dir(
        &self,
        handle: &crate::spec::JobHandle,
    ) -> Result<std::path::PathBuf, crate::error::RunnerError> {
        let jobs = self.jobs.lock().await;
        let Some(entry) = jobs.get(handle) else {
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
        self.config.validate()?;
        spec.validate_for_local(&self.config.budget)?;

        let handle = crate::spec::JobHandle::for_run(spec.run_id);
        let job_dir = self.config.base_dir.join(handle.as_str());
        let work_dir = job_dir.join("work");
        let tmp_dir = job_dir.join("tmp");
        let data_dir = job_dir.join("data");
        let log_path = job_dir.join("run.log");

        let (done_tx, done_rx) = tokio::sync::watch::channel(false);
        {
            let mut jobs = self.jobs.lock().await;
            if jobs.contains_key(&handle) {
                return Err(crate::error::RunnerError::AlreadyExists {
                    handle: handle.as_str().to_owned(),
                });
            }
            let active = jobs.values().filter(|entry| !entry.state.is_terminal()).count();
            if active >= self.config.budget.max_concurrent_jobs {
                return Err(crate::error::RunnerError::CapacityExceeded {
                    active,
                    max: self.config.budget.max_concurrent_jobs,
                });
            }
            jobs.insert(
                handle.clone(),
                LocalJobEntry {
                    state: crate::spec::JobState::Pending,
                    log_path: log_path.clone(),
                    job_dir: job_dir.clone(),
                    cancel_tx: None,
                    done_rx,
                },
            );
        }

        let spawn_result =
            spawn_local_child(&self.config, spec, &work_dir, &tmp_dir, &data_dir, &log_path).await;
        let child = match spawn_result {
            Ok(child) => child,
            Err(error) => {
                let mut jobs = self.jobs.lock().await;
                let removed = jobs.remove(&handle);
                drop(removed);
                drop(done_tx);
                return Err(error);
            },
        };

        let (cancel_tx, cancel_rx) = tokio::sync::oneshot::channel();
        {
            let mut jobs = self.jobs.lock().await;
            if let Some(entry) = jobs.get_mut(&handle) {
                entry.state = crate::spec::JobState::Running;
                entry.cancel_tx = Some(cancel_tx);
            }
        }

        let deadline = std::time::Duration::from_secs(u64::from(spec.deadline_seconds));
        let jobs = std::sync::Arc::clone(&self.jobs);
        let monitor_handle = handle.clone();
        let monitor = tokio::spawn(async move {
            let final_state = monitor_child(child, deadline, cancel_rx).await;
            {
                let mut locked = jobs.lock().await;
                if let Some(entry) = locked.get_mut(&monitor_handle) {
                    entry.state = final_state;
                    entry.cancel_tx = None;
                }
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
        let jobs = self.jobs.lock().await;
        let Some(entry) = jobs.get(handle) else {
            return Err(crate::error::RunnerError::NotFound { handle: handle.as_str().to_owned() });
        };
        Ok(entry.state.clone())
    }

    async fn cancel(
        &self,
        handle: &crate::spec::JobHandle,
    ) -> Result<(), crate::error::RunnerError> {
        let (cancel_tx, mut done_rx) = {
            let mut jobs = self.jobs.lock().await;
            let Some(entry) = jobs.get_mut(handle) else {
                return Err(crate::error::RunnerError::NotFound {
                    handle: handle.as_str().to_owned(),
                });
            };
            if entry.state.is_terminal() {
                return Ok(());
            }
            (entry.cancel_tx.take(), entry.done_rx.clone())
        };

        if let Some(tx) = cancel_tx
            && tx.send(()).is_err()
        {
            tracing::debug!(%handle, "local job finished before cancel signal arrived");
        }
        let waited = done_rx.wait_for(|&done| done).await;
        drop(waited);
        Ok(())
    }

    async fn read_logs(
        &self,
        handle: &crate::spec::JobHandle,
        offset: u64,
        max_bytes: usize,
    ) -> Result<crate::spec::LogChunk, crate::error::RunnerError> {
        let (log_path, is_terminal) = {
            let jobs = self.jobs.lock().await;
            let Some(entry) = jobs.get(handle) else {
                return Err(crate::error::RunnerError::NotFound {
                    handle: handle.as_str().to_owned(),
                });
            };
            (entry.log_path.clone(), entry.state.is_terminal())
        };

        let capped = max_bytes.min(crate::spec::LOG_READ_MAX_BYTES);
        let mut file = tokio::fs::File::open(&log_path).await.map_err(|source| {
            crate::error::RunnerError::Io { context: "open local run log file", source }
        })?;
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
                next_offset: offset.min(total_len),
                complete: is_terminal && offset >= total_len,
            });
        }

        let sought = file.seek(std::io::SeekFrom::Start(offset)).await.map_err(|source| {
            crate::error::RunnerError::Io { context: "seek local run log file", source }
        })?;
        debug_assert_eq!(sought, offset);

        let remaining = usize::try_from(total_len.saturating_sub(offset)).unwrap_or(capped);
        let to_read = remaining.min(capped);
        let mut buffer = vec![0u8; to_read];
        let mut filled = 0usize;
        while filled < to_read {
            let read_now = file.read(&mut buffer[filled..]).await.map_err(|source| {
                crate::error::RunnerError::Io { context: "read local run log file", source }
            })?;
            if read_now == 0 {
                break;
            }
            filled = filled.saturating_add(read_now);
        }
        buffer.truncate(filled);

        let delta = u64::try_from(buffer.len()).unwrap_or(u64::MAX);
        let next_offset = offset.saturating_add(delta);
        let complete = is_terminal && next_offset >= total_len;
        Ok(crate::spec::LogChunk { bytes: buffer, next_offset, complete })
    }
}

async fn spawn_local_child(
    config: &LocalRunnerConfig,
    spec: &crate::spec::RunSpec,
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

    let stdout_file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(log_path)
        .map_err(|source| crate::error::RunnerError::Io {
            context: "create local run log file",
            source,
        })?;
    let stderr_file = stdout_file.try_clone().map_err(|source| crate::error::RunnerError::Io {
        context: "clone local run log handle for stderr",
        source,
    })?;

    let Some((program, cmd_args)) = spec.command.split_first() else {
        return Err(crate::error::RunnerError::InvalidSpec {
            field: "command",
            reason: "local runner requires a non-empty command".to_owned(),
        });
    };

    let mut command = tokio::process::Command::new(program);
    command
        .args(cmd_args)
        .args(&spec.args)
        .current_dir(work_dir)
        .env_clear()
        .env("HOME", work_dir)
        .env("TMPDIR", tmp_dir)
        .env("GARIMPO_RUN_ID", spec.run_id.to_string())
        .env("GARIMPO_PROJECT", &spec.project_slug)
        .env("GARIMPO_TARGET", &spec.target_name)
        .env("GARIMPO_KIND", spec.kind.as_str())
        .env("GARIMPO_COMMIT_REF", &spec.commit_ref)
        .env("GARIMPO_DATA_DIR", data_dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::from(stdout_file))
        .stderr(std::process::Stdio::from(stderr_file))
        .kill_on_drop(true);

    if let Some(path) = &config.path {
        command.env("PATH", path);
    }
    for (key, value) in &spec.env {
        command.env(key, value);
    }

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
    if let Err(error) = child.kill().await
        && error.kind() != std::io::ErrorKind::InvalidInput
    {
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
