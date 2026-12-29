#!/usr/bin/env bash
# All code-quality checks, without the tests. Docs: docs/build.md.
set -euo pipefail

readonly SCRIPT_NAME="${0##*/}"
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
readonly ROOT_DIR

# In the order they are printed
readonly CHECKS=(rustfmt files numbers words ruff mypy pyright typescript shellcheck shfmt syntax swiftlint
    machete deny advisories clippy)

# The web library's browser scripts. The build makes the JavaScript from them
readonly SCRIPTS_DIR=macos/crates/web/scripts

# The program of the files, numbers, words and clippy checks, built from quality/
readonly QUALITY="$ROOT_DIR/quality/target/release/quality"
QUALITY_BUILT=false

export CARGO_BUILD_JOBS=4
# Homebrew's rustup is not on PATH by itself, and rust-toolchain.toml needs it
if [[ -d /opt/homebrew/opt/rustup/bin ]]; then
    export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
fi
# Where a tool may be that the PATH of a hook lacks. Last, so that what is on
# the PATH goes first
for folder in /opt/homebrew/bin "${XDG_DATA_HOME:-$HOME/.local/share}/nvim/mason/bin"; do
    [[ ! -d $folder ]] || PATH="$PATH:$folder"
done

LOG_DIR=""
cleanup() { [[ -z $LOG_DIR ]] || rm -rf "$LOG_DIR"; }
trap cleanup EXIT

die() {
    printf '%s: %s\n' "$SCRIPT_NAME" "$*" >&2
    exit 1
}
usage_error() {
    printf '%s: %s\nTry '\''%s --help'\''.\n' "$SCRIPT_NAME" "$1" "$SCRIPT_NAME" >&2
    exit 2
}

usage() {
    cat <<EOF
Usage: $SCRIPT_NAME [options] [check...]

Checks (default: all): ${CHECKS[*]}

Options:
      --format   format all Rust, shell and Python code, check nothing
      --shrink   record smaller files, functions and counts in quality/*.txt, and
                 remove the lines of quality/words.txt that nothing needs
  -h, --help     show this help
EOF
}

SELECTED=()
SHRINK=()
IS_FORMAT=false

parse_args() {
    while (($#)); do
        case "$1" in
            --shrink) SHRINK=(--shrink) ;;
            --format) IS_FORMAT=true ;;
            -h | --help)
                usage
                exit 0
                ;;
            -*) usage_error "unknown option: $1" ;;
            *)
                [[ " ${CHECKS[*]} " == *" $1 "* ]] || usage_error "unknown check: $1"
                SELECTED+=("$1")
                ;;
        esac
        shift
    done
    if [[ $IS_FORMAT == true ]] && ((${#SELECTED[@]} + ${#SHRINK[@]})); then
        usage_error "--format takes no check and no --shrink"
    fi
    ((${#SELECTED[@]})) || SELECTED=("${CHECKS[@]}")
}

# What git has or would add, without what is vendored or deleted
repo_files() {
    local file
    git ls-files -z --cached --others --exclude-standard -- . ':!vendor' |
        while IFS= read -r -d '' file; do
            [[ ! -f $file ]] || printf './%s\0' "$file"
        done
}

# Those of them whose name matches $1, or whose first line matches $2
files_of() {
    # The $0 is awk's, not the shell's
    # shellcheck disable=SC2016
    repo_files | LC_ALL=C NAME="$1" FIRST="$2" xargs -0 awk '
    FNR == 1 {
      if (FILENAME ~ ENVIRON["NAME"] || $0 ~ ENVIRON["FIRST"]) print substr(FILENAME, 3)
      nextfile
    }'
}

SHELL_SCRIPTS=()
# What ruff takes, and of it what has code for mypy and pyright
PYTHON_ALL=()
PYTHON_CODE=()

# No lists by hand: a new file is checked too
find_files() {
    local shell python file
    shell="$(files_of '[.]sh$' '^#!.*[/ ](ba|da)?sh([ \t]|$)')" || die "cannot list the files"
    python="$(files_of '[.]pyi?$' '^#!.*python')" || die "cannot list the files"
    [[ -n $shell && -n $python ]] || die "found no shell scripts or no Python"
    while IFS= read -r file; do
        SHELL_SCRIPTS+=("$file")
    done <<<"$shell"
    while IFS= read -r file; do
        PYTHON_ALL+=("$file")
        [[ $file == *.pyi ]] || PYTHON_CODE+=("$file")
    done <<<"$python"
}

# Fails with how to install it, into the check's own log
need() {
    local hint="$1"
    shift
    "$@" >/dev/null 2>&1 && return 0
    local tool="$*"
    tool="${tool% --version}"
    printf 'missing tool: %s (install: %s)\n' "${tool% version}" "$hint"
    return 1
}

need_cargo() { need "https://rustup.rs, or brew install rustup" cargo --version; }
need_rustfmt() {
    need_cargo || return 1
    need "rustup component add rustfmt" cargo fmt --version
}
need_ruff() { need "brew install ruff, or pipx install ruff" ruff --version; }
need_shfmt() { need "brew install shfmt, or apt install shfmt" shfmt --version; }
need_tsc() { need "brew install typescript" tsc --version; }

# Builds it once, before the checks that need it, which run side by side
build_quality() {
    case " ${SELECTED[*]} " in
        *" files "* | *" numbers "* | *" words "* | *" clippy "*) ;;
        *) return 0 ;;
    esac
    if need_cargo >"$LOG_DIR/quality.build" 2>&1 &&
        (cd "$ROOT_DIR/quality" && cargo build --release --quiet --locked --target-dir target) >>"$LOG_DIR/quality.build" 2>&1; then
        QUALITY_BUILT=true
    fi
}

# Fails with why it could not be built, into the check's own log
need_quality() {
    [[ $QUALITY_BUILT == true ]] && return 0
    cat "$LOG_DIR/quality.build"
    return 1
}

# Runs a command in every workspace and fails if one does
in_workspaces() {
    local status=0 workspace
    for workspace in kindle macos shared quality; do
        printf -- '-- %s\n' "$workspace"
        (cd "$ROOT_DIR/$workspace" && "$@") || status=1
    done
    return "$status"
}

check_rustfmt() {
    need_rustfmt || return 1
    in_workspaces cargo fmt --all --check
}

check_files() {
    need_quality || return 1
    "$QUALITY" files ${SHRINK[@]+"${SHRINK[@]}"}
}

check_numbers() {
    need_quality || return 1
    "$QUALITY" numbers ${SHRINK[@]+"${SHRINK[@]}"}
}

check_words() {
    need_quality || return 1
    "$QUALITY" words ${SHRINK[@]+"${SHRINK[@]}"}
}

# The settings of the three Python checks are in pyproject.toml
check_ruff() {
    need_ruff || return 1
    cd "$ROOT_DIR"
    local status=0
    ruff check --quiet "${PYTHON_ALL[@]}" || status=1
    ruff format --check --quiet "${PYTHON_ALL[@]}" || status=1
    return "$status"
}

check_mypy() {
    need "brew install mypy, or pipx install mypy" mypy --version || return 1
    cd "$ROOT_DIR"
    mypy "${PYTHON_CODE[@]}"
}

check_pyright() {
    need "brew install pyright, or pipx install pyright" pyright --version || return 1
    cd "$ROOT_DIR"
    pyright "${PYTHON_CODE[@]}"
}

# TypeScript only: the JavaScript for browsers is made while building
refuse_javascript() {
    local found
    found="$(repo_files | tr '\0' '\n' | grep -E '[.](js|mjs|cjs|jsx)$')" || return 0
    printf 'JavaScript in the repository, write it in TypeScript:\n%s\n' "$found"
    return 1
}

check_typescript() {
    local status=0
    cd "$ROOT_DIR"
    refuse_javascript || status=1
    need_tsc || return 1
    need "brew install node" node --version || return 1
    tsc --project "$SCRIPTS_DIR" || status=1

    # A copy beside the tsc in use, where both tsc and node look for it
    local tsc package rules="$LOG_DIR/rules/quality"
    tsc="$(command -v tsc)" || return 1
    package="$(node -p 'require("path").resolve(require("fs").realpathSync(process.argv[1]), "../..")' "$tsc")" ||
        return 1
    mkdir -p "$rules/node_modules" "$LOG_DIR/rules/$SCRIPTS_DIR" || return 1
    ln -s "$package" "$rules/node_modules/typescript" || return 1
    cp quality/typescript_rules.ts quality/tsconfig.json "$rules/" || return 1
    cp "$SCRIPTS_DIR/tsconfig.json" "$LOG_DIR/rules/$SCRIPTS_DIR/" || return 1
    tsc --project "$rules" || status=1
    node "$rules/typescript_rules.ts" "$SCRIPTS_DIR/tsconfig.json" "$rules/tsconfig.json" || status=1
    return "$status"
}

check_shellcheck() {
    need "brew install shellcheck, or apt install shellcheck" shellcheck --version || return 1
    cd "$ROOT_DIR"
    shellcheck "${SHELL_SCRIPTS[@]}"
}

check_shfmt() {
    need_shfmt || return 1
    cd "$ROOT_DIR"
    shfmt -d "${SHELL_SCRIPTS[@]}"
}

# The Kindle's shell takes less than bash, so its scripts are read by a small shell
check_syntax() {
    local small_shell=() script status=0
    if command -v dash >/dev/null 2>&1; then
        small_shell=(dash)
    elif command -v busybox >/dev/null 2>&1; then
        small_shell=(busybox ash)
    else
        echo 'missing tool: dash or busybox (install: brew install dash, or apt install dash)'
        return 1
    fi
    cd "$ROOT_DIR"
    for script in "${SHELL_SCRIPTS[@]}"; do
        case "$script" in
            kindle/launcher/* | kindle/scriptlet/* | kindle/kpm/*) "${small_shell[@]}" -n "$script" || status=1 ;;
            *) ;;
        esac
    done
    return "$status"
}

check_swiftlint() {
    need "brew install swiftlint" swiftlint version || return 1
    cd "$ROOT_DIR/macos/app"
    swiftlint lint --strict --quiet --no-cache
}

check_machete() {
    need_cargo || return 1
    need "cargo install --locked cargo-machete" cargo machete --version || return 1
    in_workspaces cargo machete
}

need_deny() {
    need_cargo || return 1
    need "brew install cargo-deny, or cargo install --locked cargo-deny" cargo deny --version
}

check_deny() {
    need_deny || return 1
    in_workspaces cargo deny --log-level error check bans licenses sources
}

# Apart from the rest, as a new advisory can fail it with no change here
check_advisories() {
    need_deny || return 1
    in_workspaces cargo deny --log-level error check advisories
}

check_clippy() {
    need_cargo || return 1
    need "rustup component add clippy" cargo clippy --version || return 1
    need_quality || return 1
    local lint flags=()
    # --force-warn also reaches what an #[allow] in the source would hide
    for lint in too_many_lines excessive_nesting too_many_arguments cognitive_complexity; do
        flags+=(--force-warn "clippy::$lint")
    done
    cd "$ROOT_DIR/kindle"
    local status=0
    cargo clippy --workspace --all-targets --message-format=json -- -D warnings "${flags[@]}" \
        2>"$LOG_DIR/clippy.stderr" |
        "$QUALITY" clippy ${SHRINK[@]+"${SHRINK[@]}"} || status=1
    # Build scripts fail here, not in the JSON
    ((status == 0)) || grep -vE '^ *(Compiling|Checking|Blocking|Finished) ' "$LOG_DIR/clippy.stderr" || true
    # After the Kindle's, so that one build runs at a time
    cd "$ROOT_DIR/macos"
    cargo clippy --quiet --workspace --all-targets -- -D warnings || status=1
    # None of the shared functions is over a size limit, so none may be
    cd "$ROOT_DIR/shared"
    cargo clippy --quiet --workspace --all-targets -- -D warnings "${flags[@]/--force-warn/--deny}" || status=1
    cd "$ROOT_DIR/quality"
    cargo clippy --quiet --all-targets -- -D warnings || status=1
    return "$status"
}

format_all() {
    { need_rustfmt && need_shfmt && need_ruff; } >&2 || exit 1
    in_workspaces cargo fmt --all
    cd "$ROOT_DIR"
    shfmt -w "${SHELL_SCRIPTS[@]}"
    ruff format --quiet "${PYTHON_ALL[@]}"
}

main() {
    parse_args "$@"
    cd "$ROOT_DIR"
    find_files
    if [[ $IS_FORMAT == true ]]; then
        format_all
        # Here, as this file may be one of those just rewritten
        exit 0
    fi
    LOG_DIR="$(mktemp -d "${TMPDIR:-/tmp}/check.XXXXXX")" || die "cannot make a temporary folder"

    build_quality

    # All at once: only clippy compiles, so the build jobs stay at four
    local check pids=() i=0 failed=()
    for check in "${SELECTED[@]}"; do
        # A subshell of its own, so that set -e holds inside the check
        (
            set -e
            "check_$check"
        ) >"$LOG_DIR/$check.log" 2>&1 &
        pids+=("$!")
    done
    for check in "${SELECTED[@]}"; do
        if wait "${pids[$i]}"; then
            printf 'ok    %s\n' "$check"
        else
            printf 'FAIL  %s\n' "$check"
            failed+=("$check")
        fi
        i=$((i + 1))
    done

    ((${#failed[@]})) || return 0
    for check in "${failed[@]}"; do
        printf '\n== %s ==\n' "$check"
        cat "$LOG_DIR/$check.log"
    done
    return 1
}

main "$@"
