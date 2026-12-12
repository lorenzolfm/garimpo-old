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
    scope_test_packages=true
    previous=
    for arg in "$@"; do
      refuse_nextest "$arg"
      if [ "$to_nextest" = false ]; then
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
          -h | --help | --version | --list | --list-files | --emit-schema | --emit-schema=* \
            | --completions | --completions=* | --Zmutate-file | --Zmutate-file=* \
            | --test-workspace | --test-workspace=* | --test-package | --test-package=*)
            scope_test_packages=false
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
    scope_args=()
    if [ "$scope_test_packages" = true ]; then
      mutated_packages="$(
        (cd "$OLDPWD" && cargo mutants --dir "$root" --workspace --list --json "$@") |
          jq --compact-output '[.[].package] | unique'
      )"
      if [ -n "$mutated_packages" ] && [ "$mutated_packages" != "[]" ]; then
        mapfile -t test_packages < <(
          cargo metadata --manifest-path "$root/Cargo.toml" --format-version 1 --no-deps |
            jq --raw-output --argjson seeds "$mutated_packages" '
              (
                .packages
                | map({
                    key: .name,
                    value: [.dependencies[] | select(.path != null) | .name] | unique
                  })
                | from_entries
              ) as $deps
              | $seeds
              | until(
                  . as $cur
                  | (
                      [
                        $deps
                        | to_entries[]
                        | select(.value | any(. as $dep | $cur | index($dep)))
                        | .key
                      ] + $cur | unique
                    ) == $cur;
                  . as $cur
                  | (
                      [
                        $deps
                        | to_entries[]
                        | select(.value | any(. as $dep | $cur | index($dep)))
                        | .key
                      ] + $cur | unique
                    )
                )
              | .[]
            '
        )
        wait "$!"
        scope_args=(--test-workspace=false)
        for package in "''${test_packages[@]}"; do
          scope_args+=(--test-package "$package")
        done
      fi
    fi

    ${onTestPostgres ''
      (cd "$OLDPWD" && cargo mutants --dir "$root" --workspace "''${scope_args[@]}" "$@")
    ''}
  '';
}
