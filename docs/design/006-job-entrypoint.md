# Runner Job Entrypoint and OCI Contract

Records the container entrypoint wrapper (`garimpo-job-run`, packaged via
`nix/runner-entrypoint.nix` and exposed as `.#runnerEntrypoint` in `flake.nix`) that project
runner OCI images invoke to conform to `garimpo`'s `/data` storage layout and graceful stop
protocol (resolves issue #32; builds on
[`002-slots-and-runs.md`](./002-slots-and-runs.md),
[`003-artifacts-and-storage.md`](./003-artifacts-and-storage.md),
[`004-project-config.md`](./004-project-config.md), and
[`005-runner-and-isolation.md`](./005-runner-and-isolation.md)).

## 1. Purpose and Scope

Project repositories build their own minimal, non-root (`65532:65532`), zero-network OCI images
containing compiled libFuzzer binaries or a `cargo-mutants` workspace. Rather than reimplementing
`/data` directory creation, crash hashing/classification, atomic writes, corpus merging, and
`SIGTERM` forwarding in every repository, project flakes embed `garimpo`'s `.#runnerEntrypoint`
package and set `garimpo-job-run` as the container `Entrypoint`.

`garimpo-job-run` requires only `bash`, `coreutils`, `findutils`, and `gnugrep` (all bundled in its
Nix closure via `writeShellApplication`), keeps `readOnlyRootFilesystem: true` compatibility by
writing exclusively under `$TMPDIR` (`/tmp`) and `$GARIMPO_DATA_DIR` (`/data`), and uses `umask 077`
for every file and directory it creates.

## 2. Environment Variable Contract

`garimpo`'s `runner` (`runner::k8s_manifest` and `runner::local`) injects standard `GARIMPO_*`
environment variables into every Job container. `garimpo-job-run` validates every variable and path
segment **before** touching `/data` or spawning the target executable.

| Variable | Required | Default | Constraints |
| --- | --- | --- | --- |
| `GARIMPO_RUN_ID` | Yes | - | Path segment (`1..=255` B, `[A-Za-z0-9][A-Za-z0-9._-]*`, no `..`). |
| `GARIMPO_PROJECT` | Yes | - | Path segment for `project.slug` (no `..`, `/`, or whitespace). |
| `GARIMPO_TARGET` | Yes | - | Path segment; must not end with `-` (unambiguous crash names). |
| `GARIMPO_KIND` | Yes | - | `fuzz` or `mutation`. |
| `GARIMPO_COMMIT_SHA` | Yes\* | `GARIMPO_COMMIT_REF` | Segment; 7..=40 hex chars in `fuzz`. |
| `GARIMPO_DATA_DIR` | No | `/data` | Normalized absolute path, not `/`, no `..`/`.`/whitespace. |
| `GARIMPO_TIME_BUDGET_SECONDS` | Fuzz only | - | Positive integer (`^[1-9][0-9]*$`, <= 9 digits). |
| `GARIMPO_SEED_CORPUS_DIR` | No | - | Optional baked-in seed corpus dir; normalized abs path. |
| `TMPDIR` | No | `/tmp` | Writable ephemeral directory; normalized absolute path. |

\*If `GARIMPO_COMMIT_SHA` is unset or empty, `garimpo-job-run` falls back to `GARIMPO_COMMIT_REF`
(emitted by `runner`) and applies the same validation rules.

Any validation failure prints a diagnostic to `stderr` and exits with code `64` without creating
any directory or file under `$GARIMPO_DATA_DIR`.

## 3. Invocation and Execution Modes

```text
garimpo-job-run [--] <target-command> [target-args...]
```

### Fuzz Mode (`GARIMPO_KIND=fuzz`)

1. Creates persistent `/data/projects/<project>/corpus/<target>` and
   `/data/projects/<project>/crashes/<run_id>`, plus ephemeral working corpus
   (`$TMPDIR/garimpo-corpus.XXXXXX`) and crash staging (`$TMPDIR/crashes/`) directories.
2. Executes the libFuzzer binary as:

   ```text
   <binary> <work-corpus> <persistent-corpus> [<seed-corpus>] \
     -max_total_time=<GARIMPO_TIME_BUDGET_SECONDS> \
     -artifact_prefix=$TMPDIR/crashes/ \
     [extra-args...]
   ```

   LibFuzzer reads seeds from `<persistent-corpus>` (and optional `<seed-corpus>` if present) while
   writing newly discovered inputs only to `<work-corpus>` in ephemeral `/tmp`. Output streams live
   to container logs while being mirrored through a FIFO into a temporary log file so crash
   classification inspects the exact run output without hiding the child PID behind a pipeline.
3. After the fuzzer exits (normally, on crash, or after `SIGTERM`):
   - Every discovered artifact in `$TMPDIR/crashes/` is hashed with `sha256sum`, classified into a
     `CrashKind` compatible with `artifacts::libfuzzer::CrashArtifactName`, and copied atomically
     (same-filesystem temp file + `mv -f`) into:

     ```text
     /data/projects/<project>/crashes/<run_id>/<target>-<commit>-<kind>-<sha256>
     ```

   - Classification checks libFuzzer filename prefixes first (`oom-*` -> `oom`,
     `timeout-*` -> `timeout`, `leak-*` -> `leak`, `slow-unit-*` -> `slow_unit`), then falls back
     to the captured log (`panicked at ` -> `panic`, AddressSanitizer / UBSan -> `asan`,
     libFuzzer OOM -> `oom`, libFuzzer timeout / `ALARM:` -> `timeout`, LeakSanitizer -> `leak`,
     otherwise `crash`), matching `artifacts::libfuzzer::parse_log`.
   - Every newly discovered file in `<work-corpus>` is hashed with `sha256sum` and atomically
     copied into `/data/projects/<project>/corpus/<target>/<sha256>` if not already present,
     avoiding partial writes or name collisions across runs.

### Mutation Mode (`GARIMPO_KIND=mutation`)

1. Rejects any caller-supplied `-o` / `--output` flag (before `--`) so report routing cannot be
   redirected away from the wrapper.
2. Creates `/data/projects/<project>/reports/<run_id>` and ephemeral `$TMPDIR/mutants-out`.
3. Runs the configured mutation command with `--output "$TMPDIR/mutants-out"` inserted right after
   `cargo mutants` (when invoked as `cargo mutants ...`) or right after the executable name (when
   invoked as `cargo-mutants ...`), so any `-- <cargo-test-args>` remain intact.
4. After the child exits (normally, with surviving mutants, or after `SIGTERM`), locates
   `outcomes.json` under `$TMPDIR/mutants-out/mutants.out/` (standard `cargo-mutants` layout) or
   `$TMPDIR/mutants-out/`, and atomically copies `outcomes.json`, `missed.txt` (if present), and
   missed diffs (`diff/*` and any top-level `*.diff`) into
   `/data/projects/<project>/reports/<run_id>/`.

## 4. Graceful Stop Protocol

Per [`002-slots-and-runs.md`](./002-slots-and-runs.md), when a slot approaches `ends_at` or an
operator preempts a run, Kubernetes delivers `SIGTERM` to PID 1 (`garimpo-job-run`):

1. `garimpo-job-run` traps `SIGTERM` and `SIGINT`, immediately forwards the signal to the direct
   child process (`$child_pid`), and continues waiting in a loop until the child finishes flushing
   and actually terminates (handling Bash's `wait` interruption on trapped signals).
2. Once the child exits, the wrapper runs its full post-exit persistence step: harvesting any
   staged crash inputs and merging discovered corpus inputs (fuzz mode), or copying partial
   `outcomes.json` and diffs (mutation mode).
3. Ephemeral scratch directories under `$TMPDIR` are cleaned up on `EXIT`.

## 5. Exit Code Contract

| Exit code | Meaning |
| --- | --- |
| `0` | Target completed cleanly and all outputs were persisted to `$GARIMPO_DATA_DIR`. |
| `64` | Invalid env var, bad path segment, missing cmd, or `--output` conflict (pre-I/O). |
| `1` | Wrapper-side persistence failure (for example, failed atomic copy into `/data`). |
| `70`, `71`, `77` | Propagated libFuzzer status (timeout, OOM, crash) after persisting outputs. |
| `2`, `3`, `4` | Propagated `cargo-mutants` status (missed, timeout, baseline fail) after copy. |
| `126`, `127` | Target binary not executable or not found. |
| `130`, `143` | Target terminated by `SIGINT` / `SIGTERM` (or signal arrived before launch). |

Using `64` (`EX_USAGE`) for validation errors keeps wrapper misconfiguration unambiguous from
`cargo-mutants` exit code `2` (surviving mutants found).

## 6. Embedding `.#runnerEntrypoint` in Project Flakes

Project repositories such as `lorenzolfm/elo` add `garimpo` as a flake input and embed
`garimpo.packages.${system}.runnerEntrypoint` as their OCI image `Entrypoint`:

```nix
{
  inputs = {
    nixpkgs.url = "github:nixos/nixpkgs/nixos-unstable";
    garimpo.url = "github:lorenzolfm/garimpo";
  };

  outputs = { nixpkgs, garimpo, ... }:
    let
      system = "x86_64-linux";
      pkgs = import nixpkgs { inherit system; };
      entrypoint = garimpo.packages.${system}.runnerEntrypoint;
    in
    {
      packages.${system}.elo-fuzz-image = pkgs.dockerTools.buildLayeredImage {
        name = "ghcr.io/lorenzolfm/elo-fuzz";
        tag = "main";
        contents = [
          entrypoint
          fuzzTargetsPkg
          seedCorpusPkg
        ];
        config = {
          Entrypoint = [ "${entrypoint}/bin/garimpo-job-run" ];
          User = "65532:65532";
        };
      };

      packages.${system}.elo-mutants-image = pkgs.dockerTools.buildLayeredImage {
        name = "ghcr.io/lorenzolfm/elo-mutants";
        tag = "main";
        contents = [
          entrypoint
          pkgs.cargo-mutants
          toolchainPkg
        ];
        config = {
          Entrypoint = [ "${entrypoint}/bin/garimpo-job-run" ];
          WorkingDir = "/workspace";
          User = "65532:65532";
        };
      };
    };
}
```

When `garimpo` dispatches a Job against these images, it leaves the image `Entrypoint` intact and
passes per-target container `args` plus the `GARIMPO_*` environment variables:

- **Fuzz target (`machines`):**
  `args = ["/targets/machines", "-max_len=4096", "-timeout=30"]`, with
  `GARIMPO_KIND=fuzz`, `GARIMPO_TARGET=machines`, `GARIMPO_SEED_CORPUS_DIR=/corpus/machines`, and
  `GARIMPO_TIME_BUDGET_SECONDS=<slice>`.
- **Mutation target (`elo-mutants`):**
  `args = ["cargo-mutants", "--package", "elo", "--jobs", "2"]`, with
  `GARIMPO_KIND=mutation` and `GARIMPO_TARGET=elo-mutants`.

## 7. Automated Verification

`checks.<system>.runnerEntrypoint` (defined in `nix/runner-entrypoint.nix` and exposed in
`flake.nix`) exercises `garimpo-job-run` in a sandboxed temporary `/data` directory against mock
libFuzzer and `cargo-mutants` executables, verifying:

- Normal fuzz completion, libFuzzer argument forwarding, and content-addressed corpus merging.
- Crash SHA-256 hashing, `<target>-<commit>-<kind>-<sha256>` naming across `crash`, `panic`,
  `asan`, `oom`, `timeout`, `leak`, and `slow_unit`, and `GARIMPO_COMMIT_REF` fallback.
- `SIGTERM` forwarding and post-signal flush persistence for both fuzz and mutation modes.
- `outcomes.json`, `missed.txt`, and `diff/*` atomic placement for both `cargo mutants ...`
  (nested `mutants.out/`) and direct `cargo-mutants` (flat) layouts.
- Strict rejection (exit `64`, zero writes to `/data`) of path traversal, slashes, whitespace,
  invalid kinds, non-hex fuzz commits, zero budgets, missing commands, and `--output` overrides.
