#!/usr/bin/env bash
# All code-quality checks, without the tests. Docs: docs/build.md.
set -euo pipefail

readonly SCRIPT_NAME="${0##*/}"
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
readonly ROOT_DIR

# In the order they are printed
readonly CHECKS=(rustfmt files shellcheck swiftlint machete deny advisories clippy)

export CARGO_BUILD_JOBS=4
# Homebrew's rustup is not on PATH by itself, and rust-toolchain.toml needs it
if [[ -d /opt/homebrew/opt/rustup/bin ]]; then
  export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
fi

LOG_DIR=""
cleanup() { [[ -z $LOG_DIR ]] || rm -rf "$LOG_DIR"; }
trap cleanup EXIT

die() { printf '%s: %s\n' "$SCRIPT_NAME" "$*" >&2; exit 1; }
usage_error() { printf '%s: %s\nTry '\''%s --help'\''.\n' "$SCRIPT_NAME" "$1" "$SCRIPT_NAME" >&2; exit 2; }

usage() {
  cat <<EOF
Usage: $SCRIPT_NAME [options] [check...]

Checks (default: all): ${CHECKS[*]}

Options:
      --shrink   record smaller files and functions in quality/*.txt
  -h, --help     show this help
EOF
}

SELECTED=()
SHRINK=()

parse_args() {
  while (($#)); do
    case "$1" in
      --shrink) SHRINK=(--shrink) ;;
      -h | --help) usage; exit 0 ;;
      -*) usage_error "unknown option: $1" ;;
      *)
        [[ " ${CHECKS[*]} " == *" $1 "* ]] || usage_error "unknown check: $1"
        SELECTED+=("$1")
        ;;
    esac
    shift
  done
  ((${#SELECTED[@]})) || SELECTED=("${CHECKS[@]}")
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
  need_cargo || return 1
  need "rustup component add rustfmt" cargo fmt --version || return 1
  in_workspaces cargo fmt --all --check
}

check_files() {
  need_python || return 1
  python3 "$ROOT_DIR/quality/limits.py" files ${SHRINK[@]+"${SHRINK[@]}"}
}

check_shellcheck() {
  need "brew install shellcheck, or apt install shellcheck" shellcheck --version || return 1
  cd "$ROOT_DIR"
  shellcheck check.sh pre-push.sh
  cd kindle
  shellcheck launcher/kashkol.sh scriptlet/*.sh package.sh release.sh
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
  return "$status"
}

main() {
  parse_args "$@"
  LOG_DIR="$(mktemp -d "${TMPDIR:-/tmp}/check.XXXXXX")" || die "cannot make a temporary folder"

  # All at once: only clippy compiles, so the build jobs stay at four
  local check pids=() i=0 failed=()
  for check in "${SELECTED[@]}"; do
    # A subshell of its own, so that set -e holds inside the check
    (set -e; "check_$check") >"$LOG_DIR/$check.log" 2>&1 &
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
