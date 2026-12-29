#!/usr/bin/env bash
# Git's pre-push hook: check.sh and every test, or no push. Docs: docs/build.md.
set -euo pipefail

readonly SCRIPT_NAME="${0##*/}"
ROOT_DIR="$(git rev-parse --show-toplevel)"
readonly ROOT_DIR
cd "$ROOT_DIR"
PASSED="$(git rev-parse --path-format=absolute --git-common-dir)/kashkol-passed"
readonly PASSED

export CARGO_BUILD_JOBS=4
# No __pycache__ in the repository
export PYTHONDONTWRITEBYTECODE=1
if [[ -d /opt/homebrew/opt/rustup/bin ]]; then
    export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
fi

LOG_DIR=""
cleanup() { [[ -z $LOG_DIR ]] || rm -rf "$LOG_DIR"; }
trap cleanup EXIT

die() {
    printf '%s: %s\n' "$SCRIPT_NAME" "$*" >&2
    exit 1
}

# A Python's version, in a form that sorts
version_of() { "$1" -c 'import sys; print("%03d%03d" % sys.version_info[:2])' 2>/dev/null; }

NAMES=()
PIDS=()
# Runs a command in a folder of the repository, beside the others
start() {
    local name="$1" folder="$2"
    shift 2
    (cd "$folder" && "$@") >"$LOG_DIR/$name.log" 2>&1 &
    NAMES+=("$name")
    PIDS+=("$!")
}

run_all() {
    local i failed=()
    # Fast, and most likely to fail
    ./check.sh || return 1
    [[ -d kindle/crates/mupdf/source ]] || kindle/crates/mupdf/fetch.sh || return 1
    # Builds in one workspace wait for each other, so three compile at most
    local kindle=(cargo test --locked --no-fail-fast)
    start kindle-app kindle "${kindle[@]}" -p kashkol
    start kindle-ui kindle "${kindle[@]}" -p ui
    start kindle-rest kindle "${kindle[@]}" --workspace --exclude kashkol --exclude ui
    start installer kindle/tests python3 -m unittest discover
    start quality quality cargo test --locked --no-fail-fast
    # docs/install.md promises Python 3.9: also the system's own, if it is older
    local system current
    current="$(version_of python3)" || return 1
    if system="$(version_of /usr/bin/python3)" && [[ $system < $current ]]; then
        start installer-system kindle/tests /usr/bin/python3 -m unittest discover
    fi
    start mac macos cargo test --locked --no-fail-fast --workspace
    start shared shared cargo test --locked --no-fail-fast --workspace
    for i in "${!PIDS[@]}"; do
        if wait "${PIDS[$i]}"; then
            printf 'ok    %s\n' "${NAMES[$i]}"
        else
            printf 'FAIL  %s\n' "${NAMES[$i]}"
            failed+=("${NAMES[$i]}")
        fi
    done
    ((${#failed[@]})) || return 0
    for i in "${failed[@]}"; do
        printf '\n== %s ==\n' "$i"
        grep -E '^error|^test .*FAILED|panicked at|^(FAIL|ERROR):' "$LOG_DIR/$i.log" || tail -n 30 "$LOG_DIR/$i.log"
    done
    return 1
}

# Stops the push also if git cannot say
require_clean() {
    local changes
    changes="$(git status --porcelain)" || die "git status failed, not pushed"
    [[ -z $changes ]] || die "$1"
}

main() {
    local sha tree head git_variables
    LOG_DIR="$(mktemp -d "${TMPDIR:-/tmp}/pre-push.XXXXXX")" || die "cannot make a temporary folder"
    # Git tells what is pushed: local name and commit, remote name and commit
    while read -r _ sha _; do
        # All zeros: a branch is deleted
        [[ $sha =~ [^0] ]] || continue
        tree="$(git rev-parse "$sha^{tree}")"
        if [[ -f $PASSED && "$(<"$PASSED")" == "$tree" ]]; then
            printf 'checked before: %s\n' "${sha:0:7}"
            continue
        fi
        # What is tested is what lies in the folder
        head="$(git rev-parse 'HEAD^{tree}')"
        [[ $tree == "$head" ]] || die "check out ${sha:0:7} to push it"
        require_clean "commit or put away the open changes first"
        # Git's own variables would mislead the tests
        git_variables="$(git rev-parse --local-env-vars)"
        # One name a word
        # shellcheck disable=SC2086
        (unset $git_variables && run_all) || die "not pushed"
        require_clean "the tests changed files, not pushed"
        printf '%s\n' "$tree" >"$PASSED"
    done
}

main "$@"
