#!/bin/bash
# Installs and starts the packages on one distribution, in a container without a display, see
# docs/linux.md. It changes the system, so it is only for containers that are thrown away.
# linux-packages.sh PACKAGES OUT
set -euo pipefail

fail() { echo "FAILED  $*"; exit 1; }
good() { echo "ok      $*"; }

# The shares of the memory that belong to these processes alone, in MB.
memory() {
    local sum=0 process part
    for process in "$@"; do
        part=$(awk '/^Pss:/ { print $2 }' "/proc/$process/smaps_rollup")
        sum=$((sum + part))
    done
    echo $((sum / 1024)) MB
}

# look NAME COMMAND…: starts a program, looks at it after a while and ends it. In a shell of its
# own, so that one that fails does not hide the others.
look() { (look_once "$@") || failed=1; }

look_once() {
    local name=$1 process daemon
    shift
    mkdir -p "$HOME/$name"
    "$@" --data-dir "$HOME/$name" > "$out/$name.txt" 2>&1 &
    process=$!
    trap 'kill "$process" 2> /dev/null || true' EXIT
    sleep 12
    import -window root "$out/$name.png"
    kill -0 "$process" 2> /dev/null || { cat "$out/$name.txt"; fail "$name: it has ended"; }
    xwininfo -root -tree | grep -q 'io.github.remdee13.nimbtray' || fail "$name: it has no window"
    grep -q 'is missing' "$out/$name.txt" && fail "$name: $(grep 'is missing' "$out/$name.txt")"
    # What mounts the AppImage is a process of its own, with the same command.
    daemon=$(pgrep -u "$(id -u)" -f -- "$HOME/$name" | grep -vx "$process" | head -1 || true)
    good "$name: $(memory "$process" $daemon) of memory${daemon:+, $(memory "$daemon") of it for the mount}"
    grep -o '/tmp/\.mount_[^ ]*\.so[^ ]*' "/proc/$process/maps" | sed 's|.*/|        lent: |' | sort -u || true
    kill "$process"
    wait "$process" 2> /dev/null || true
    # Without the mount, NimbTray is a child of what has unpacked it.
    for process in $(pgrep -u "$(id -u)" -f -- "$HOME/$name" || true); do
        case $(readlink "/proc/$process/exe" || true) in */usr/bin/nimbtray) kill "$process" ;; esac
    done
    cp "$HOME/$name/nimbtray.log" "$out/$name.log" || true
    sleep 1
    ! mount | grep -q '/tmp/\.mount_' || fail "$name: the AppImage is still mounted"
}

if [ "$1" = inside ]; then
    image=$2 out=$3 task=$4 failed=0
    export DISPLAY=:77 LANG=C.UTF-8
    trap 'kill $(jobs -p) 2> /dev/null || true' EXIT
    Xvfb "$DISPLAY" -screen 0 1600x1000x24 -nolisten tcp > /dev/null 2>&1 &
    for _ in $(seq 100); do xwininfo -root > /dev/null 2>&1 && break; sleep 0.1; done
    case $task in
    image)
        openbox > /dev/null 2>&1 &
        sleep 1
        "$image" --version || failed=1
        look image-closed "$image"
        look image-open "$image" --keep-open
        # It asks for a new version, which it cannot do without curl.
        if [ ! -e /usr/bin/curl ]; then look image-without-curl "$image" --settings general --update; fi
        look image-without-mount "$image" --appimage-extract-and-run
        ;;
    # A window manager would need what is missing now.
    lent) look image-lent "$image" --keep-open ;;
    deb)
        openbox > /dev/null 2>&1 &
        sleep 1
        nimbtray --version || failed=1
        look deb-closed nimbtray
        look deb-open nimbtray --keep-open
        ;;
    esac
    exit "$failed"
fi

packages=$(realpath "$1")
mkdir -p "$2"
out=$(realpath "$2")
image=$(echo "$packages"/*.AppImage)
deb=$(echo "$packages"/*.deb)
chmod +x "$image"
. /etc/os-release
echo "== $PRETTY_NAME, $(ldd --version | head -1)"

quietly() { "$@" > /tmp/quiet.txt 2>&1 || { tail -40 /tmp/quiet.txt; fail "$*"; }; }
if command -v apt-get > /dev/null; then
    export DEBIAN_FRONTEND=noninteractive
    quietly apt-get update
    quietly apt-get install --yes --no-install-recommends xvfb openbox dbus imagemagick x11-utils \
        fontconfig fonts-dejavu-core fuse3 procps desktop-file-utils
elif command -v dnf > /dev/null; then
    quietly dnf install --assumeyes xorg-x11-server-Xvfb openbox dbus-daemon ImageMagick xwininfo \
        fontconfig dejavu-sans-fonts fuse3 procps-ng util-linux desktop-file-utils
elif command -v pacman > /dev/null; then
    quietly pacman -Syu --noconfirm --needed xorg-server-xvfb openbox dbus imagemagick \
        xorg-xwininfo fontconfig ttf-dejavu fuse3 procps-ng desktop-file-utils
else
    quietly zypper --non-interactive install xorg-x11-server-Xvfb openbox dbus-1-daemon \
        ImageMagick xwininfo fontconfig dejavu-fonts fuse3 procps util-linux gawk desktop-file-utils
fi
useradd --create-home tester
chown tester "$out"

as_user() {
    runuser -u tester -- env -i HOME=/home/tester PATH="$PATH" \
        dbus-run-session -- "$0" inside "$image" "$out" "$1"
}

failed=0
as_user image || failed=1

if command -v apt-get > /dev/null; then
    quietly apt-get install --yes --no-install-recommends "$deb"
    good "the package is installed, with $(apt-mark showauto | wc -l) packages that others need"
    desktop-file-validate /usr/share/applications/io.github.remdee13.nimbtray.desktop
    ldd /usr/bin/nimbtray | grep -q 'not found' && fail "a library is missing"
    [ -e /usr/bin/curl ] || fail "the package has not brought curl"
    as_user deb || failed=1
    quietly apt-get remove --yes nimbtray
    [ ! -e /usr/bin/nimbtray ] || fail "the program is still there"
    good "the package is removed"
fi

# As on a desktop without them.
find /usr/lib /usr/lib64 \( -name 'libXcursor.so.1*' -o -name 'libXi.so.6*' \
    -o -name 'libxkbcommon-x11.so.0*' -o -name 'libxcb-xkb.so.1*' \) -delete
as_user lent || failed=1
exit "$failed"
