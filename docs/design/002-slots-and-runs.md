# Slots and Runs

This note defines what a **capacity unit**, a **slot**, and a **run** mean in `garimpo` for
fuzzing and mutation testing, specifies behavior at the edges (overrunning a slot, preemption,
and crashes), and records the contract of the pure `scheduler` crate (issues #1 and #9).

The v1 model favors simplicity and predictable scheduling while keeping clean seams so planned
extensions fit without redefining core terms.

## Core Definitions

### Capacity Unit

A **capacity unit** is one exclusive schedulable execution slice identified by a bounded slug
(`CapacityUnitId`, e.g. `homelab-2-slot-1`) with explicit CPU (`cpu_millicores`) and memory
(`memory_mib`) budgets.

- **Exclusive:** at most one active run occupies a capacity unit at a time.
- **Scale-invariant:** on a single-box setup with one worker, a capacity unit represents the
  whole machine; if `garimpo` later scales across multiple machines or isolated workers per
  machine, the booking and scheduling semantics stay unchanged.

### Slot

A **slot** is an explicit booking of **one capacity unit for a fixed half-open time window
`[starts_at, ends_at)`** for one project and one test kind (`fuzz` or `mutation`).

- **Exclusive:** no two non-cancelled slots on the same capacity unit may overlap. Adjacent
  intervals `[a, b)` and `[b, c)` do not overlap and are always allowed.
- **Fixed boundaries:** a slot never pushes back the next booking.
- **Explicit in v1:** every v1 run is explicitly booked in a slot. There is no background
  idle-time loop enabled in v1.
- **Build time is included:** compiling harnesses or targets happens inside `[starts_at, ends_at)`
  so slow builds cannot delay subsequent bookings.

What `[starts_at, ends_at)` means depends on the test kind:

| Test kind | Meaning of `[starts_at, ends_at)` | Natural completion |
| --- | --- | --- |
| **Fuzzing** | Time budget (no natural end). | Budget expires or all targets crash. |
| **Mutation** | Time cap / estimate (varies by diff). | Every mutant has been evaluated. |

### Run

A **run** is one execution of **one test kind** (`fuzz` or `mutation`) for **one whole project**
at a pinned commit, bound to a single slot (or unattached for future idle-time runs).

- **Whole-project scope in v1:** booking targets a whole project (all enabled fuzz targets or the
  project's mutation suite) rather than requiring separate per-target bookings.
- **Per-target visibility:** even though a run is booked per project, `garimpo` tracks and
  exposes per-target status, elapsed time, and findings (`run_targets`).
- **Fuzzing budget split:** remaining slot budget is split deterministically across enabled fuzz
  targets in equal time slices (with deterministic remainder distribution). When a target crashes
  early, its unused time is redistributed across the remaining targets.
- **Mutation execution:** mutants are evaluated sequentially or in batches until all mutants
  finish or the slot reaches `ends_at`.

## Run Lifecycle and States

A run moves through `scheduled -> running -> stopping -> <terminal>` (or directly to a terminal
state when finishing early, failing to start, or being cancelled before launch).

| Terminal state | Applies to | Meaning |
| --- | --- | --- |
| `completed` | Both | Fuzz budget finished cleanly, or all mutants evaluated before `ends_at`. |
| `crashed` | Fuzzing | At least one fuzz target found a crash input. |
| `incomplete` | Mutation | Hit `ends_at` early; partial results and `tested / total` are kept. |
| `preempted` | Both | Stopped early (manual cancel or booked slot); partial outputs kept. |
| `failed` | Both | Build, harness, or runner error (distinct from crashes or mutants). |

Inside a fuzz run, each target tracks its own state (`pending`, `running`, `completed`, `crashed`,
`preempted`, `skipped`, `failed`), elapsed seconds, and crash artifact reference if any. If a
fuzz run is preempted after one or more targets already crashed, the overall run ends as
`preempted` while the per-target breakdown still surfaces every crash found.

## Edge Cases

### Graceful Stop Protocol

Whenever an active run must stop early (slot end, manual preemption, or idle preemption),
`garimpo` executes one bounded shutdown path:

1. At `ends_at - grace_period` (or immediately upon preemption), transition the run to `stopping`
   and emit `RequestGracefulStop`.
2. Allow up to `grace_period` — bounded by `ends_at` so fixed slot boundaries are never breached
   — for the runner to flush corpora, crash inputs, logs, and completed mutant outcomes.
3. At `min(ends_at, stopping_at + grace_period)` (or past `ends_at` in any non-terminal state),
   emit `ForceKill` and release the capacity unit immediately once the runner exits.

### Overrunning a Slot

- **Fuzzing:** cannot overrun because `ends_at` is its time budget. Graceful stop begins at
  `ends_at - grace_period` so corpora flush before `ends_at`.
- **Mutation testing:** does **not** push back the next booking and does **not** auto-resume in
  v1. At `ends_at - grace_period` it enters `stopping`, flushes completed mutant outcomes, and
  ends as `incomplete` (`slot_ended`) preserving `tested / total` progress counts.

### Being Preempted

- In v1, preemption happens when an operator manually cancels or preempts an active run to free
  the capacity unit.
- `garimpo` runs the bounded graceful-stop protocol, keeps all partial outputs, marks the run
  `preempted`, and frees the capacity unit as soon as the runner exits.
- For fuzz runs, finished targets keep `completed` or `crashed`, the interrupted target becomes
  `preempted`, and unstarted targets become `skipped`.

### Crashing

- **Fuzzing (code crash found):** "stop on first crash" applies **per target**. When a target
  crashes, `garimpo` saves the crash input and metadata, marks that target `crashed`,
  redistributes its unused time budget across remaining targets, and continues so one broken
  target does not starve the rest of the project. The overall run ends as `crashed`.
- **Mutation testing:** a failing test on a mutant is a normal "killed" outcome, not a crash.
- **Runner / build failure (both kinds):** compilation errors, OOM kills, or harness startup
  errors stop the run as `failed` (never `crashed`), preserve logs and partial outputs, and
  release the rest of the slot.

### Finishing Early

When a mutation run evaluates all mutants before `ends_at`, or every fuzz target in a project
crashes before `ends_at`, the run transitions immediately to its terminal state (`completed` or
`crashed`) and releases the capacity unit. Subsequent bookings keep their fixed start times.

## Pure `scheduler` Crate Contract

The `scheduler` workspace crate implements the scheduling and slot-booking rules as pure,
deterministic functions with zero I/O (taking explicit `time::OffsetDateTime` timestamps):

- **Bounded domain types:** `CapacityUnit`, `CapacityUnitId`, `TimeWindow`, `GracePeriod`,
  `TestKind`, `SlotStatus`, `RunState`, `TargetState`, `MutationProgress`, `BookingCandidate`,
  `BookedSlot`, `RunOrigin`, `ActiveRunState`, `ActiveRun`, `IdleCandidate`, `StopReason`, and
  `ScheduleAction`.
- **`can_book(existing_slots, candidate)`:** rejects any overlapping non-cancelled slot on the
  same `CapacityUnitId` using half-open `[starts_at, ends_at)` semantics; order-independent.
- **`allocate_fuzz_slices(remaining_seconds, targets)`:** deterministic equal time split with
  exact remainder handling, plus `redistribute_after_crash` for early target crashes.
- **`plan_tick(now, grace_period, booked_slots, active_runs)`:** deterministically emits
  `ForceKill`, `RequestGracefulStop`, and `StartSlot` actions while enforcing at most one active
  run per capacity unit and fixed slot boundaries.
- **`plan_tick_with_idle(..., idle_candidates)`:** forward-compatible hook that schedules idle
  fuzzing only on free capacity units outside upcoming booked-slot grace windows and preempts
  active idle runs via `StopReason::BookedSlotPreemption` before a booked slot starts.

## Planned Future Extensions

Out of scope for v1, kept compatible with the types and protocols above:

- **Idle-time fuzzing in configured open windows:** running fuzzing automatically during open
  windows (e.g. overnight) using `IdleCandidate` and the same `preempted` graceful-stop protocol
  whenever a booked slot arrives.
- **Mutation checkpoint and resume:** resuming an `incomplete` mutation run in a later slot by
  skipping already-evaluated mutants.
- **Per-target tuning and booking:** weighting budgets across targets or booking individual
  targets directly on top of the existing per-target breakdown.
