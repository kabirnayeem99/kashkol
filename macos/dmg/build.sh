#!/usr/bin/env bash
# Make the disk image of the Mac app. Docs: docs/build.md.
set -Eeuo pipefail

readonly SCRIPT_NAME="${0##*/}"
readonly ARCHITECTURE=arm64
readonly DETACH_TRIES=10

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
readonly HERE

APP="$HERE/../dist/Kashkol.app"
OUT="$HERE/../dist"
VERSION=""
WORK=""
MOUNTED=""

die() {
    printf '%s: %s\n' "$SCRIPT_NAME" "$*" >&2
    exit 1
}

usage_error() {
    printf '%s: %s\nTry '\''%s --help'\''.\n' "$SCRIPT_NAME" "$1" "$SCRIPT_NAME" >&2
    exit 2
}

# Something may still be looking at the new disk, so it is asked more than once
detach() {
    local try
    [[ -n $MOUNTED ]] || return 0
    for ((try = 0; try < DETACH_TRIES; try++)); do
        if hdiutil detach -quiet "$MOUNTED" 2>/dev/null; then
            MOUNTED=""
            return 0
        fi
        sleep 1
    done
    hdiutil detach -quiet -force "$MOUNTED"
    MOUNTED=""
}

cleanup() {
    detach || printf '%s: still mounted: %s\n' "$SCRIPT_NAME" "$MOUNTED" >&2
    if [[ -n $WORK && -z $MOUNTED ]]; then rm -rf "$WORK"; fi
}

trap cleanup EXIT
trap 'die "a command failed, see above"' ERR
trap 'exit 130' INT
trap 'exit 143' TERM

usage() {
    cat <<EOT
Usage: $SCRIPT_NAME [options] [APP]

Make Kashkol-VERSION-mac-apple-silicon.dmg from APP, the built app (default:
macos/dist/Kashkol.app). Then check the image and the app in it.

Finder is not used, so no window opens. The Python packages in requirements.txt
are downloaded into a temporary folder, which is deleted at the end.

Options:
  -o, --out FOLDER       where to put the image (default: macos/dist)
      --version VERSION  the version in the name (default: the app's own)
  -h, --help             show this help

Example:
  macos/dmg/$SCRIPT_NAME --version 0.1.0-beta.1 --out release
EOT
}

parse_args() {
    while (($#)); do
        case "$1" in
            -o | --out)
                [[ -n ${2:-} ]] || usage_error "$1 needs a folder"
                OUT="$2"
                shift
                ;;
            --version)
                [[ -n ${2:-} ]] || usage_error "$1 needs a version"
                VERSION="$2"
                shift
                ;;
            -h | --help)
                usage
                exit 0
                ;;
            --)
                shift
                break
                ;;
            -?*) usage_error "unknown option: $1" ;;
            *) break ;;
        esac
        shift
    done
    (($# <= 1)) || usage_error "only one app is taken"
    if (($#)); then APP="$1"; fi
}

require_command() {
    command -v "$1" >/dev/null 2>&1 || die "$1 not found (install: $2)"
}

check_app() {
    local architectures
    [[ -d $APP ]] || die "$APP not found (make it: macos/app/build.sh)"
    codesign --verify --deep --strict "$APP" || die "the signature of $APP is not valid"
    architectures="$(lipo -archs "$APP/Contents/MacOS/Kashkol")"
    [[ $architectures == "$ARCHITECTURE" ]] || die "$APP is for $architectures, not only $ARCHITECTURE"
    if LC_ALL=C grep -rqF -e "$HOME" -e "${HERE%/macos/dmg}/" "$APP"; then
        die "$APP names a folder of this machine (make it again: macos/app/build.sh)"
    fi
}

app_version() {
    /usr/libexec/PlistBuddy -c "Print :CFBundleShortVersionString" "$APP/Contents/Info.plist"
}

install_packages() {
    python3 -m venv "$WORK/venv"
    "$WORK/venv/bin/python" -m pip install --quiet --disable-pip-version-check --no-cache-dir \
        --no-deps --only-binary :all: --require-hashes --requirement "$HERE/requirements.txt"
}

check_image() {
    local image="$1" disk="$WORK/disk" shortcut
    hdiutil verify -quiet "$image" || die "the image is damaged"
    mkdir "$disk"
    hdiutil attach -quiet -nobrowse -readonly -mountpoint "$disk" "$image"
    MOUNTED="$disk"
    codesign --verify --deep --strict "$disk/Kashkol.app" || die "the signature of the copied app is not valid"
    diff -r "$APP" "$disk/Kashkol.app" || die "the copied app is not the same as $APP"
    shortcut="$(readlink "$disk/Applications")"
    [[ $shortcut == /Applications ]] || die "the shortcut to Applications is missing"
    detach
}

main() {
    local name
    parse_args "$@"
    require_command hdiutil "part of macOS: the image is made only there"
    require_command python3 "xcode-select --install"
    require_command SetFile "xcode-select --install"
    check_app
    [[ -n $VERSION ]] || VERSION="$(app_version)"
    [[ $VERSION =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$ ]] || die "$VERSION is not a version such as 0.1.0 or 0.1.0-beta.1"

    WORK="$(mktemp -d "${TMPDIR:-/tmp}/kashkol-dmg.XXXXXX")"
    name="Kashkol-$VERSION-mac-apple-silicon.dmg"
    install_packages
    # hdiutil warns at each call that it is deprecated, so its words are shown only after a failure
    if ! "$WORK/venv/bin/python" -B "$HERE/make_image.py" "$APP" "$WORK/$name" 2>"$WORK/messages"; then
        cat "$WORK/messages" >&2
        die "the image was not made"
    fi
    check_image "$WORK/$name"
    mkdir -p "$OUT"
    mv -f "$WORK/$name" "$OUT/$name"
    echo "Made $OUT/$name"
}

main "$@"
