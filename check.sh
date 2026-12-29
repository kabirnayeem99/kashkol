#!/usr/bin/env bash
# All code-quality checks, without the tests. Docs: docs/build.md.
set -euo pipefail

readonly SCRIPT_NAME="${0##*/}"
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
readonly ROOT_DIR

# In the order they are printed
readonly CHECKS=(rustfmt files numbers words ruff mypy pyright typescript shellcheck shfmt syntax swiftlint
    machete deny advisories clippy)

# The web library's browser scripts and the JavaScript made from them
readonly SCRIPTS_DIR=macos/crates/web/scripts
readonly ASSETS_DIR=macos/crates/web/src/assets
# What that JavaScript was made with. Another version may write it differently
readonly TSC_VERSION=5.9.3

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
      --format   format all Rust, shell and Python code and write the JavaScript
                 made from TypeScript anew, check nothing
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
need_python() { need "xcode-select --install, or apt install python3" python3 --version; }
need_rustfmt() {
    need_cargo || return 1
    need "rustup component add rustfmt" cargo fmt --version
}
need_ruff() { need "brew install ruff, or pipx install ruff" ruff --version; }
need_shfmt() { need "brew install shfmt, or apt install shfmt" shfmt --version; }
need_tsc() { need "brew install typescript" tsc --version; }

# Runs a command in both workspaces and fails if either does
in_workspaces() {
    local status=0 workspace
    for workspace in kindle macos; do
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
    need_python || return 1
    python3 "$ROOT_DIR/quality/limits.py" files ${SHRINK[@]+"${SHRINK[@]}"}
}

check_numbers() {
    need_python || return 1
    python3 "$ROOT_DIR/quality/limits.py" numbers ${SHRINK[@]+"${SHRINK[@]}"}
}

check_words() {
    need_python || return 1
    python3 "$ROOT_DIR/quality/words.py" ${SHRINK[@]+"${SHRINK[@]}"}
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

# Says so if tsc is not the version the JavaScript was made with
note_tsc_version() {
    local version
    version="$(tsc --version)" || return 1
    [[ $version == "Version $TSC_VERSION" ]] ||
        printf 'note: the JavaScript was made with TypeScript %s, this is %s. If only that differs, run ./check.sh --format and set TSC_VERSION in check.sh.\n' \
            "$TSC_VERSION" "${version#Version }"
}

# Writes into the folder $1 the JavaScript made from the TypeScript
compile_scripts() {
    local folder="$1" script name
    tsc --project "$ROOT_DIR/$SCRIPTS_DIR" --outDir "$folder" || return 1
    for script in "$ROOT_DIR/$SCRIPTS_DIR"/*.ts; do
        name="${script##*/}"
        {
            printf '// Made from scripts/%s. Do not edit: change that file and run ./check.sh --format\n' "$name"
            cat "$folder/${name%.ts}.js"
        } >"$folder/made" || return 1
        mv "$folder/made" "$folder/${name%.ts}.js" || return 1
    done
}

check_typescript() {
    need_tsc || return 1
    need "brew install node" node --version || return 1
    local made="$LOG_DIR/typescript" file name status=0
    if ! compile_scripts "$made"; then
        note_tsc_version
        return 1
    fi
    for file in "$made"/*.js; do
        name="${file##*/}"
        cmp -s "$file" "$ROOT_DIR/$ASSETS_DIR/$name" && continue
        printf '%s/%s is not what its TypeScript gives: run ./check.sh --format\n' "$ASSETS_DIR" "$name"
        status=1
    done
    for file in "$ROOT_DIR/$ASSETS_DIR"/*.js; do
        [[ -f $made/${file##*/} ]] && continue
        printf '%s/%s has no TypeScript in %s\n' "$ASSETS_DIR" "${file##*/}" "$SCRIPTS_DIR"
        status=1
    done
    ((status == 0)) || note_tsc_version
    cd "$ROOT_DIR"
    local tsc
    tsc="$(command -v tsc)" || return 1
    node quality/typescript_rules.js "$tsc" "$SCRIPTS_DIR" || status=1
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
    need_python || return 1
    local lint flags=()
    # --force-warn also reaches what an #[allow] in the source would hide
    for lint in too_many_lines excessive_nesting too_many_arguments cognitive_complexity; do
        flags+=(--force-warn "clippy::$lint")
    done
    cd "$ROOT_DIR/kindle"
    local status=0
    cargo clippy --workspace --all-targets --message-format=json -- -D warnings "${flags[@]}" \
        2>"$LOG_DIR/clippy.stderr" |
        python3 "$ROOT_DIR/quality/limits.py" clippy ${SHRINK[@]+"${SHRINK[@]}"} || status=1
    # Build scripts fail here, not in the JSON
    ((status == 0)) || grep -vE '^ *(Compiling|Checking|Blocking|Finished) ' "$LOG_DIR/clippy.stderr" || true
    # After the Kindle's, so that one build runs at a time
    cd "$ROOT_DIR/macos"
    cargo clippy --quiet --workspace --all-targets -- -D warnings || status=1
    return "$status"
}

write_scripts() {
    if ! command -v tsc >/dev/null 2>&1; then
        echo 'no tsc: the JavaScript is not written anew (install: brew install typescript)' >&2
        return 0
    fi
    LOG_DIR="$(mktemp -d "${TMPDIR:-/tmp}/check.XXXXXX")" || die "cannot make a temporary folder"
    compile_scripts "$LOG_DIR" || die "the TypeScript does not compile"
    cp "$LOG_DIR"/*.js "$ROOT_DIR/$ASSETS_DIR/"
    note_tsc_version >&2
}

format_all() {
    { need_rustfmt && need_shfmt && need_ruff; } >&2 || exit 1
    in_workspaces cargo fmt --all
    write_scripts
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
