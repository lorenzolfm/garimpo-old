{
  pkgs,
  buildTools,
  testTools,
  onTestPostgres,
  localTestPostgres,
  ...
}:
{
  name = "mutants";
  usage = "[args...]";
  help = "cargo mutants on nextest; --in-diff <file> takes only the lines of a diff";
  tools =
    buildTools
    ++ testTools
    ++ [
      localTestPostgres
      pkgs.cargo-mutants
      pkgs.git
      pkgs.jq
    ];
  text = ''
    refuse() {
      echo "dev mutants: $1 is refused, as the flake checks .cargo/mutants.toml's timeout" >&2
      exit 2
    }
    refuse_nextest() {
      case "$1" in
        --retries | --retries=* | --config-file | --config-file=* | --tool-config-file \
          | --tool-config-file=*)
          refuse "$1"
          ;;
      esac
    }

    to_nextest=false
    two_pass=true
    sharded=false
    output_dir=
    previous=
    for arg in "$@"; do
      refuse_nextest "$arg"
      if [ "$to_nextest" = false ]; then
        case "$previous" in
          -o | --output)
            output_dir="$arg"
            previous=
            continue
            ;;
        esac
        case "$arg" in
          --) to_nextest=true ;;
          -t | -t* | --timeout | --timeout=* | --minimum-test-timeout | --minimum-test-timeout=* \
            | --config | --config=* | --no-config | --baseline=skip)
            refuse "$arg"
            ;;
          skip) if [ "$previous" = --baseline ]; then refuse "--baseline skip"; fi ;;
          --cargo-test-arg=*) refuse_nextest "''${arg#--cargo-test-arg=}" ;;
          --cargo-arg=*) refuse_nextest "''${arg#--cargo-arg=}" ;;
          -C?*)
            value="''${arg#-C}"
            refuse_nextest "''${value#=}"
            ;;
          --output=*) output_dir="''${arg#--output=}" ;;
          -o?*)
            value="''${arg#-o}"
            output_dir="''${value#=}"
            ;;
          --shard | --shard=*)
            sharded=true
            ;;
          --test-workspace | --test-workspace=* | --test-package | --test-package=* \
            | --iterate | --list | --list-files | --check \
            | --emit-schema | --emit-schema=* | --completions | --completions=* \
            | --Zmutate-file | --Zmutate-file=* | -h | --help | --version)
            two_pass=false
            ;;
        esac
      fi
      previous="$arg"
    done
    for variable in CARGO_MUTANTS_MINIMUM_TEST_TIMEOUT NEXTEST_RETRIES; do
      if [ -n "''${!variable+set}" ]; then
        refuse "$variable"
      fi
    done

    root="$PWD"
    if [ -z "$output_dir" ]; then
      output_dir="''${CARGO_MUTANTS_OUTPUT:-$root}"
    fi

    reverse_deps() {
      local outcomes="$output_dir/mutants.out/outcomes.json"
      if [ ! -f "$outcomes" ]; then
        return 0
      fi
      cargo metadata --manifest-path "$root/Cargo.toml" --no-deps --format-version 1 |
        jq --raw-output --slurpfile out "$outcomes" '
          .packages as $pkgs
          | ([ $pkgs[].name ] | map({ (.): true }) | add) as $ws
          | (reduce $pkgs[] as $p ({};
              reduce ($p.dependencies[] | select($ws[.name] and .name != $p.name)) as $d (.;
                .[$d.name] = ((.[$d.name] // []) + [$p.name] | unique)
              )
            )) as $rev
          | ([ $out[0].outcomes[]
              | select(.summary == "MissedMutant")
              | .scenario.Mutant.package
            ] | unique) as $missed
          | ([ $missed[] as $m | ($rev[$m] // [])[] ] | unique) as $start
          | { seen: $start, frontier: $start }
          | until(.frontier | length == 0;
              ([ .frontier[] as $u | ($rev[$u] // [])[] ] | unique) - .seen as $next
              | { seen: ((.seen + $next) | unique), frontier: $next }
            )
          | .seen[]
        '
    }

    missed_patterns() {
      local files=()
      local file
      for file in "$output_dir/mutants.out/missed.txt" "$output_dir/mutants.out/timeout.txt"; do
        if [ -f "$file" ]; then
          files+=("$file")
        fi
      done
      if [ "''${#files[@]}" -eq 0 ]; then
        return 0
      fi
      jq --raw-input --raw-output '
        select(length > 0)
        | "^" + gsub("(?<c>[\\\\.^$|?*+()\\[\\]{}])"; "\\\(.c)") + "$"
      ' "''${files[@]}"
    }

    run_mutants() {
      if [ "$two_pass" = false ]; then
        (cd "$OLDPWD" && cargo mutants --dir "$root" --workspace "$@")
        return
      fi

      local pass1_status=0
      (
        cd "$OLDPWD"
        cargo mutants --dir "$root" --workspace --test-workspace=false "$@"
      ) || pass1_status=$?
      if [ "$pass1_status" -ne 2 ]; then
        return "$pass1_status"
      fi

      local dependents=()
      mapfile -t dependents < <(cd "$OLDPWD" && reverse_deps)
      wait "$!"
      if [ "''${#dependents[@]}" -eq 0 ]; then
        return "$pass1_status"
      fi

      local test_args=()
      local package
      for package in "''${dependents[@]}"; do
        test_args+=(--test-package "$package")
      done
      if [ "$sharded" = false ]; then
        (
          cd "$OLDPWD"
          cargo mutants --dir "$root" --workspace --iterate --test-workspace=false \
            "''${test_args[@]}" "$@"
        )
        return
      fi

      local patterns=()
      mapfile -t patterns < <(cd "$OLDPWD" && missed_patterns)
      wait "$!"
      if [ "''${#patterns[@]}" -eq 0 ]; then
        echo "dev mutants: pass 1 exited 2 with no missed or timed-out mutant to re-test" >&2
        return "$pass1_status"
      fi

      local re_args=()
      local pattern
      for pattern in "''${patterns[@]}"; do
        re_args+=(--re "$pattern")
      done

      local pass2_args=()
      local in_nextest=false
      local skip_value=false
      local arg
      for arg in "$@"; do
        if [ "$in_nextest" = true ]; then
          pass2_args+=("$arg")
          continue
        fi
        if [ "$skip_value" = true ]; then
          skip_value=false
          continue
        fi
        case "$arg" in
          --)
            in_nextest=true
            pass2_args+=("$arg")
            ;;
          --shard | --sharding | -F | --re)
            skip_value=true
            ;;
          --shard=* | --sharding=* | --re=* | -F?*)
            ;;
          *)
            pass2_args+=("$arg")
            ;;
        esac
      done

      (
        cd "$OLDPWD"
        cargo mutants --dir "$root" --workspace --test-workspace=false \
          "''${test_args[@]}" "''${re_args[@]}" "''${pass2_args[@]}"
      )
    }

    ${onTestPostgres ''run_mutants "$@"''}
  '';
}
