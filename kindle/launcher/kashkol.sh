#!/bin/sh
# Starts Kashkol and puts the Kindle's own interface back however it ends. It
# changes nothing permanent. Of the firewall it only ever takes out the two
# rules for Kashkol's SSH port.
#
#   kashkol.sh                  pause the interface, resume it on exit
#   kashkol.sh --no-framework   stop the interface, start it again on exit
#
# It is started by KUAL or by the shortcut in the library, which differ in
# environment, working folder and open files: none of those is relied on.
# The KASHKOL_* variables exist for the tests.

# No "set -e" or "set -u": after a command that failed or a variable that is
# unset, the rest must still run and give the Kindle its interface back.
# So the status that "$(...)" hides changes nothing either:
# shellcheck disable=SC2312

PATH="${PATH:-/bin}:/usr/sbin:/usr/bin:/sbin:/bin"
export PATH
# Nothing the starter left open is kept, or handed to the app.
exec 3>&- 4>&- 5>&- 6>&- 7>&- 8>&- 9>&-

RUN="${KASHKOL_RUN:-/var/tmp/kashkol-run}"
STATE="${RUN}/state"
FB="${KASHKOL_FB:-/dev/fb0}"
# Services that are stopped to free memory, and the same in reverse.
JOBS="stored webreader kfxreader kfxview todo tmd rcm archive scanner otav3 otaupd"
JOBS_REVERSED="otaupd otav3 scanner archive rcm tmd todo kfxview kfxreader webreader stored"
# More of Amazon's services that reading does not need: usage counts, sync,
# audio, crash dumps. They go once the first screen is shown, so the start does
# not wait. Never add juno-acs-helper, whose start switches usage logging on;
# contentpackd, whose fonts laid out books depend on; or anything of powerd,
# appmgrd, lipcd, dbus, Wi-Fi, Bluetooth, volumd, blanket and X.
LATE_JOBS="fastmetrics minerva_service minervad playermgr playermgr_limit phd progressivedownloads whisperstore acedropboxd battstressd ttsorchestrator stackdumpd perfd"
# Seconds the first screen is waited for before they are stopped anyway.
FIRST_SCREEN_WAIT=30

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

# The start and closing screen: Kashkol's drawing, and at the bottom what is happening
# ($1), a second line ($2) and a bar ($3 thousandths). It is only information: a
# failure or a hang turns messages off and nothing else. The first call draws
# the whole screen, later ones only the bottom. fbink is not asked to wait for
# the display.
# ${night} is one word or nothing, so it stays unquoted here and in draw_screen.
# shellcheck disable=SC2248
say() {
    [ -x "${RUN}/fbink" ] && [ -z "${MUTE:-}" ] || return 0
    height="$(cat "${RUN}/height" 2>/dev/null)"
    height="${height:-1448}"
    width="$(cat "${RUN}/width" 2>/dev/null)"
    width="${width:-1072}"
    font="${KASHKOL_HOME}/fonts/Mutala-Regular.ttf"
    # White on black when the app's night mode is on.
    night=""
    if grep -q 'night_mode[^a-z]*true' "${KASHKOL_HOME}/settings" 2>/dev/null; then
        night="-h"
    fi
    if [ -f "${font}" ] && draw_screen "$1" "$2" "$3"; then
        DRAWN=yes
        return 0
    fi
    # fbink's own font.
    if bounded "${RUN}/fbink" -q ${night} -c -m -M "Kashkol" &&
        bounded "${RUN}/fbink" -q ${night} -m -M -y 3 "$1"; then
        DRAWN=""
        return 0
    fi
    log "messages cannot be shown"
    MUTE=yes
}

# As say, with Kashkol's font. Figures are for a screen 1448 high.
# shellcheck disable=SC2248
draw_screen() {
    px=$((height * 32 / 1448))
    top=$((height * 1332 / 1448))
    bottom="top=${top},left=0,width=${width},height=$((height - top))"
    tall=$((height * 8 / 1448))
    bar="top=$((height - tall)),left=0,height=${tall}"
    if [ -z "${DRAWN:-}" ]; then
        bounded "${RUN}/fbink" -q ${night} -b -k || return 1
        # fbink here shows no pictures: the app writes the drawing itself.
        # Without it, the name.
        bounded "${RUN}/kashkol" --logo "${RUN}/fbink" "${FB}" "${KASHKOL_HOME}/fonts" \
            ${night:+--night} ||
            bounded "${RUN}/fbink" -q ${night} -b -m \
                -t "regular=${font},px=$((height / 22)),top=$((height * 42 / 100))" "Kashkol" ||
            return 1
    else
        bounded "${RUN}/fbink" -q ${night} -b -k "${bottom}" || return 1
    fi
    bounded "${RUN}/fbink" -q ${night} -b -m -t "regular=${font},px=${px},top=${top}" "$1" || return 1
    if [ -n "$2" ]; then
        bounded "${RUN}/fbink" -q ${night} -b -m -C GRAY5 \
            -t "regular=${font},px=${px},top=$((height * 1376 / 1448))" "$2" || return 1
    fi
    bounded "${RUN}/fbink" -q ${night} -b -B GRAYC -k "${bar},width=${width}" &&
        bounded "${RUN}/fbink" -q ${night} -b -B BLACK -k "${bar},width=$((width * $3 / 1000))" ||
        return 1
    if [ -z "${DRAWN:-}" ]; then
        bounded "${RUN}/fbink" -q ${night} -s
    else
        bounded "${RUN}/fbink" -q ${night} -s "${bottom}"
    fi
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

# The numbers of the SSH server the app runs from ${RUN}/ssh, of its sessions
# and of all that they started. One that KOReader runs is not among them.
ssh_processes() {
    proc="${KASHKOL_PROC:-/proc}"
    found=""
    for file in "${proc}"/[0-9]*/cmdline; do
        words="$(tr '\0' ' ' 2>/dev/null <"${file}")"
        case "${words}" in
            *"${RUN}/ssh/dropbear "*" -P ${RUN}/ssh/dropbear.pid "*)
                pid="${file%/cmdline}"
                found="${found} ${pid##*/}"
                ;;
            *) ;;
        esac
    done
    added="${found}"
    while [ -n "${added}" ]; do
        added=""
        for file in "${proc}"/[0-9]*/stat; do
            read -r stat 2>/dev/null <"${file}" || continue
            pid="${file%/stat}"
            pid="${pid##*/}"
            # After the name in brackets: the state, then the parent.
            parent="${stat##*) }"
            parent="${parent#* }"
            parent="${parent%% *}"
            case " ${found} " in
                *" ${pid} "*) ;;
                *" ${parent} "*)
                    found="${found} ${pid}"
                    added=yes
                    ;;
                *) ;;
            esac
        done
    done
    echo "${found}"
}

# Takes out the rules the app noted when it opened the SSH port.
close_ssh_port() {
    [ -f "${RUN}/ssh/rule" ] || return 0
    port="$(cat "${RUN}/ssh/rule")"
    case "${port}" in
        "" | *[!0-9]*) ;;
        *)
            # A rule may be in more than once.
            for _ in 1 2 3 4 5 6 7 8; do
                bounded iptables -D INPUT -i wlan0 -p tcp --dport "${port}" \
                    -m conntrack --ctstate NEW,ESTABLISHED -j ACCEPT 2>/dev/null || break
            done
            for _ in 1 2 3 4 5 6 7 8; do
                bounded iptables -D OUTPUT -o wlan0 -p tcp --sport "${port}" \
                    -m conntrack --ctstate ESTABLISHED -j ACCEPT 2>/dev/null || break
            done
            ;;
    esac
    rm -f "${RUN}/ssh/rule"
}

# Ends Kashkol's SSH server and closes its port, unless the setting keeps it on
# after the app.
end_ssh() {
    [ -d "${RUN}/ssh" ] || return 0
    servers="$(ssh_processes)"
    if [ -n "${servers}" ]; then
        if grep -q '^ssh\.off_on_close *= *false' "${KASHKOL_HOME}/settings" 2>/dev/null; then
            return 0
        fi
        log "ending the SSH server"
        # One word for each process.
        # shellcheck disable=SC2086
        kill ${servers} 2>/dev/null
        tries=0
        # shellcheck disable=SC2086
        while kill -0 ${servers} 2>/dev/null && [ "${tries}" -lt 10 ]; do
            usleep 100000
            tries=$((tries + 1))
        done
        # shellcheck disable=SC2086
        kill -9 ${servers} 2>/dev/null
    fi
    close_ssh_port
    rm -f "${RUN}/ssh/dropbear.pid"
}

start_framework() {
    (cd / && start lab126_gui) ||
        status lab126_gui 2>/dev/null | grep -q 'start/running'
}

# With the framework stopped, the Kindle does not go to sleep unless someone
# holds the name com.lab126.kaf and answers that the framework has started. A
# script cannot, so a few lines run by the luajit of the folder koreader, with
# the Kindle's own liblipclua, hold it as long as the launcher lives. $1 is
# the folder koreader.
hold_framework_name() {
    cat >"${RUN}/kaf.lua" <<'END'
package.cpath = "/usr/lib/lua/?.so;" .. package.cpath
local ffi = require("ffi")
ffi.cdef("int kill(int, int); unsigned int sleep(unsigned int);")
local launcher, ready = tonumber(arg[1]), arg[2]
local handle = assert(require("liblipclua").init("com.lab126.kaf"))
local started = handle:register_int_property("frameworkStarted", "r")
started.value = 1
assert(io.open(ready, "w")):close()
while ffi.C.kill(launcher, 0) == 0 do
    ffi.C.sleep(5)
end
handle:close()
END
    rm -f "${RUN}/kaf.ready"
    [ -x "$1/luajit" ] || return 1
    "$1/luajit" "${RUN}/kaf.lua" "$$" "${RUN}/kaf.ready" &
    holder=$!
    echo "${holder}" >"${RUN}/kaf.pid"
    tries=0
    while [ ! -e "${RUN}/kaf.ready" ]; do
        if ! alive "${holder}" || [ "${tries}" -ge 100 ]; then
            end_process "${RUN}/kaf.pid" luajit
            return 1
        fi
        usleep 100000
        tries=$((tries + 1))
    done
}

# Wi-Fi that Kashkol switched off as it found no network, and that was on
# when Kashkol started, is on again. The app leaves a note for this.
wifi_back() {
    note="${KASHKOL_HOME}/data/wifi-off"
    [ -e "${note}" ] || return 0
    log "switching Wi-Fi on again"
    bounded lipc-set-prop com.lab126.cmd wirelessEnable 1 &&
        bounded lipc-set-prop com.lab126.wifid enable 1 &&
        rm -f "${note}"
}

BACKLIGHT="${KASHKOL_BACKLIGHT:-/sys/class/backlight/bl/brightness}"

# The light the app put out on the way to sleep, if it ended with it still
# out. The note holds what the kernel's file held.
light_back() {
    note="${KASHKOL_HOME}/data/light-out"
    [ -e "${note}" ] || return 0
    level="$(cat "${note}")"
    case "${level}" in
        "" | *[!0-9]*) ;;
        *)
            if [ "$(cat "${BACKLIGHT}" 2>/dev/null)" = 0 ]; then
                log "switching the light on again"
                echo "${level}" >"${BACKLIGHT}"
            fi
            ;;
    esac
    rm -f "${note}"
}

# The Voyage's page sensors answer only while these are on, and outside the
# Kindle's own reader some are off.
PAGE_KEYS="fsrkeypadEnable fsrkeypadPrevEnable fsrkeypadNextEnable"

# Only a Kindle with the sensors is asked. Each setting that is off is noted,
# then switched on.
page_keys_on() {
    grep -q fsr_keypad "${KASHKOL_PROC:-/proc}/bus/input/devices" 2>/dev/null || return 0
    for key in ${PAGE_KEYS}; do
        [ "$(bounded lipc-get-prop com.lab126.deviced "${key}" 2>/dev/null)" = 0 ] || continue
        log "switching on ${key}"
        : >"${STATE}/${key}"
        bounded lipc-set-prop -i com.lab126.deviced "${key}" 1
    done
}

page_keys_back() {
    for key in ${PAGE_KEYS}; do
        if [ -e "${STATE}/${key}" ]; then
            log "switching off ${key} again"
            bounded lipc-set-prop -i com.lab126.deviced "${key}" 0
            rm -f "${STATE}/${key}"
        fi
    done
}

# The automatic light of a Kindle with a sensor would change the light that
# Kashkol sets. The Kindle keeps this setting over a restart, so the note is
# kept over one too.
AUTO_LIGHT_NOTE="${KASHKOL_HOME}/data/auto-light-off"

auto_light_off() {
    [ "$(bounded lipc-get-prop com.lab126.powerd flAuto 2>/dev/null)" = 1 ] || return 0
    log "switching the automatic light off"
    mkdir -p "${AUTO_LIGHT_NOTE%/*}" && : >"${AUTO_LIGHT_NOTE}" || return 0
    bounded lipc-set-prop -i com.lab126.powerd flAuto 0
}

auto_light_back() {
    [ -e "${AUTO_LIGHT_NOTE}" ] || return 0
    log "switching the automatic light on again"
    bounded lipc-set-prop -i com.lab126.powerd flAuto 1
    rm -f "${AUTO_LIGHT_NOTE}"
}

is_running_job() {
    status "$1" 2>/dev/null | grep -q 'start/running'
}

# Each mark is made before the change it stands for.
stop_job() {
    log "stopping $1"
    : >"${STATE}/job-$1"
    stop "$1"
}

start_stopped_jobs() {
    for job in "$@"; do
        if [ -e "${STATE}/job-${job}" ]; then
            log "starting ${job}"
            start "${job}"
            rm -f "${STATE}/job-${job}"
        fi
    done
}

# Runs beside the app. The file "busy" says "starting" until the app has shown
# its first screen.
stop_late_jobs() {
    trap - EXIT INT TERM
    waited=0
    while [ "$(cat "${RUN}/busy" 2>/dev/null)" = "starting" ] &&
        [ "${waited}" -lt "${FIRST_SCREEN_WAIT}" ]; do
        sleep 1
        waited=$((waited + 1))
    done
    for job in ${LATE_JOBS}; do
        if is_running_job "${job}"; then
            stop_job "${job}"
        fi
    done
    log "memory with the late services stopped: $(memory)"
}

# Undo, in reverse order, whatever is marked as done. Safe to run again.
restore() {
    # First, so that nothing is stopped after it was started again.
    end_process "${RUN}/stopper.pid" kashkol
    end_process "${RUN}/app.pid" kashkol
    end_ssh
    end_process "${RUN}/power.pid" lipc-wait-event
    # Before the framework is started again: it takes the same name.
    end_process "${RUN}/kaf.pid" luajit
    page_keys_back
    auto_light_back
    if [ -e "${STATE}/volumd" ]; then
        log "resuming volumd"
        killall -CONT volumd
        rm -f "${STATE}/volumd"
    fi
    # Lists of words, so unquoted.
    # shellcheck disable=SC2086
    start_stopped_jobs ${LATE_JOBS} ${JOBS_REVERSED}
    # Restoring comes first: the message only once the services are back.
    if [ -e "${STATE}/framework" ]; then
        say "Starting the Kindle interface" "This can take up to a minute" 500
    elif [ -e "${STATE}/awesome" ]; then
        say "Starting the Kindle interface" "" 500
    fi
    if [ -e "${STATE}/blanket" ]; then
        log "loading the screensaver module"
        lipc-set-prop com.lab126.blanket load screensaver
        rm -f "${STATE}/blanket"
    fi
    # The mark stays until the start has succeeded, for the guard or the next
    # run to try again.
    if [ -e "${STATE}/framework" ]; then
        log "starting the framework"
        if start_framework || { usleep 2000000 && start_framework; }; then
            rm -f "${STATE}/framework"
        else
            log "the framework did not start"
        fi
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
    wifi_back
    light_back
}

clean_up() {
    rm -f "${RUN}/fb.dump" "${RUN}/stopper.pid" "${RUN}/app.pid" "${RUN}/power.pid" "${RUN}/busy" \
        "${RUN}/kashkol" "${RUN}/fbink" "${RUN}/height" "${RUN}/width" \
        "${RUN}/kaf.lua" "${RUN}/kaf.ready" "${RUN}/kaf.pid" "${RUN}/blanket"
    # With the framework still to be started, the next run must find this out.
    [ -e "${STATE}/framework" ] || rm -rf "${STATE}" "${RUN}/lock"
}

# A detached copy of this script. It restores if the launcher is killed, and
# acts on what hangs: the app, which says in the file "busy" what it is working
# on, or the launcher before and after the app. Time spent reading does not
# count, however long.
guard() {
    trap '' HUP INT TERM
    launcher="$1"
    limit="${KASHKOL_WATCHDOG:-180}"
    launcher_limit="${KASHKOL_LAUNCHER_WATCHDOG:-240}"
    echo "$$" >"${RUN}/lock/guard"
    last=""
    same=0
    outside=0
    while alive "${launcher}" && [ "$(cat "${RUN}/lock/pid" 2>/dev/null)" = "${launcher}" ]; do
        sleep 1
        app="$(cat "${RUN}/app.pid" 2>/dev/null)"
        if alive "${app}"; then
            outside=0
            # Empty while the app waits for a touch, and new with each piece
            # of work.
            mark=""
            read -r mark 2>/dev/null <"${RUN}/busy"
            if [ -n "${mark}" ] && [ "${mark}" = "${last}" ]; then
                same=$((same + 1))
            else
                same=0
            fi
            last="${mark}"
            if [ "${same}" -ge "${limit}" ]; then
                log "watchdog: the app has hung for ${same} s, killing it"
                kill -9 "${app}"
                same=0
            fi
        else
            outside=$((outside + 1))
            if [ "${outside}" -ge "${launcher_limit}" ]; then
                log "watchdog: the launcher is stuck"
                kill -9 "${launcher}"
            fi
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
    refuse "This screen is not supported. Hold the Kindle upright and start again."
fi
mkdir -p "${STATE}" || refuse "Cannot write to /var/tmp."
# Left by a run that a restart of the Kindle ended: that lit it anew.
wifi_back
rm -f "${KASHKOL_HOME}/data/light-out"
auto_light_back
# Left open by a server that is gone.
[ -n "$(ssh_processes)" ] || close_ssh_port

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

# The Paperwhite 4 has no light sensor, so it is not asked about one.
AUTO_LIGHT=yes
if bounded "${RUN}/fbink" -e >"${RUN}/height"; then
    if grep -q "deviceCodename='Moonshine'" "${RUN}/height"; then
        AUTO_LIGHT=""
    fi
    sed -n 's/.*screenWidth=\([0-9]*\).*/\1/p' "${RUN}/height" >"${RUN}/width"
    sed -n 's/.*screenHeight=\([0-9]*\).*/\1/p' "${RUN}/height" >"${RUN}/height.new"
    mv -f "${RUN}/height.new" "${RUN}/height"
fi

# A Kindle with ads shows its own sleep screen, and is left to. An unanswered
# question counting as ads.
ADS_FLAG="--ads"
if bounded lipc-get-prop com.lab126.blanket load >"${RUN}/blanket"; then
    grep -q ad_screensaver "${RUN}/blanket" || ADS_FLAG=""
fi
log "blanket modules: $(tr '\n' ' ' <"${RUN}/blanket"), ads: ${ADS_FLAG:-none}"

# Each mark is made before the change it stands for.
AWESOME_FLAG=""
if [ "${MODE}" = "normal" ]; then
    cat "${FB}" >"${RUN}/fb.dump"
    say "Pausing Kindle services" "" 100
    log "disabling pillow"
    : >"${STATE}/pillow"
    lipc-set-prop com.lab126.pillow disableEnablePillow disable
    log "pausing awesome"
    : >"${STATE}/awesome"
    killall -STOP awesome
    AWESOME_FLAG="--awesome-stopped"
    for job in ${JOBS}; do
        if is_running_job "${job}"; then
            stop_job "${job}"
        fi
    done
elif status lab126_gui 2>/dev/null | grep -q 'start/running'; then
    say "Closing the Kindle interface" "" 100
    log "stopping the framework"
    : >"${STATE}/framework"
    # Stopping it sends SIGTERM to what KUAL started, which includes this script.
    trap '' TERM
    stop lab126_gui
    # The display may have been blanked: the next message draws the whole screen.
    DRAWN=""
    usleep 1250000
    trap 'log "terminated"; finish 143' TERM
    # So that the splash is not drawn over the app.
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
page_keys_on
[ -z "${AUTO_LIGHT}" ] || auto_light_off
# Before the app, which listens for the Kindle's going to sleep.
NOTICE=""
if [ "${MODE}" != "normal" ]; then
    if hold_framework_name "${KASHKOL_KOREADER:-/mnt/us/koreader}"; then
        log "holding com.lab126.kaf, for sleep"
    else
        log "com.lab126.kaf could not be held: no sleep"
        NOTICE="Sleep does not work in this mode."
    fi
fi
say "Loading fonts" "${NOTICE}" 300
[ -z "${NOTICE}" ] || usleep 3000000

# For the guard: an app that hangs before its first screen is noticed too.
echo "starting" >"${RUN}/busy"
# Each flag is one word or nothing.
# shellcheck disable=SC2086,SC2248
"${RUN}/kashkol" \
    --books "${KASHKOL_BOOKS:-/mnt/us/books}" \
    --fonts "${KASHKOL_HOME}/fonts" \
    --cache "${KASHKOL_HOME}/cache" \
    --layout "${KASHKOL_HOME}/layout" \
    --pages "${KASHKOL_HOME}/pages" \
    --koreader "${KASHKOL_KOREADER:-/mnt/us/koreader}" \
    --settings "${KASHKOL_HOME}/settings" \
    --data "${KASHKOL_HOME}/data" \
    --busy "${RUN}/busy" \
    --log "${LOG}" \
    --fbink "${RUN}/fbink" \
    --power-pid "${RUN}/power.pid" \
    --ssh-run "${RUN}/ssh" \
    --mode "${MODE}" ${AWESOME_FLAG} ${ADS_FLAG} &
app=$!
echo "${app}" >"${RUN}/app.pid"
# Without the framework these are gone already.
if [ "${MODE}" = "normal" ]; then
    stop_late_jobs &
    echo "$!" >"${RUN}/stopper.pid"
fi
wait "${app}"
result=$?
# The app has drawn over the screen.
DRAWN=""
log "the app ended with status ${result}"
if [ "${result}" -ne 0 ]; then
    restore
    message "Kashkol stopped with an error."
fi
finish "${result}"
