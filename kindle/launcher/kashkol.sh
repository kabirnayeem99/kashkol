#!/bin/sh
# Starts Kashkol and puts the Kindle's own interface back however it ends.
# Follows the order of KOReader's koreader.sh. It changes nothing permanent and
# never touches the firewall.
#
#   kashkol.sh                  pause the interface, resume it on exit
#   kashkol.sh --no-framework   stop the interface, start it again on exit
#
# It is started by KUAL or by the shortcut in the library, which differ in
# environment, working folder and open files: none of those is relied on.
# The KASHKOL_* variables exist for the tests.

PATH="${PATH:-/bin}:/usr/sbin:/usr/bin:/sbin:/bin"
export PATH
# Nothing the starter left open is kept, or handed to the app.
exec 3>&- 4>&- 5>&- 6>&- 7>&- 8>&- 9>&-

RUN="${KASHKOL_RUN:-/var/tmp/kashkol-run}"
STATE="${RUN}/state"
FB="${KASHKOL_FB:-/dev/fb0}"
# Services KOReader stops to free memory, and the same in reverse.
JOBS="stored webreader kfxreader kfxview todo tmd rcm archive scanner otav3 otaupd"
JOBS_REVERSED="otaupd otav3 scanner archive rcm tmd todo kfxview kfxreader webreader stored"

# Run from a copy: /mnt/us can be pulled away by USB or an update.
if [ "$0" != "${RUN}/kashkol.sh" ]; then
    KASHKOL_HOME="$(CDPATH='' cd "$(dirname "$0")" && pwd -P)" || exit 1
    export KASHKOL_HOME
    mkdir -p "${RUN}" || exit 1
    # Replaced by renaming, so that a copy already running is not changed.
    cp -f "$0" "${RUN}/kashkol.sh.$$" || exit 1
    mv -f "${RUN}/kashkol.sh.$$" "${RUN}/kashkol.sh" || exit 1
    exec /bin/sh "${RUN}/kashkol.sh" "$@"
fi

# Not a folder on /mnt/us, which USB must be able to take away.
cd / || exit 1
LOG="${KASHKOL_HOME}/kashkol.log"
if [ -f "${LOG}" ] && [ "$(wc -c <"${LOG}")" -gt 65536 ]; then
    mv -f "${LOG}" "${LOG}.old"
fi
# What started this dies with the framework: nothing may write to its pipes.
exec </dev/null >>"${LOG}" 2>&1

log() {
    echo "$(date '+%Y-%m-%d %H:%M:%S') launcher: $*"
}

alive() {
    [ -n "$1" ] && kill -0 "$1" 2>/dev/null
}

# Runs a command for two seconds at most.
bounded() {
    "$@" &
    command_pid=$!
    { sleep 2 && kill -9 "${command_pid}"; } >/dev/null 2>&1 &
    timer_pid=$!
    wait "${command_pid}" 2>/dev/null
    command_status=$?
    kill "${timer_pid}" 2>/dev/null
    return "${command_status}"
}

# The white screen with "Opening Kashkol" and what is happening below it. It is
# only information: a failure or a hang turns messages off and nothing else.
# fbink is not asked to wait for the panel.
say() {
    [ -x "${RUN}/fbink" ] && [ -z "${MUTE:-}" ] || return 0
    height="$(cat "${RUN}/height" 2>/dev/null)"
    height="${height:-1448}"
    font="${KASHKOL_HOME}/fonts/KashkolSerif-Regular.ttf"
    if [ -f "${font}" ] &&
        bounded "${RUN}/fbink" -q -b -k &&
        bounded "${RUN}/fbink" -q -b -m \
            -t "regular=${font},px=$((height / 22)),top=$((height * 42 / 100))" "$1" &&
        bounded "${RUN}/fbink" -q -b -m \
            -t "regular=${font},px=$((height / 38)),top=$((height * 50 / 100))" "$2" &&
        bounded "${RUN}/fbink" -q -s; then
        return 0
    fi
    # fbink's own font.
    if bounded "${RUN}/fbink" -q -c -m -M "$1" &&
        bounded "${RUN}/fbink" -q -m -M -y 3 "$2"; then
        return 0
    fi
    log "messages cannot be shown"
    MUTE=yes
}

# End the process whose number is in file $1, if it still is program $2.
end_process() {
    [ -f "$1" ] || return 0
    pid="$(cat "$1")"
    if alive "${pid}" &&
        { [ ! -r "/proc/${pid}/cmdline" ] || grep -q "$2" "/proc/${pid}/cmdline"; }; then
        kill "${pid}" 2>/dev/null
        tries=0
        while alive "${pid}" && [ "${tries}" -lt 10 ]; do
            usleep 100000
            tries=$((tries + 1))
        done
        kill -9 "${pid}" 2>/dev/null
    fi
    rm -f "$1"
}

# Undo, in reverse order, whatever is marked as done. Safe to run again.
restore() {
    end_process "${RUN}/app.pid" kashkol
    end_process "${RUN}/power.pid" lipc-wait-event
    if [ -e "${STATE}/volumd" ]; then
        log "resuming volumd"
        killall -CONT volumd
        rm -f "${STATE}/volumd"
    fi
    for job in ${JOBS_REVERSED}; do
        if [ -e "${STATE}/job-${job}" ]; then
            log "starting ${job}"
            start "${job}"
            rm -f "${STATE}/job-${job}"
        fi
    done
    # Restoring comes first: the message only once the services are back.
    if [ -e "${STATE}/framework" ]; then
        say "Closing Kashkol" "Starting the Kindle interface (up to a minute)"
    elif [ -e "${STATE}/awesome" ]; then
        say "Closing Kashkol" ""
    fi
    if [ -e "${STATE}/blanket" ]; then
        log "loading the screensaver module"
        lipc-set-prop com.lab126.blanket load screensaver
        rm -f "${STATE}/blanket"
    fi
    if [ -e "${STATE}/framework" ]; then
        log "starting the framework"
        (cd / && start lab126_gui)
        rm -f "${STATE}/framework"
    fi
    if [ -e "${STATE}/awesome" ]; then
        log "resuming awesome"
        killall -CONT awesome
        rm -f "${STATE}/awesome"
    fi
    if [ -e "${STATE}/pillow" ]; then
        log "enabling pillow"
        [ -s "${RUN}/fb.dump" ] && cat "${RUN}/fb.dump" >"${FB}"
        lipc-set-prop com.lab126.pillow disableEnablePillow enable
        lipc-set-prop com.lab126.appmgrd start app://com.lab126.booklet.home
        rm -f "${STATE}/pillow"
    fi
}

clean_up() {
    rm -f "${RUN}/fb.dump" "${RUN}/app.pid" "${RUN}/power.pid" \
        "${RUN}/kashkol" "${RUN}/fbink" "${RUN}/height"
    rm -rf "${STATE}" "${RUN}/lock"
}

# A detached copy of this script. It kills an app that runs too long, and
# restores if the launcher itself is killed or stuck.
guard() {
    trap '' HUP INT TERM
    launcher="$1"
    limit="${KASHKOL_WATCHDOG:-660}"
    echo "$$" >"${RUN}/lock/guard"
    ran=0
    total=0
    while alive "${launcher}" && [ "$(cat "${RUN}/lock/pid" 2>/dev/null)" = "${launcher}" ]; do
        sleep 1
        total=$((total + 1))
        app="$(cat "${RUN}/app.pid" 2>/dev/null)"
        if alive "${app}"; then
            ran=$((ran + 1))
            if [ "${ran}" -ge "${limit}" ]; then
                log "watchdog: killing the app after ${ran} s"
                kill -9 "${app}"
                ran=0
            fi
        fi
        if [ "${total}" -ge $((limit + 60)) ]; then
            log "watchdog: the launcher is stuck"
            kill -9 "${launcher}"
        fi
    done
    # After a normal end the lock is gone.
    [ "$(cat "${RUN}/lock/pid" 2>/dev/null)" = "${launcher}" ] || exit 0
    log "guard: the launcher was killed, restoring"
    restore
    clean_up
    exit 0
}

if [ "${1:-}" = "--guard" ]; then
    guard "$2"
fi

FBINK_SOURCE="${KASHKOL_FBINK:-/mnt/us/koreader/fbink}"

message() {
    log "$1"
    # KUAL or the library is still redrawing: a message shown at once would be painted over.
    usleep 1500000
    if [ -x "${FBINK_SOURCE}" ]; then
        "${FBINK_SOURCE}" -q -m -y -6 "$1"
    else
        eips 2 36 "$1"
    fi
}

MODE="normal"
if [ "${1:-}" = "--no-framework" ]; then
    MODE="no framework"
fi
read -r uptime _ <"${KASHKOL_UPTIME:-/proc/uptime}" 2>/dev/null &&
    KASHKOL_T0="${uptime%.*}${uptime#*.}" && export KASHKOL_T0

# One copy at a time.
if ! mkdir "${RUN}/lock" 2>/dev/null; then
    owner="$(cat "${RUN}/lock/pid" 2>/dev/null)"
    if [ -z "${owner}" ]; then
        usleep 500000
        owner="$(cat "${RUN}/lock/pid" 2>/dev/null)"
    fi
    if alive "${owner}" || alive "$(cat "${RUN}/lock/guard" 2>/dev/null)"; then
        message "Kashkol is already running."
        exit 1
    fi
    log "the last run did not finish, restoring first"
    restore
    clean_up
    mkdir "${RUN}/lock" || exit 1
fi
echo "$$" >"${RUN}/lock/pid"

refuse() {
    message "$1"
    clean_up
    exit 1
}

# Who started this is worth knowing: KUAL and the library differ.
log "starting, ${MODE} mode, parent $(tr '\0' ' ' <"/proc/${PPID}/cmdline" 2>/dev/null)"
if pidof reader.lua >/dev/null 2>&1; then
    refuse "KOReader is running. Close it first."
fi
if pidof kashkol >/dev/null 2>&1; then
    refuse "Kashkol is already running."
fi
if [ -f "${KASHKOL_PASSCODE:-/var/local/system/userpasswdenabled}" ]; then
    refuse "Turn off the passcode to use Kashkol."
fi
# Everything must be able to run before anything is paused.
if ! { cp -f "${FBINK_SOURCE}" "${RUN}/fbink" && chmod 755 "${RUN}/fbink"; }; then
    refuse "KOReader's fbink is missing."
fi
if ! { cp -f "${KASHKOL_HOME}/bin/kashkol" "${RUN}/kashkol" &&
    chmod 755 "${RUN}/kashkol" && "${RUN}/kashkol" --version >/dev/null; }; then
    refuse "Kashkol's program cannot run."
fi
# A screen it does not understand is left exactly as it is.
if ! "${RUN}/kashkol" --check-screen "${RUN}/fbink"; then
    log "this screen is not supported, nothing was changed"
    clean_up
    exit 1
fi
mkdir -p "${STATE}" || refuse "Cannot write to /var/tmp."

finish() {
    code="$1"
    # Nothing may interrupt the restoring.
    trap '' INT TERM
    trap - EXIT
    restore
    clean_up
    log "done, status ${code}, $(memory)"
    exit "${code}"
}

memory() {
    awk '/^(MemFree|MemAvailable):/ { printf "%s %d kB ", $1, $2 }' \
        "${KASHKOL_MEMINFO:-/proc/meminfo}" 2>/dev/null
}

trap '' HUP
trap 'finish $?' EXIT
trap 'log "interrupted"; finish 130' INT
trap 'log "terminated"; finish 143' TERM

if command -v setsid >/dev/null 2>&1; then
    setsid /bin/sh "${RUN}/kashkol.sh" --guard "$$" &
else
    /bin/sh "${RUN}/kashkol.sh" --guard "$$" &
fi

# The starter may run programs with a lowered priority.
if [ "$(nice)" = "5" ]; then
    renice -n -5 $$
fi
usleep 250000
log "memory before: $(memory)"

if bounded "${RUN}/fbink" -e >"${RUN}/height"; then
    sed -n 's/.*screenHeight=\([0-9]*\).*/\1/p' "${RUN}/height" >"${RUN}/height.new"
    mv -f "${RUN}/height.new" "${RUN}/height"
fi

# Each mark is made before the change it stands for.
AWESOME_FLAG=""
if [ "${MODE}" = "normal" ]; then
    cat "${FB}" >"${RUN}/fb.dump"
    say "Opening Kashkol" ""
    log "disabling pillow"
    : >"${STATE}/pillow"
    lipc-set-prop com.lab126.pillow disableEnablePillow disable
    log "pausing awesome"
    : >"${STATE}/awesome"
    killall -STOP awesome
    AWESOME_FLAG="--awesome-stopped"
    say "Opening Kashkol" "Pausing Kindle services"
    for job in ${JOBS}; do
        if status "${job}" 2>/dev/null | grep -q 'start/running'; then
            log "stopping ${job}"
            : >"${STATE}/job-${job}"
            stop "${job}"
        fi
    done
elif status lab126_gui 2>/dev/null | grep -q 'start/running'; then
    say "Opening Kashkol" "Closing the Kindle interface (takes a few seconds)"
    log "stopping the framework"
    : >"${STATE}/framework"
    # Stopping it sends SIGTERM to what KUAL started, which includes this script.
    trap '' TERM
    stop lab126_gui
    usleep 1250000
    trap 'log "terminated"; finish 143' TERM
    # As KOReader does, so that the splash is not drawn over the app. KOReader
    # publishes frameworkStarted itself, which a script cannot: it is only set.
    lipc-set-prop com.lab126.kaf frameworkStarted 1 ||
        log "frameworkStarted could not be set"
    log "unloading the splash and screensaver modules"
    : >"${STATE}/blanket"
    lipc-set-prop com.lab126.blanket unload splash
    lipc-set-prop com.lab126.blanket unload screensaver
fi
if [ -e "${KASHKOL_UPSTART:-/etc/upstart}/volumd.conf" ]; then
    log "pausing volumd"
    : >"${STATE}/volumd"
    killall -STOP volumd
fi
log "memory after stopping: $(memory)"
say "Opening Kashkol" "Reading your books"

# AWESOME_FLAG is one word or nothing.
# shellcheck disable=SC2086
"${RUN}/kashkol" \
    --books "${KASHKOL_BOOKS:-/mnt/us/books}" \
    --fonts "${KASHKOL_HOME}/fonts" \
    --cache "${KASHKOL_HOME}/cache" \
    --layout "${KASHKOL_HOME}/layout" \
    --log "${LOG}" \
    --fbink "${RUN}/fbink" \
    --power-pid "${RUN}/power.pid" \
    --mode "${MODE}" ${AWESOME_FLAG} &
app=$!
echo "${app}" >"${RUN}/app.pid"
wait "${app}"
result=$?
log "the app ended with status ${result}"
if [ "${result}" -ne 0 ]; then
    restore
    message "Kashkol stopped with an error."
fi
finish "${result}"
