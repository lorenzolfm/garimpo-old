pub const CAPACITY_UNIT_ID_BYTES_MAX: usize = 64;
pub const CPU_MILLICORES_MIN: u32 = 1;
pub const CPU_MILLICORES_MAX: u32 = 1_024_000;
pub const MEMORY_MIB_MIN: u32 = 1;
pub const MEMORY_MIB_MAX: u32 = 16_777_216;
pub const WINDOW_DURATION_MAX: time::Duration = time::Duration::days(30);
pub const GRACE_PERIOD_MAX: time::Duration = WINDOW_DURATION_MAX;
pub const SLOTS_MAX: usize = 16_384;
pub const ACTIVE_RUNS_MAX: usize = 4_096;
pub const IDLE_CANDIDATES_MAX: usize = 4_096;
pub const TARGETS_MAX: usize = 4_096;

const U32_MAX_I64: i64 = 4_294_967_295;
const U32_MAX_USIZE: usize = 4_294_967_295;

const _: () = assert!(CAPACITY_UNIT_ID_BYTES_MAX > 0);
const _: () = assert!(CPU_MILLICORES_MIN > 0);
const _: () = assert!(CPU_MILLICORES_MIN <= CPU_MILLICORES_MAX);
const _: () = assert!(MEMORY_MIB_MIN > 0);
const _: () = assert!(MEMORY_MIB_MIN <= MEMORY_MIB_MAX);
const _: () = assert!(WINDOW_DURATION_MAX.whole_seconds() > 0);
const _: () = assert!(WINDOW_DURATION_MAX.whole_seconds() <= U32_MAX_I64);
const _: () = assert!(GRACE_PERIOD_MAX.whole_seconds() >= 0);
const _: () = assert!(GRACE_PERIOD_MAX.whole_seconds() <= WINDOW_DURATION_MAX.whole_seconds());
const _: () = assert!(SLOTS_MAX > 0);
const _: () = assert!(ACTIVE_RUNS_MAX > 0);
const _: () = assert!(IDLE_CANDIDATES_MAX > 0);
const _: () = assert!(TARGETS_MAX > 0);
const _: () = assert!(TARGETS_MAX <= U32_MAX_USIZE);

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
        match self {
            Self::Empty => formatter.write_str("capacity unit id must not be empty"),
            Self::TooLong => write!(
                formatter,
                "capacity unit id exceeds maximum length of {CAPACITY_UNIT_ID_BYTES_MAX} bytes",
            ),
            Self::InvalidFormat => formatter.write_str(
                "capacity unit id must use lowercase ASCII letters, digits, '-', or '_' and \
                 start and end with a letter or digit",
            ),
        }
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
        assert_ne!(self.0, "");
        assert!(self.0.len() <= CAPACITY_UNIT_ID_BYTES_MAX);
        &self.0
    }

    #[must_use]
    pub fn into_string(self) -> String {
        assert_ne!(self.0, "");
        assert!(self.0.len() <= CAPACITY_UNIT_ID_BYTES_MAX);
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
        if bytes.len() > CAPACITY_UNIT_ID_BYTES_MAX {
            return Err(CapacityUnitIdError::TooLong);
        }
        assert!(bytes.len() <= CAPACITY_UNIT_ID_BYTES_MAX);
        let is_edge = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
        let is_inner = |byte: u8| is_edge(byte) || byte == b'-' || byte == b'_';
        let edges_valid = is_edge(first) && is_edge(last);
        if !edges_valid || !bytes.iter().copied().all(is_inner) {
            return Err(CapacityUnitIdError::InvalidFormat);
        }
        assert_ne!(value, "");
        Ok(Self(value))
    }
}

impl std::fmt::Display for CapacityUnitId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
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
        assert!(cpu_millicores >= CPU_MILLICORES_MIN);
        assert!(memory_mib >= MEMORY_MIB_MIN);
        Ok(Self { id, cpu_millicores, memory_mib })
    }

    #[must_use]
    pub fn id(&self) -> &CapacityUnitId {
        &self.id
    }

    #[must_use]
    pub const fn cpu_millicores(&self) -> u32 {
        assert!(self.cpu_millicores >= CPU_MILLICORES_MIN);
        assert!(self.cpu_millicores <= CPU_MILLICORES_MAX);
        self.cpu_millicores
    }

    #[must_use]
    pub const fn memory_mib(&self) -> u32 {
        assert!(self.memory_mib >= MEMORY_MIB_MIN);
        assert!(self.memory_mib <= MEMORY_MIB_MAX);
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
pub enum GracePeriodError {
    Negative,
    ExceedsMaxDuration,
}

impl std::fmt::Display for GracePeriodError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Negative => "grace period must not be negative",
            Self::ExceedsMaxDuration => "grace period exceeds maximum allowed bound",
        })
    }
}

impl std::error::Error for GracePeriodError {}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(try_from = "time::Duration")]
pub struct GracePeriod(time::Duration);

impl GracePeriod {
    pub const ZERO: Self = Self(time::Duration::ZERO);

    pub fn new(duration: time::Duration) -> Result<Self, GracePeriodError> {
        if duration < time::Duration::ZERO {
            return Err(GracePeriodError::Negative);
        }
        if duration > GRACE_PERIOD_MAX {
            return Err(GracePeriodError::ExceedsMaxDuration);
        }
        assert!(duration >= time::Duration::ZERO);
        assert!(duration <= GRACE_PERIOD_MAX);
        Ok(Self(duration))
    }

    pub fn from_seconds(seconds: u32) -> Result<Self, GracePeriodError> {
        Self::new(time::Duration::seconds(i64::from(seconds)))
    }

    #[must_use]
    pub const fn as_duration(self) -> time::Duration {
        self.0
    }

    #[must_use]
    pub const fn is_zero(self) -> bool {
        self.0.is_zero()
    }
}

impl TryFrom<time::Duration> for GracePeriod {
    type Error = GracePeriodError;

    fn try_from(duration: time::Duration) -> Result<Self, Self::Error> {
        Self::new(duration)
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
        let duration = ends_at - starts_at;
        if duration > WINDOW_DURATION_MAX {
            return Err(TimeWindowError::ExceedsMaxDuration);
        }
        assert!(starts_at < ends_at);
        assert!(duration <= WINDOW_DURATION_MAX);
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
        assert!(self.starts_at < self.ends_at);
        let duration = self.ends_at - self.starts_at;
        assert!(duration <= WINDOW_DURATION_MAX);
        duration
    }

    #[must_use]
    pub fn duration_seconds(self) -> u32 {
        let whole = self.duration().whole_seconds();
        assert!(whole >= 0);
        assert!(whole <= i64::from(u32::MAX));
        u32::try_from(whole).unwrap_or_else(|_| {
            unreachable!("validated TimeWindow duration always fits in u32 seconds")
        })
    }

    #[must_use]
    pub fn contains(self, instant: time::OffsetDateTime) -> bool {
        assert!(self.starts_at < self.ends_at);
        instant >= self.starts_at && instant < self.ends_at
    }

    #[must_use]
    pub fn overlaps(self, other: Self) -> bool {
        assert!(self.starts_at < self.ends_at);
        assert!(other.starts_at < other.ends_at);
        self.starts_at < other.ends_at && other.starts_at < self.ends_at
    }

    #[must_use]
    pub fn remaining_seconds_at(self, now: time::OffsetDateTime) -> u32 {
        assert!(self.starts_at < self.ends_at);
        if now >= self.ends_at {
            return 0;
        }
        if now <= self.starts_at {
            return self.duration_seconds();
        }
        let whole = (self.ends_at - now).whole_seconds();
        assert!(whole >= 0);
        assert!(whole <= i64::from(self.duration_seconds()));
        u32::try_from(whole).unwrap_or_else(|_| {
            unreachable!("remaining TimeWindow duration always fits in u32 seconds")
        })
    }

    #[must_use]
    pub fn graceful_stop_at(self, grace_period: GracePeriod) -> time::OffsetDateTime {
        assert!(self.starts_at < self.ends_at);
        if grace_period.is_zero() {
            return self.ends_at;
        }
        let stop_at = match self.ends_at.checked_sub(grace_period.as_duration()) {
            Some(candidate) if candidate > self.starts_at => candidate,
            Some(_) | None => self.starts_at,
        };
        assert!(stop_at >= self.starts_at);
        assert!(stop_at <= self.ends_at);
        stop_at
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotTransitionError {
    pub from: SlotStatus,
    pub to: SlotStatus,
}

impl std::fmt::Display for SlotTransitionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "invalid slot status transition from {:?} to {:?}", self.from, self.to)
    }
}

impl std::error::Error for SlotTransitionError {}

impl SlotStatus {
    #[must_use]
    pub const fn is_cancelled(self) -> bool {
        matches!(self, Self::Cancelled)
    }

    #[must_use]
    pub const fn holds_reservation(self) -> bool {
        !self.is_cancelled()
    }

    #[must_use]
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Cancelled)
    }

    #[must_use]
    pub const fn can_transition_to(self, next: Self) -> bool {
        matches!(
            (self, next),
            (Self::Scheduled, Self::Active | Self::Cancelled)
                | (Self::Active, Self::Completed | Self::Cancelled)
        )
    }

    pub const fn transition(self, next: Self) -> Result<Self, SlotTransitionError> {
        if self.can_transition_to(next) {
            assert!(!self.is_terminal());
            Ok(next)
        } else {
            Err(SlotTransitionError { from: self, to: next })
        }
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
            (Self::Scheduled, Self::Running | Self::Stopping | Self::Preempted | Self::Failed, _)
                | (
                    Self::Running,
                    Self::Stopping | Self::Completed | Self::Preempted | Self::Failed,
                    _,
                )
                | (Self::Running | Self::Stopping, Self::Crashed, TestKind::Fuzz)
                | (Self::Running | Self::Stopping, Self::Incomplete, TestKind::Mutation)
                | (Self::Stopping, Self::Completed | Self::Preempted | Self::Failed, _)
        )
    }

    pub const fn transition(self, next: Self, kind: TestKind) -> Result<Self, RunTransitionError> {
        if self.can_transition_to(next, kind) {
            assert!(self.is_active());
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
            assert!(self.is_remaining());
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
        assert!(tested <= total);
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
        assert!(self.tested <= self.total);
        self.total - self.tested
    }

    #[must_use]
    pub const fn is_complete(self) -> bool {
        assert!(self.tested <= self.total);
        self.tested == self.total
    }

    #[must_use]
    pub const fn terminal_state_on_slot_end(self) -> RunState {
        assert!(self.tested <= self.total);
        if self.is_complete() { RunState::Completed } else { RunState::Incomplete }
    }
}

impl TryFrom<RawMutationProgress> for MutationProgress {
    type Error = MutationProgressError;

    fn try_from(raw: RawMutationProgress) -> Result<Self, Self::Error> {
        Self::new(raw.tested, raw.total)
    }
}

#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct BookingCandidate {
    pub capacity_unit_id: CapacityUnitId,
    pub window: TimeWindow,
}

impl BookingCandidate {
    #[must_use]
    pub const fn new(capacity_unit_id: CapacityUnitId, window: TimeWindow) -> Self {
        Self { capacity_unit_id, window }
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

impl BookedSlot {
    #[must_use]
    pub fn booking_candidate(&self) -> BookingCandidate {
        BookingCandidate { capacity_unit_id: self.capacity_unit_id.clone(), window: self.window }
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

impl StopReason {
    #[must_use]
    pub const fn escalate_to_force_kill(self) -> Self {
        match self {
            Self::SlotEnding | Self::SlotEnded => Self::SlotEnded,
            Self::ManualPreemption => Self::ManualPreemption,
            Self::BookedSlotPreemption => Self::BookedSlotPreemption,
        }
    }
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum RunOrigin {
    Booked { slot_id: SlotId, kind: TestKind },
    Idle,
}

impl RunOrigin {
    #[must_use]
    pub const fn slot_id(self) -> Option<SlotId> {
        match self {
            Self::Booked { slot_id, .. } => Some(slot_id),
            Self::Idle => None,
        }
    }

    #[must_use]
    pub const fn kind(self) -> TestKind {
        match self {
            Self::Booked { kind, .. } => kind,
            Self::Idle => TestKind::Fuzz,
        }
    }

    #[must_use]
    pub const fn is_idle(self) -> bool {
        matches!(self, Self::Idle)
    }
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum ActiveRunState {
    Scheduled { preemption_requested: bool },
    Running { preemption_requested: bool },
    Stopping { started_at: time::OffsetDateTime, reason: StopReason },
}

impl ActiveRunState {
    #[must_use]
    pub const fn as_run_state(self) -> RunState {
        match self {
            Self::Scheduled { .. } => RunState::Scheduled,
            Self::Running { .. } => RunState::Running,
            Self::Stopping { .. } => RunState::Stopping,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ActiveRun {
    pub id: RunId,
    pub origin: RunOrigin,
    pub capacity_unit_id: CapacityUnitId,
    pub project_id: ProjectId,
    pub state: ActiveRunState,
    pub window: TimeWindow,
}

impl ActiveRun {
    #[must_use]
    pub const fn slot_id(&self) -> Option<SlotId> {
        self.origin.slot_id()
    }

    #[must_use]
    pub const fn kind(&self) -> TestKind {
        self.origin.kind()
    }

    #[must_use]
    pub const fn is_idle(&self) -> bool {
        self.origin.is_idle()
    }

    #[must_use]
    pub const fn run_state(&self) -> RunState {
        self.state.as_run_state()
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
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum ScheduleAction {
    ForceKill { run_id: RunId, reason: StopReason },
    RequestGracefulStop { run_id: RunId, reason: StopReason },
    StartSlot(SlotId),
    StartIdle { capacity_unit_id: CapacityUnitId, project_id: ProjectId, window: TimeWindow },
}
