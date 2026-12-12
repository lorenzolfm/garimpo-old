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
          --test-workspace | --test-workspace=* | --test-package | --test-package=* \
            | --iterate | --shard | --shard=* | --list | --list-files | --check \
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
      (
        cd "$OLDPWD"
        cargo mutants --dir "$root" --workspace --iterate --test-workspace=false \
          "''${test_args[@]}" "$@"
      )
    }

    ${onTestPostgres ''run_mutants "$@"''}
  '';
}
