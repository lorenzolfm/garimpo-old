pub const CAPACITY_UNIT_ID_MAX_LEN: usize = 64;
pub const CPU_MILLICORES_MIN: u32 = 1;
pub const CPU_MILLICORES_MAX: u32 = 1_024_000;
pub const MEMORY_MIB_MIN: u32 = 1;
pub const MEMORY_MIB_MAX: u32 = 16_777_216;
pub const MAX_WINDOW_DURATION: time::Duration = time::Duration::days(30);

macro_rules! id_newtype {
    ($($name:ident),+ $(,)?) => {
        $(
            #[derive(
                Clone,
                Copy,
                Debug,
                PartialEq,
                Eq,
                PartialOrd,
                Ord,
                Hash,
                serde::Serialize,
                serde::Deserialize,
            )]
            pub struct $name(i64);

            impl $name {
                #[must_use]
                pub const fn new(value: i64) -> Self {
                    Self(value)
                }

                #[must_use]
                pub const fn get(self) -> i64 {
                    self.0
                }
            }

            impl From<i64> for $name {
                fn from(value: i64) -> Self {
                    Self(value)
                }
            }

            impl From<$name> for i64 {
                fn from(id: $name) -> Self {
                    id.0
                }
            }

            impl std::fmt::Display for $name {
                fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    std::fmt::Display::fmt(&self.0, formatter)
                }
            }
        )+
    };
}

id_newtype!(SlotId, RunId, ProjectId, TargetId);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapacityUnitIdError {
    Empty,
    TooLong,
    InvalidFormat,
}

impl std::fmt::Display for CapacityUnitIdError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Empty => "capacity unit id must not be empty",
            Self::TooLong => "capacity unit id exceeds maximum length of 64 bytes",
            Self::InvalidFormat => {
                "capacity unit id must use lowercase ASCII letters, digits, '-', or '_' and \
                 start and end with a letter or digit"
            },
        })
    }
}

impl std::error::Error for CapacityUnitIdError {}

#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(try_from = "String")]
pub struct CapacityUnitId(String);

impl CapacityUnitId {
    pub fn new(value: impl Into<String>) -> Result<Self, CapacityUnitIdError> {
        Self::try_from(value.into())
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_string(self) -> String {
        self.0
    }
}

impl TryFrom<String> for CapacityUnitId {
    type Error = CapacityUnitIdError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let bytes = value.as_bytes();
        let (Some(&first), Some(&last)) = (bytes.first(), bytes.last()) else {
            return Err(CapacityUnitIdError::Empty);
        };
        if bytes.len() > CAPACITY_UNIT_ID_MAX_LEN {
            return Err(CapacityUnitIdError::TooLong);
        }
        let is_edge = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
        let is_inner = |byte: u8| is_edge(byte) || byte == b'-' || byte == b'_';
        if !is_edge(first) || !is_edge(last) || !bytes.iter().copied().all(is_inner) {
            return Err(CapacityUnitIdError::InvalidFormat);
        }
        Ok(Self(value))
    }
}

impl std::fmt::Display for CapacityUnitId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapacityUnitError {
    CpuMillicoresOutOfBounds,
    MemoryMibOutOfBounds,
}

impl std::fmt::Display for CapacityUnitError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::CpuMillicoresOutOfBounds => {
                "cpu_millicores must be within the bounded capacity range"
            },
            Self::MemoryMibOutOfBounds => "memory_mib must be within the bounded capacity range",
        })
    }
}

impl std::error::Error for CapacityUnitError {}

#[derive(serde::Deserialize)]
struct RawCapacityUnit {
    id: CapacityUnitId,
    cpu_millicores: u32,
    memory_mib: u32,
}

#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(try_from = "RawCapacityUnit")]
pub struct CapacityUnit {
    id: CapacityUnitId,
    cpu_millicores: u32,
    memory_mib: u32,
}

impl CapacityUnit {
    pub fn new(
        id: CapacityUnitId,
        cpu_millicores: u32,
        memory_mib: u32,
    ) -> Result<Self, CapacityUnitError> {
        if !(CPU_MILLICORES_MIN..=CPU_MILLICORES_MAX).contains(&cpu_millicores) {
            return Err(CapacityUnitError::CpuMillicoresOutOfBounds);
        }
        if !(MEMORY_MIB_MIN..=MEMORY_MIB_MAX).contains(&memory_mib) {
            return Err(CapacityUnitError::MemoryMibOutOfBounds);
        }
        Ok(Self { id, cpu_millicores, memory_mib })
    }

    #[must_use]
    pub fn id(&self) -> &CapacityUnitId {
        &self.id
    }

    #[must_use]
    pub const fn cpu_millicores(&self) -> u32 {
        self.cpu_millicores
    }

    #[must_use]
    pub const fn memory_mib(&self) -> u32 {
        self.memory_mib
    }
}

impl TryFrom<RawCapacityUnit> for CapacityUnit {
    type Error = CapacityUnitError;

    fn try_from(raw: RawCapacityUnit) -> Result<Self, Self::Error> {
        Self::new(raw.id, raw.cpu_millicores, raw.memory_mib)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeWindowError {
    NonPositiveDuration,
    ExceedsMaxDuration,
}

impl std::fmt::Display for TimeWindowError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::NonPositiveDuration => "time window ends_at must be strictly after starts_at",
            Self::ExceedsMaxDuration => "time window duration exceeds maximum allowed bound",
        })
    }
}

impl std::error::Error for TimeWindowError {}

#[derive(serde::Deserialize)]
struct RawTimeWindow {
    starts_at: time::OffsetDateTime,
    ends_at: time::OffsetDateTime,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(try_from = "RawTimeWindow")]
pub struct TimeWindow {
    starts_at: time::OffsetDateTime,
    ends_at: time::OffsetDateTime,
}

impl TimeWindow {
    pub fn new(
        starts_at: time::OffsetDateTime,
        ends_at: time::OffsetDateTime,
    ) -> Result<Self, TimeWindowError> {
        if ends_at <= starts_at {
            return Err(TimeWindowError::NonPositiveDuration);
        }
        if ends_at - starts_at > MAX_WINDOW_DURATION {
            return Err(TimeWindowError::ExceedsMaxDuration);
        }
        Ok(Self { starts_at, ends_at })
    }

    #[must_use]
    pub const fn starts_at(self) -> time::OffsetDateTime {
        self.starts_at
    }

    #[must_use]
    pub const fn ends_at(self) -> time::OffsetDateTime {
        self.ends_at
    }

    #[must_use]
    pub fn duration(self) -> time::Duration {
        self.ends_at - self.starts_at
    }

    #[must_use]
    pub fn duration_seconds(self) -> u32 {
        let whole = self.duration().whole_seconds();
        u32::try_from(whole).unwrap_or_else(|_| {
            unreachable!("validated TimeWindow duration always fits in u32 seconds")
        })
    }

    #[must_use]
    pub fn contains(self, instant: time::OffsetDateTime) -> bool {
        instant >= self.starts_at && instant < self.ends_at
    }

    #[must_use]
    pub fn overlaps(self, other: Self) -> bool {
        self.starts_at < other.ends_at && other.starts_at < self.ends_at
    }

    #[must_use]
    pub fn remaining_seconds_at(self, now: time::OffsetDateTime) -> u32 {
        if now >= self.ends_at {
            return 0;
        }
        if now <= self.starts_at {
            return self.duration_seconds();
        }
        let whole = (self.ends_at - now).whole_seconds();
        u32::try_from(whole).unwrap_or_else(|_| {
            unreachable!("remaining TimeWindow duration always fits in u32 seconds")
        })
    }

    #[must_use]
    pub fn graceful_stop_at(self, grace_period: time::Duration) -> time::OffsetDateTime {
        if grace_period <= time::Duration::ZERO {
            return self.ends_at;
        }
        match self.ends_at.checked_sub(grace_period) {
            Some(stop_at) if stop_at > self.starts_at => stop_at,
            Some(_) | None => self.starts_at,
        }
    }
}

impl TryFrom<RawTimeWindow> for TimeWindow {
    type Error = TimeWindowError;

    fn try_from(raw: RawTimeWindow) -> Result<Self, Self::Error> {
        Self::new(raw.starts_at, raw.ends_at)
    }
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum TestKind {
    Fuzz,
    Mutation,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum SlotStatus {
    Scheduled,
    Active,
    Completed,
    Cancelled,
}

impl SlotStatus {
    #[must_use]
    pub const fn is_cancelled(self) -> bool {
        matches!(self, Self::Cancelled)
    }

    #[must_use]
    pub const fn holds_reservation(self) -> bool {
        !self.is_cancelled()
    }
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum RunState {
    Scheduled,
    Running,
    Stopping,
    Completed,
    Crashed,
    Incomplete,
    Preempted,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunTransitionError {
    pub from: RunState,
    pub to: RunState,
    pub kind: TestKind,
}

impl std::fmt::Display for RunTransitionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "invalid {:?} run state transition from {:?} to {:?}",
            self.kind, self.from, self.to,
        )
    }
}

impl std::error::Error for RunTransitionError {}

impl RunState {
    #[must_use]
    pub const fn is_active(self) -> bool {
        matches!(self, Self::Scheduled | Self::Running | Self::Stopping)
    }

    #[must_use]
    pub const fn is_terminal(self) -> bool {
        !self.is_active()
    }

    #[must_use]
    pub const fn can_transition_to(self, next: Self, kind: TestKind) -> bool {
        matches!(
            (self, next, kind),
            (Self::Scheduled, Self::Running | Self::Preempted | Self::Failed, _)
                | (Self::Running, Self::Stopping | Self::Completed | Self::Failed, _)
                | (Self::Running | Self::Stopping, Self::Crashed, TestKind::Fuzz)
                | (Self::Stopping, Self::Completed | Self::Preempted | Self::Failed, _)
                | (Self::Stopping, Self::Incomplete, TestKind::Mutation)
        )
    }

    pub const fn transition(self, next: Self, kind: TestKind) -> Result<Self, RunTransitionError> {
        if self.can_transition_to(next, kind) {
            Ok(next)
        } else {
            Err(RunTransitionError { from: self, to: next, kind })
        }
    }
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum TargetState {
    Pending,
    Running,
    Completed,
    Crashed,
    Preempted,
    Skipped,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TargetTransitionError {
    pub from: TargetState,
    pub to: TargetState,
}

impl std::fmt::Display for TargetTransitionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "invalid target state transition from {:?} to {:?}", self.from, self.to)
    }
}

impl std::error::Error for TargetTransitionError {}

impl TargetState {
    #[must_use]
    pub const fn is_remaining(self) -> bool {
        matches!(self, Self::Pending | Self::Running)
    }

    #[must_use]
    pub const fn is_terminal(self) -> bool {
        !self.is_remaining()
    }

    #[must_use]
    pub const fn can_transition_to(self, next: Self) -> bool {
        matches!(
            (self, next),
            (Self::Pending, Self::Running | Self::Skipped | Self::Failed)
                | (Self::Running, Self::Completed | Self::Crashed | Self::Preempted | Self::Failed,)
        )
    }

    pub const fn transition(self, next: Self) -> Result<Self, TargetTransitionError> {
        if self.can_transition_to(next) {
            Ok(next)
        } else {
            Err(TargetTransitionError { from: self, to: next })
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MutationProgressError {
    pub tested: u32,
    pub total: u32,
}

impl std::fmt::Display for MutationProgressError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "tested mutants ({}) cannot exceed total mutants ({})",
            self.tested, self.total,
        )
    }
}

impl std::error::Error for MutationProgressError {}

#[derive(serde::Deserialize)]
struct RawMutationProgress {
    tested: u32,
    total: u32,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(try_from = "RawMutationProgress")]
pub struct MutationProgress {
    tested: u32,
    total: u32,
}

impl MutationProgress {
    pub const fn new(tested: u32, total: u32) -> Result<Self, MutationProgressError> {
        if tested > total {
            return Err(MutationProgressError { tested, total });
        }
        Ok(Self { tested, total })
    }

    #[must_use]
    pub const fn tested(self) -> u32 {
        self.tested
    }

    #[must_use]
    pub const fn total(self) -> u32 {
        self.total
    }

    #[must_use]
    pub const fn remaining(self) -> u32 {
        self.total - self.tested
    }

    #[must_use]
    pub const fn is_complete(self) -> bool {
        self.tested == self.total
    }

    #[must_use]
    pub const fn terminal_state_on_slot_end(self) -> RunState {
        if self.is_complete() { RunState::Completed } else { RunState::Incomplete }
    }
}

impl TryFrom<RawMutationProgress> for MutationProgress {
    type Error = MutationProgressError;

    fn try_from(raw: RawMutationProgress) -> Result<Self, Self::Error> {
        Self::new(raw.tested, raw.total)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BookedSlot {
    pub id: SlotId,
    pub capacity_unit_id: CapacityUnitId,
    pub project_id: ProjectId,
    pub kind: TestKind,
    pub window: TimeWindow,
    pub status: SlotStatus,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ActiveRun {
    pub id: RunId,
    pub slot_id: Option<SlotId>,
    pub capacity_unit_id: CapacityUnitId,
    pub project_id: ProjectId,
    pub kind: TestKind,
    pub state: RunState,
    pub window: TimeWindow,
    pub stopping_at: Option<time::OffsetDateTime>,
    pub preemption_requested: bool,
}

impl ActiveRun {
    #[must_use]
    pub const fn is_idle(&self) -> bool {
        self.slot_id.is_none()
    }
}

#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct IdleCandidate {
    pub capacity_unit_id: CapacityUnitId,
    pub project_id: ProjectId,
    pub window: TimeWindow,
    pub priority: u32,
}

impl IdleCandidate {
    #[must_use]
    pub const fn kind(&self) -> TestKind {
        TestKind::Fuzz
    }
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum StopReason {
    SlotEnding,
    SlotEnded,
    ManualPreemption,
    BookedSlotPreemption,
}

#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum ScheduleAction {
    ForceKill { run_id: RunId, reason: StopReason },
    RequestGracefulStop { run_id: RunId, reason: StopReason },
    StartSlot(SlotId),
    StartIdle { capacity_unit_id: CapacityUnitId, project_id: ProjectId, window: TimeWindow },
}
