{
  pkgs,
  systems,
}:
let
  runnerEntrypoint = pkgs.writeShellApplication {
    name = "garimpo-job-run";
    runtimeInputs = [
      pkgs.coreutils
      pkgs.findutils
      pkgs.gnugrep
    ];
    excludeShellChecks = [ "SC2329" ];
    text = ''
      umask 077

      die() {
        local code="$1"
        shift
        printf 'garimpo-job-run: %s\n' "$*" >&2
        exit "$code"
      }

      validate_segment() {
        local name="$1" value="$2"
        if [ -z "$value" ]; then
          die 64 "$name must not be empty"
        fi
        if [ "''${#value}" -gt 255 ]; then
          die 64 "$name exceeds 255 bytes"
        fi
        if [[ "$value" == *".."* ]] || [[ "$value" == *"/"* ]] || [[ "$value" == *"\\"* ]]; then
          die 64 "$name contains forbidden path characters: $value"
        fi
        if [[ "$value" =~ [[:space:][:cntrl:]] ]]; then
          die 64 "$name contains whitespace or control characters"
        fi
        if [[ ! "$value" =~ ^[A-Za-z0-9][A-Za-z0-9._-]*$ ]]; then
          die 64 "$name is not a valid path segment: $value"
        fi
      }

      normalized_dir=""
      normalize_abs_dir() {
        local name="$1" value="$2"
        if [ -z "$value" ]; then
          die 64 "$name must not be empty"
        fi
        if [[ "$value" != /* ]]; then
          die 64 "$name must be an absolute path: $value"
        fi
        if [[ "$value" =~ [[:space:][:cntrl:]] ]] || [[ "$value" == *"\\"* ]]; then
          die 64 "$name contains whitespace, control characters, or backslashes"
        fi
        while [ "$value" != "/" ] && [[ "$value" == */ ]]; do
          value="''${value%/}"
        done
        if [ "$value" = "/" ]; then
          die 64 "$name must not be /"
        fi
        case "$value/" in
          *"/../"* | *"/./"* | *"//"*)
            die 64 "$name contains traversal or empty segments: $value"
            ;;
        esac
        normalized_dir="$value"
      }

      validate_positive_int() {
        local name="$1" value="$2"
        if [[ ! "$value" =~ ^[1-9][0-9]*$ ]] || [ "''${#value}" -gt 9 ]; then
          die 64 "$name must be a positive integer: $value"
        fi
      }

      reject_output_override() {
        local arg
        for arg in "$@"; do
          case "$arg" in
            --) return 0 ;;
            -o | -o* | --output | --output=*)
              die 64 "do not pass $arg; garimpo-job-run manages --output"
              ;;
          esac
        done
      }

      atomic_copy() {
        local src="$1" dst="$2" dst_dir tmp_dst
        dst_dir="''${dst%/*}"
        mkdir -p -- "$dst_dir"
        tmp_dst="$(mktemp "$dst_dir/.tmp.XXXXXX")"
        if ! cp -- "$src" "$tmp_dst"; then
          rm -f -- "$tmp_dst"
          return 1
        fi
        if ! mv -f -- "$tmp_dst" "$dst"; then
          rm -f -- "$tmp_dst"
          return 1
        fi
      }

      classify_crash() {
        local filename="$1" log_file="$2"
        case "$filename" in
          oom-*)
            printf 'oom'
            return 0
            ;;
          timeout-*)
            printf 'timeout'
            return 0
            ;;
          leak-*)
            printf 'leak'
            return 0
            ;;
          slow-unit-* | slow_unit-*)
            printf 'slow_unit'
            return 0
            ;;
        esac
        if [ -s "$log_file" ]; then
          if grep --quiet --fixed-strings 'panicked at ' -- "$log_file"; then
            printf 'panic'
            return 0
          fi
          if grep --quiet --fixed-strings 'ERROR: AddressSanitizer:' -- "$log_file" ||
            grep --quiet --fixed-strings 'SUMMARY: AddressSanitizer:' -- "$log_file" ||
            grep --quiet --fixed-strings 'runtime error:' -- "$log_file"; then
            printf 'asan'
            return 0
          fi
          if grep --quiet --fixed-strings 'ERROR: libFuzzer: out-of-memory' -- "$log_file" ||
            grep --quiet --fixed-strings 'SUMMARY: libFuzzer: out-of-memory' -- "$log_file"; then
            printf 'oom'
            return 0
          fi
          if grep --quiet --fixed-strings 'ERROR: libFuzzer: timeout' -- "$log_file" ||
            grep --quiet --fixed-strings 'SUMMARY: libFuzzer: timeout' -- "$log_file" ||
            grep --quiet --extended-regexp '^ALARM: working on the last Unit' -- "$log_file"; then
            printf 'timeout'
            return 0
          fi
          if grep --quiet --fixed-strings 'ERROR: LeakSanitizer:' -- "$log_file" ||
            grep --quiet --fixed-strings 'SUMMARY: LeakSanitizer:' -- "$log_file"; then
            printf 'leak'
            return 0
          fi
        fi
        printf 'crash'
      }

      harvest_crashes() {
        local crash_dir="$1" dest_dir="$2" log_file="$3"
        local artifact base sha kind dest_name dest_path
        while IFS= read -r -d "" artifact; do
          base="''${artifact##*/}"
          sha="$(sha256sum -- "$artifact" | cut -d' ' -f1)"
          kind="$(classify_crash "$base" "$log_file")"
          dest_name="''${target}-''${commit}-''${kind}-''${sha}"
          if [ "''${#dest_name}" -gt 255 ]; then
            die 1 "crash filename exceeds 255 bytes: $dest_name"
          fi
          dest_path="$dest_dir/$dest_name"
          if [ ! -f "$dest_path" ]; then
            atomic_copy "$artifact" "$dest_path"
          fi
        done < <(find "$crash_dir" -maxdepth 1 -type f ! -name '.*' -print0 | LC_ALL=C sort -z)
      }

      merge_corpus() {
        local work_dir="$1" dest_dir="$2"
        local input sha dest_path
        while IFS= read -r -d "" input; do
          sha="$(sha256sum -- "$input" | cut -d' ' -f1)"
          dest_path="$dest_dir/$sha"
          if [ ! -f "$dest_path" ]; then
            atomic_copy "$input" "$dest_path"
          fi
        done < <(find "$work_dir" -type f ! -name '.*' -print0 | LC_ALL=C sort -z)
      }

      copy_mutation_outputs() {
        local out_root="$1" report_dir="$2"
        local src_dir="" diff_file rel_path
        if [ -f "$out_root/mutants.out/outcomes.json" ]; then
          src_dir="$out_root/mutants.out"
        elif [ -f "$out_root/outcomes.json" ]; then
          src_dir="$out_root"
        elif [ -d "$out_root/mutants.out" ]; then
          src_dir="$out_root/mutants.out"
        elif [ -d "$out_root" ]; then
          src_dir="$out_root"
        fi
        if [ -z "$src_dir" ]; then
          return 0
        fi
        if [ -f "$src_dir/outcomes.json" ]; then
          atomic_copy "$src_dir/outcomes.json" "$report_dir/outcomes.json"
        fi
        if [ -f "$src_dir/missed.txt" ]; then
          atomic_copy "$src_dir/missed.txt" "$report_dir/missed.txt"
        fi
        if [ -d "$src_dir/diff" ]; then
          while IFS= read -r -d "" diff_file; do
            rel_path="''${diff_file#"$src_dir"/}"
            atomic_copy "$diff_file" "$report_dir/$rel_path"
          done < <(find "$src_dir/diff" -type f ! -name '.*' -print0 | LC_ALL=C sort -z)
        fi
        while IFS= read -r -d "" diff_file; do
          rel_path="''${diff_file#"$src_dir"/}"
          atomic_copy "$diff_file" "$report_dir/$rel_path"
        done < <(find "$src_dir" -maxdepth 1 -type f -name '*.diff' -print0 | LC_ALL=C sort -z)
      }

      if [ "$#" -gt 0 ] && [ "$1" = "--" ]; then
        shift
      fi
      if [ "$#" -eq 0 ]; then
        die 64 "missing target command"
      fi

      run_id="''${GARIMPO_RUN_ID:-}"
      project="''${GARIMPO_PROJECT:-}"
      target="''${GARIMPO_TARGET:-}"
      kind="''${GARIMPO_KIND:-}"
      commit_raw="''${GARIMPO_COMMIT_SHA:-''${GARIMPO_COMMIT_REF:-}}"
      budget="''${GARIMPO_TIME_BUDGET_SECONDS:-}"
      seed_corpus_raw="''${GARIMPO_SEED_CORPUS_DIR:-}"

      validate_segment "GARIMPO_RUN_ID" "$run_id"
      validate_segment "GARIMPO_PROJECT" "$project"
      validate_segment "GARIMPO_TARGET" "$target"
      if [[ "$target" == *- ]]; then
        die 64 "GARIMPO_TARGET must not end with '-': $target"
      fi
      validate_segment "GARIMPO_COMMIT_SHA" "$commit_raw"

      normalize_abs_dir "GARIMPO_DATA_DIR" "''${GARIMPO_DATA_DIR:-/data}"
      data_dir="$normalized_dir"
      normalize_abs_dir "TMPDIR" "''${TMPDIR:-/tmp}"
      tmp_root="$normalized_dir"
      seed_corpus=""
      if [ -n "$seed_corpus_raw" ]; then
        normalize_abs_dir "GARIMPO_SEED_CORPUS_DIR" "$seed_corpus_raw"
        seed_corpus="$normalized_dir"
      fi

      case "$kind" in
        fuzz)
          if [ -z "$budget" ]; then
            die 64 "GARIMPO_TIME_BUDGET_SECONDS is required for fuzz runs"
          fi
          validate_positive_int "GARIMPO_TIME_BUDGET_SECONDS" "$budget"
          if [[ ! "$commit_raw" =~ ^[0-9a-fA-F]{7,40}$ ]]; then
            die 64 "GARIMPO_COMMIT_SHA must be 7-40 hex characters for fuzz runs: $commit_raw"
          fi
          commit="''${commit_raw,,}"
          ;;
        mutation)
          if [ -n "$budget" ]; then
            validate_positive_int "GARIMPO_TIME_BUDGET_SECONDS" "$budget"
          fi
          if [ "$1" = "cargo" ] && [ "$#" -ge 2 ] && [ "$2" = "mutants" ]; then
            reject_output_override "''${@:3}"
          else
            reject_output_override "''${@:2}"
          fi
          ;;
        *)
          die 64 "GARIMPO_KIND must be 'fuzz' or 'mutation' (got '$kind')"
          ;;
      esac

      child_pid=""
      tee_pid=""
      termination_signal=""
      signal_count=0
      child_exit=0
      cleanup_paths=()

      cleanup() {
        if [ -n "$tee_pid" ]; then
          while kill -0 "$tee_pid" 2>/dev/null; do
            wait "$tee_pid" 2>/dev/null || true
          done
          tee_pid=""
        fi
        if [ "''${#cleanup_paths[@]}" -gt 0 ]; then
          rm -rf -- "''${cleanup_paths[@]}"
        fi
      }

      forward_signal() {
        local sig="$1"
        termination_signal="$sig"
        signal_count=$((signal_count + 1))
        if [ -n "$child_pid" ]; then
          kill "-$sig" "$child_pid" 2>/dev/null || true
        fi
      }

      wait_for_child() {
        local pid="$1" status=0 before_count
        while true; do
          before_count="$signal_count"
          set +o errexit
          wait "$pid"
          status=$?
          set -o errexit
          if [ "$signal_count" -eq "$before_count" ]; then
            child_exit="$status"
            return 0
          fi
          if ! kill -0 "$pid" 2>/dev/null; then
            child_exit="$status"
            return 0
          fi
        done
      }

      trap cleanup EXIT
      trap 'forward_signal TERM' TERM
      trap 'forward_signal INT' INT

      if [ "$kind" = "fuzz" ]; then
        binary="$1"
        shift
        corpus_dir="$data_dir/projects/$project/corpus/$target"
        crashes_dir="$data_dir/projects/$project/crashes/$run_id"
        mkdir -p -- "$corpus_dir" "$crashes_dir"

        run_tmp="$(mktemp -d "$tmp_root/garimpo-run.XXXXXX")"
        work_corpus="$(mktemp -d "$tmp_root/garimpo-corpus.XXXXXX")"
        crash_tmp="$tmp_root/crashes"
        rm -rf -- "$crash_tmp"
        mkdir -p -- "$crash_tmp"
        cleanup_paths=("$run_tmp" "$work_corpus" "$crash_tmp")

        log_fifo="$run_tmp/fuzzer.fifo"
        log_file="$run_tmp/fuzzer.log"
        mkfifo "$log_fifo"

        fuzzer_args=("$work_corpus" "$corpus_dir")
        if [ -n "$seed_corpus" ] && [ -d "$seed_corpus" ]; then
          fuzzer_args+=("$seed_corpus")
        fi
        fuzzer_args+=(
          "-max_total_time=$budget"
          "-artifact_prefix=$crash_tmp/"
          "$@"
        )

        if [ -n "$termination_signal" ]; then
          if [ "$termination_signal" = "INT" ]; then
            exit 130
          fi
          exit 143
        fi

        tee "$log_file" < "$log_fifo" &
        tee_pid=$!

        "$binary" "''${fuzzer_args[@]}" > "$log_fifo" 2>&1 &
        child_pid=$!
        if [ -n "$termination_signal" ]; then
          kill "-$termination_signal" "$child_pid" 2>/dev/null || true
        fi

        wait_for_child "$child_pid"
        child_pid=""

        while kill -0 "$tee_pid" 2>/dev/null; do
          wait "$tee_pid" 2>/dev/null || true
        done
        tee_pid=""

        harvest_crashes "$crash_tmp" "$crashes_dir" "$log_file"
        merge_corpus "$work_corpus" "$corpus_dir"

        exit "$child_exit"
      fi

      report_dir="$data_dir/projects/$project/reports/$run_id"
      mkdir -p -- "$report_dir"

      mutants_out="$tmp_root/mutants-out"
      rm -rf -- "$mutants_out"
      mkdir -p -- "$mutants_out"
      cleanup_paths=("$mutants_out")

      if [ "$1" = "cargo" ] && [ "$#" -ge 2 ] && [ "$2" = "mutants" ]; then
        shift 2
        mutation_cmd=(cargo mutants --output "$mutants_out" "$@")
      else
        mutation_bin="$1"
        shift
        mutation_cmd=("$mutation_bin" --output "$mutants_out" "$@")
      fi

      if [ -n "$termination_signal" ]; then
        if [ "$termination_signal" = "INT" ]; then
          exit 130
        fi
        exit 143
      fi

      "''${mutation_cmd[@]}" &
      child_pid=$!
      if [ -n "$termination_signal" ]; then
        kill "-$termination_signal" "$child_pid" 2>/dev/null || true
      fi

      wait_for_child "$child_pid"
      child_pid=""

      copy_mutation_outputs "$mutants_out" "$report_dir"

      exit "$child_exit"
    '';
    meta = {
      description = "Container entrypoint wrapper for garimpo fuzzing and mutation jobs";
      homepage = "https://github.com/lorenzolfm/garimpo";
      mainProgram = "garimpo-job-run";
      platforms = systems;
    };
  };

  mockFuzz = pkgs.writeShellScript "mock-fuzz" ''
    set -euo pipefail
    work_corpus="$1"
    persistent_corpus="$2"
    shift 2

    artifact_prefix=""
    max_total_time=""
    saw_extra_flag=0
    seed_dir=""
    for arg in "$@"; do
      case "$arg" in
        -artifact_prefix=*) artifact_prefix="''${arg#-artifact_prefix=}" ;;
        -max_total_time=*) max_total_time="''${arg#-max_total_time=}" ;;
        -max_len=4096) saw_extra_flag=1 ;;
        -*) ;;
        *) seed_dir="$arg" ;;
      esac
    done

    if [ -n "''${MOCK_ARGS_LOG:-}" ]; then
      printf 'work=%s\npersistent=%s\nseed=%s\nbudget=%s\nprefix=%s\nextra=%s\n' \
        "$work_corpus" "$persistent_corpus" "$seed_dir" \
        "$max_total_time" "$artifact_prefix" "$saw_extra_flag" > "$MOCK_ARGS_LOG"
    fi

    case "''${MOCK_MODE:-normal}" in
      normal)
        printf 'corpus-alpha' > "$work_corpus/new_1"
        printf 'corpus-beta' > "$work_corpus/new_2"
        printf '%s\n' '#1024 DONE cov: 42 ft: 99 corp: 2/23b exec/s: 512 rss: 32Mb'
        exit 0
        ;;
      crashes)
        printf 'pre-crash-seed' > "$work_corpus/before_crash"
        printf 'crash-payload-generic' > "''${artifact_prefix}crash-deadbeef"
        printf 'oom-payload' > "''${artifact_prefix}oom-1111"
        printf 'timeout-payload' > "''${artifact_prefix}timeout-2222"
        printf 'leak-payload' > "''${artifact_prefix}leak-3333"
        printf 'slow-payload' > "''${artifact_prefix}slow-unit-4444"
        printf 'ERROR: libFuzzer: deadly signal\n' >&2
        exit 77
        ;;
      panic)
        printf 'panic-payload' > "''${artifact_prefix}crash-aaaa"
        printf "thread 'main' panicked at src/lib.rs:12:5: boom\n" >&2
        exit 77
        ;;
      asan)
        printf 'asan-payload' > "''${artifact_prefix}crash-bbbb"
        printf 'ERROR: AddressSanitizer: heap-buffer-overflow on address 0x1\n' >&2
        exit 1
        ;;
      sigterm)
        stop_requested=0
        on_term() {
          stop_requested=1
        }
        trap on_term TERM
        : > "$MOCK_READY_FILE"
        while [ "$stop_requested" -eq 0 ]; do
          sleep 0.05
        done
        printf 'flushed-on-term' > "$work_corpus/flushed"
        : > "$MOCK_TERM_FILE"
        printf '%s\n' '#50 DONE cov: 10 ft: 12 corp: 1/15b exec/s: 100 rss: 20Mb'
        exit 0
        ;;
      *)
        exit 99
        ;;
    esac
  '';

  mockMutants = pkgs.writeShellScript "mock-mutants" ''
    set -euo pipefail
    out_dir=""
    expect_output=0
    args_seen=""
    for arg in "$@"; do
      if [ "$expect_output" -eq 1 ]; then
        out_dir="$arg"
        expect_output=0
        continue
      fi
      case "$arg" in
        --output) expect_output=1 ;;
        --output=*) out_dir="''${arg#--output=}" ;;
        *) args_seen="''${args_seen} ''${arg}" ;;
      esac
    done

    if [ -n "''${MOCK_ARGS_LOG:-}" ]; then
      printf 'out=%s\nargs=%s\n' "$out_dir" "$args_seen" > "$MOCK_ARGS_LOG"
    fi

    case "''${MOCK_MODE:-nested}" in
      nested)
        mkdir -p "$out_dir/mutants.out/diff"
        printf '{"outcomes":[{"scenario":"Baseline","summary":"Success"}]}\n' \
          > "$out_dir/mutants.out/outcomes.json"
        printf -- '--- a/src/lib.rs\n+++ b/src/lib.rs\n' \
          > "$out_dir/mutants.out/diff/0001.diff"
        printf 'src/lib.rs:10: missed\n' > "$out_dir/mutants.out/missed.txt"
        exit 2
        ;;
      flat)
        mkdir -p "$out_dir/diff"
        printf '{"outcomes":[]}\n' > "$out_dir/outcomes.json"
        printf -- '--- flat\n' > "$out_dir/diff/0002.diff"
        exit 0
        ;;
      sigterm)
        stop_requested=0
        on_term() {
          stop_requested=1
        }
        trap on_term TERM
        : > "$MOCK_READY_FILE"
        while [ "$stop_requested" -eq 0 ]; do
          sleep 0.05
        done
        mkdir -p "$out_dir/mutants.out"
        printf '{"outcomes":[{"scenario":"Baseline","summary":"Success"}]}\n' \
          > "$out_dir/mutants.out/outcomes.json"
        : > "$MOCK_TERM_FILE"
        exit 143
        ;;
      *)
        exit 99
        ;;
    esac
  '';

  mockCargo = pkgs.writeShellScript "cargo" ''
    set -euo pipefail
    if [ "$1" != "mutants" ]; then
      exit 98
    fi
    shift
    exec ${mockMutants} "$@"
  '';

  runnerEntrypointCheck =
    pkgs.runCommand "garimpo-runner-entrypoint-check"
      {
        nativeBuildInputs = [
          runnerEntrypoint
          pkgs.coreutils
          pkgs.findutils
          pkgs.gnugrep
        ];
      }
      ''
        set -euo pipefail

        fail() {
          printf 'FAIL: %s\n' "$*" >&2
          exit 1
        }

        assert_eq() {
          local actual="$1" expected="$2" label="$3"
          if [ "$actual" != "$expected" ]; then
            fail "$label: expected '$expected', got '$actual'"
          fi
        }

        wait_for_file() {
          local path="$1" step
          for ((step = 0; step < 200; step++)); do
            if [ -e "$path" ]; then
              return 0
            fi
            sleep 0.05
          done
          fail "timed out waiting for $path"
        }

        test_fuzz_normal_and_corpus_merge() {
          local root data tmp seed args_log status=0
          root="$(mktemp -d "$NIX_BUILD_TOP/fuzz-normal.XXXXXX")"
          data="$root/data"
          tmp="$root/tmp"
          seed="$root/seed"
          args_log="$root/args.log"
          mkdir -p "$data" "$tmp" "$seed"
          printf 'seed-0' > "$seed/init"

          TMPDIR="$tmp" \
          GARIMPO_RUN_ID="run-001" \
          GARIMPO_PROJECT="elo" \
          GARIMPO_TARGET="machines" \
          GARIMPO_KIND="fuzz" \
          GARIMPO_COMMIT_SHA="a1b2c3d4" \
          GARIMPO_DATA_DIR="$data" \
          GARIMPO_TIME_BUDGET_SECONDS="45" \
          GARIMPO_SEED_CORPUS_DIR="$seed" \
          MOCK_MODE="normal" \
          MOCK_ARGS_LOG="$args_log" \
            garimpo-job-run ${mockFuzz} -max_len=4096 || status=$?

          assert_eq "$status" "0" "fuzz normal exit code"
          grep --quiet --fixed-strings "budget=45" "$args_log" || fail "missing max_total_time"
          grep --quiet --fixed-strings "prefix=$tmp/crashes/" "$args_log" ||
            fail "missing artifact_prefix"
          grep --quiet --fixed-strings \
            "persistent=$data/projects/elo/corpus/machines" "$args_log" ||
            fail "missing persistent corpus arg"
          grep --quiet --fixed-strings "seed=$seed" "$args_log" || fail "missing seed corpus arg"
          grep --quiet --fixed-strings "extra=1" "$args_log" || fail "missing extra flag"

          [ -d "$data/projects/elo/crashes/run-001" ] || fail "crashes dir not created"
          assert_eq "$(find "$data/projects/elo/crashes/run-001" -mindepth 1 | wc -l)" "0" \
            "crashes dir should be empty"

          local sha_a sha_b
          sha_a="$(printf 'corpus-alpha' | sha256sum | cut -d' ' -f1)"
          sha_b="$(printf 'corpus-beta' | sha256sum | cut -d' ' -f1)"
          [ -f "$data/projects/elo/corpus/machines/$sha_a" ] || fail "missing merged corpus-alpha"
          [ -f "$data/projects/elo/corpus/machines/$sha_b" ] || fail "missing merged corpus-beta"
          assert_eq "$(cat "$data/projects/elo/corpus/machines/$sha_a")" "corpus-alpha" \
            "corpus-alpha bytes"
          assert_eq "$(find "$data/projects/elo/corpus/machines" -type f | wc -l)" "2" \
            "merged corpus file count"
        }

        test_fuzz_crashes_hashing_and_classification() {
          local root data tmp status=0
          root="$(mktemp -d "$NIX_BUILD_TOP/fuzz-crashes.XXXXXX")"
          data="$root/data"
          tmp="$root/tmp"
          mkdir -p "$data" "$tmp"

          TMPDIR="$tmp" \
          GARIMPO_RUN_ID="run-crash-1" \
          GARIMPO_PROJECT="elo" \
          GARIMPO_TARGET="compact_size" \
          GARIMPO_KIND="fuzz" \
          GARIMPO_COMMIT_SHA="DEADBEEF1234" \
          GARIMPO_DATA_DIR="$data" \
          GARIMPO_TIME_BUDGET_SECONDS="30" \
          MOCK_MODE="crashes" \
            garimpo-job-run ${mockFuzz} || status=$?

          assert_eq "$status" "77" "fuzz crash exit code"

          local cdir="$data/projects/elo/crashes/run-crash-1"
          local s_crash s_oom s_to s_leak s_slow s_seed
          s_crash="$(printf 'crash-payload-generic' | sha256sum | cut -d' ' -f1)"
          s_oom="$(printf 'oom-payload' | sha256sum | cut -d' ' -f1)"
          s_to="$(printf 'timeout-payload' | sha256sum | cut -d' ' -f1)"
          s_leak="$(printf 'leak-payload' | sha256sum | cut -d' ' -f1)"
          s_slow="$(printf 'slow-payload' | sha256sum | cut -d' ' -f1)"
          s_seed="$(printf 'pre-crash-seed' | sha256sum | cut -d' ' -f1)"

          [ -f "$cdir/compact_size-deadbeef1234-crash-$s_crash" ] || fail "missing crash artifact"
          [ -f "$cdir/compact_size-deadbeef1234-oom-$s_oom" ] || fail "missing oom artifact"
          [ -f "$cdir/compact_size-deadbeef1234-timeout-$s_to" ] || fail "missing timeout artifact"
          [ -f "$cdir/compact_size-deadbeef1234-leak-$s_leak" ] || fail "missing leak artifact"
          [ -f "$cdir/compact_size-deadbeef1234-slow_unit-$s_slow" ] ||
            fail "missing slow_unit artifact"
          assert_eq "$(cat "$cdir/compact_size-deadbeef1234-crash-$s_crash")" \
            "crash-payload-generic" "crash payload bytes"
          assert_eq "$(find "$cdir" -name '.tmp.*' | wc -l)" "0" "no leftover tmp files"
          [ -f "$data/projects/elo/corpus/compact_size/$s_seed" ] ||
            fail "pre-crash corpus not merged"

          status=0
          TMPDIR="$tmp" \
          GARIMPO_RUN_ID="run-panic-1" \
          GARIMPO_PROJECT="elo" \
          GARIMPO_TARGET="frame" \
          GARIMPO_KIND="fuzz" \
          GARIMPO_COMMIT_REF="0123456789abcdef" \
          GARIMPO_DATA_DIR="$data" \
          GARIMPO_TIME_BUDGET_SECONDS="30" \
          MOCK_MODE="panic" \
            garimpo-job-run ${mockFuzz} || status=$?

          assert_eq "$status" "77" "fuzz panic exit code"
          local s_panic
          s_panic="$(printf 'panic-payload' | sha256sum | cut -d' ' -f1)"
          [ -f "$data/projects/elo/crashes/run-panic-1/frame-0123456789abcdef-panic-$s_panic" ] ||
            fail "missing panic-classified crash artifact"

          status=0
          TMPDIR="$tmp" \
          GARIMPO_RUN_ID="run-asan-1" \
          GARIMPO_PROJECT="elo" \
          GARIMPO_TARGET="block" \
          GARIMPO_KIND="fuzz" \
          GARIMPO_COMMIT_SHA="abcdef0" \
          GARIMPO_DATA_DIR="$data" \
          GARIMPO_TIME_BUDGET_SECONDS="30" \
          MOCK_MODE="asan" \
            garimpo-job-run ${mockFuzz} || status=$?

          assert_eq "$status" "1" "fuzz asan exit code"
          local s_asan
          s_asan="$(printf 'asan-payload' | sha256sum | cut -d' ' -f1)"
          [ -f "$data/projects/elo/crashes/run-asan-1/block-abcdef0-asan-$s_asan" ] ||
            fail "missing asan-classified crash artifact"
        }

        test_fuzz_sigterm_forwarding() {
          local root data tmp ready term_seen pid status=0
          root="$(mktemp -d "$NIX_BUILD_TOP/fuzz-sigterm.XXXXXX")"
          data="$root/data"
          tmp="$root/tmp"
          ready="$root/ready"
          term_seen="$root/term-seen"
          mkdir -p "$data" "$tmp"

          TMPDIR="$tmp" \
          GARIMPO_RUN_ID="run-term-1" \
          GARIMPO_PROJECT="elo" \
          GARIMPO_TARGET="utxo" \
          GARIMPO_KIND="fuzz" \
          GARIMPO_COMMIT_SHA="1234567" \
          GARIMPO_DATA_DIR="$data" \
          GARIMPO_TIME_BUDGET_SECONDS="600" \
          MOCK_MODE="sigterm" \
          MOCK_READY_FILE="$ready" \
          MOCK_TERM_FILE="$term_seen" \
            garimpo-job-run ${mockFuzz} &
          pid=$!

          wait_for_file "$ready"
          kill -TERM "$pid"
          wait "$pid" || status=$?

          assert_eq "$status" "0" "fuzz sigterm clean flush exit code"
          [ -f "$term_seen" ] || fail "child did not receive SIGTERM"
          local s_flushed
          s_flushed="$(printf 'flushed-on-term' | sha256sum | cut -d' ' -f1)"
          [ -f "$data/projects/elo/corpus/utxo/$s_flushed" ] ||
            fail "corpus flushed during SIGTERM was not merged"
        }

        test_mutation_outputs_and_cargo_subcommand() {
          local root data tmp args_log bin_dir status=0
          root="$(mktemp -d "$NIX_BUILD_TOP/mutants-normal.XXXXXX")"
          data="$root/data"
          tmp="$root/tmp"
          args_log="$root/args.log"
          bin_dir="$root/bin"
          mkdir -p "$data" "$tmp" "$bin_dir"
          ln -s ${mockCargo} "$bin_dir/cargo"

          PATH="$bin_dir:$PATH" \
          TMPDIR="$tmp" \
          GARIMPO_RUN_ID="mut-001" \
          GARIMPO_PROJECT="elo" \
          GARIMPO_TARGET="elo-mutants" \
          GARIMPO_KIND="mutation" \
          GARIMPO_COMMIT_SHA="a1b2c3d" \
          GARIMPO_DATA_DIR="$data" \
          MOCK_MODE="nested" \
          MOCK_ARGS_LOG="$args_log" \
            garimpo-job-run cargo mutants --package elo -- --nocapture || status=$?

          assert_eq "$status" "2" "mutation missed-mutants exit code"
          grep --quiet --fixed-strings "out=$tmp/mutants-out" "$args_log" ||
            fail "missing --output arg"
          grep --quiet --fixed-strings "args= --package elo -- --nocapture" "$args_log" ||
            fail "extra mutation args not preserved"
          [ -f "$data/projects/elo/reports/mut-001/outcomes.json" ] ||
            fail "missing outcomes.json"
          [ -f "$data/projects/elo/reports/mut-001/diff/0001.diff" ] ||
            fail "missing missed diff"
          [ -f "$data/projects/elo/reports/mut-001/missed.txt" ] ||
            fail "missing missed.txt"

          status=0
          TMPDIR="$tmp" \
          GARIMPO_RUN_ID="mut-002" \
          GARIMPO_PROJECT="elo" \
          GARIMPO_TARGET="elo-mutants" \
          GARIMPO_KIND="mutation" \
          GARIMPO_COMMIT_SHA="a1b2c3d" \
          GARIMPO_DATA_DIR="$data" \
          MOCK_MODE="flat" \
            garimpo-job-run ${mockMutants} --jobs 2 || status=$?

          assert_eq "$status" "0" "flat mutation exit code"
          [ -f "$data/projects/elo/reports/mut-002/outcomes.json" ] ||
            fail "missing flat outcomes.json"
          [ -f "$data/projects/elo/reports/mut-002/diff/0002.diff" ] ||
            fail "missing flat diff"
        }

        test_mutation_sigterm_forwarding() {
          local root data tmp ready term_seen pid status=0
          root="$(mktemp -d "$NIX_BUILD_TOP/mutants-sigterm.XXXXXX")"
          data="$root/data"
          tmp="$root/tmp"
          ready="$root/ready"
          term_seen="$root/term-seen"
          mkdir -p "$data" "$tmp"

          TMPDIR="$tmp" \
          GARIMPO_RUN_ID="mut-term-1" \
          GARIMPO_PROJECT="elo" \
          GARIMPO_TARGET="elo-mutants" \
          GARIMPO_KIND="mutation" \
          GARIMPO_COMMIT_SHA="a1b2c3d" \
          GARIMPO_DATA_DIR="$data" \
          MOCK_MODE="sigterm" \
          MOCK_READY_FILE="$ready" \
          MOCK_TERM_FILE="$term_seen" \
            garimpo-job-run ${mockMutants} &
          pid=$!

          wait_for_file "$ready"
          kill -TERM "$pid"
          wait "$pid" || status=$?

          assert_eq "$status" "143" "mutation sigterm exit code"
          [ -f "$term_seen" ] || fail "mutation child did not receive SIGTERM"
          [ -f "$data/projects/elo/reports/mut-term-1/outcomes.json" ] ||
            fail "partial outcomes.json not copied on SIGTERM"
        }

        test_invalid_inputs_never_touch_data() {
          local root data tmp
          root="$(mktemp -d "$NIX_BUILD_TOP/invalid.XXXXXX")"
          data="$root/data"
          tmp="$root/tmp"
          mkdir -p "$data" "$tmp"

          expect_rejected() {
            local label="$1" status=0
            shift
            env "$@" > /dev/null 2>&1 || status=$?
            assert_eq "$status" "64" "invalid case '$label' exit code"
            assert_eq "$(find "$data" -mindepth 1 | wc -l)" "0" \
              "invalid case '$label' touched $data"
          }

          local base=(
            "TMPDIR=$tmp"
            "GARIMPO_RUN_ID=run-1"
            "GARIMPO_PROJECT=elo"
            "GARIMPO_TARGET=machines"
            "GARIMPO_KIND=fuzz"
            "GARIMPO_COMMIT_SHA=a1b2c3d"
            "GARIMPO_DATA_DIR=$data"
            "GARIMPO_TIME_BUDGET_SECONDS=30"
          )

          expect_rejected "dotdot-project" "''${base[@]}" "GARIMPO_PROJECT=../etc" \
            garimpo-job-run ${mockFuzz}
          expect_rejected "slash-project" "''${base[@]}" "GARIMPO_PROJECT=a/b" \
            garimpo-job-run ${mockFuzz}
          expect_rejected "space-project" "''${base[@]}" "GARIMPO_PROJECT=a b" \
            garimpo-job-run ${mockFuzz}
          expect_rejected "dotdot-target" "''${base[@]}" "GARIMPO_TARGET=foo..bar" \
            garimpo-job-run ${mockFuzz}
          expect_rejected "trailing-dash-target" "''${base[@]}" "GARIMPO_TARGET=bad-" \
            garimpo-job-run ${mockFuzz}
          expect_rejected "leading-dash-run-id" "''${base[@]}" "GARIMPO_RUN_ID=-bad" \
            garimpo-job-run ${mockFuzz}
          expect_rejected "non-hex-commit" "''${base[@]}" "GARIMPO_COMMIT_SHA=not-hex" \
            garimpo-job-run ${mockFuzz}
          expect_rejected "traversal-data-dir" "''${base[@]}" "GARIMPO_DATA_DIR=$data/../x" \
            garimpo-job-run ${mockFuzz}
          expect_rejected "relative-data-dir" "''${base[@]}" "GARIMPO_DATA_DIR=rel/data" \
            garimpo-job-run ${mockFuzz}
          expect_rejected "bad-kind" "''${base[@]}" "GARIMPO_KIND=unknown" \
            garimpo-job-run ${mockFuzz}
          expect_rejected "zero-budget" "''${base[@]}" "GARIMPO_TIME_BUDGET_SECONDS=0" \
            garimpo-job-run ${mockFuzz}
          expect_rejected "missing-cmd" "''${base[@]}" garimpo-job-run
          expect_rejected "output-override" "''${base[@]}" "GARIMPO_KIND=mutation" \
            garimpo-job-run ${mockMutants} --output /tmp/other
        }

        test_fuzz_normal_and_corpus_merge
        test_fuzz_crashes_hashing_and_classification
        test_fuzz_sigterm_forwarding
        test_mutation_outputs_and_cargo_subcommand
        test_mutation_sigterm_forwarding
        test_invalid_inputs_never_touch_data

        touch "$out"
      '';
in
{
  package = runnerEntrypoint;
  check = runnerEntrypointCheck;
}
