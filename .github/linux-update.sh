#!/bin/bash
# Lets a trial build of the AppImage replace itself, see docs/updates.md.
# linux-update.sh FOLDER OUT
#
# FOLDER has old.AppImage and a folder for every release, as `packaging/windows/trial/release.sh`
# makes them. The server is the one that these builds know.
set -uo pipefail

folder=$(realpath "$1")
mkdir -p "$2"
out=$(realpath "$2")
old=$("$folder/old.AppImage" --version)
new=$("$folder/new.AppImage" --version)
old=${old#NimbTray } new=${new#NimbTray }
place="$HOME/Пробы NimbTray"
served=$(mktemp -d)/now
asked=$out/asked.txt
failed=0
echo "From $old to $new"

export DISPLAY=:77 LANG=C.UTF-8
trap 'kill $(jobs -p) 2> /dev/null || true' EXIT
Xvfb "$DISPLAY" -screen 0 1600x1000x24 -nolisten tcp > /dev/null 2>&1 &
for _ in $(seq 100); do xwininfo -root > /dev/null 2>&1 && break; sleep 0.1; done
openbox > /dev/null 2>&1 &
ln -s "$folder/good" "$served"
python3 -I -m http.server 47613 --bind 127.0.0.1 --directory "$served" > /dev/null 2> "$asked" &
sleep 1

# The processes of NimbTray with the data of this case. What mounts the AppImage is not one.
running() {
    local process
    for process in $(pgrep -u "$(id -u)" -f -- "$data"); do
        case $(readlink "/proc/$process/exe") in */usr/bin/nimbtray) echo "$process" ;; esac
    done
}
version() { "$program" --version 2> /dev/null | sed 's/^NimbTray //'; }
workshop() { [ -e "$(dirname "$program")/.NimbTray-update" ]; }
was_asked() { grep -q "GET /[^ ]*$1 " "$asked"; }
mounts() { mount | grep -c '/tmp/\.mount_'; }

# until_ SECONDS WHAT COMMAND…
until_() {
    local end=$((SECONDS + $1)) what=$2
    shift 2
    until "$@"; do
        if [ $SECONDS -ge $end ]; then echo "not true: $what"; return 1; fi
        sleep 0.25
    done
}
not() { ! "$@"; }
has_ended() { ! kill -0 "$1" 2> /dev/null; }
is_version() { [ "$(version)" = "$1" ]; }
is_running() { [ -n "$(running)" ]; }
has_failed() { grep -q "^failed = \"$new\"" "$data/updates.toml"; }
one_mount() { [ "$(mounts)" = 1 ]; }
no_mount() { [ "$(mounts)" = 0 ]; }

# begin NAME RELEASE: a fresh copy of the old version, with a space and other letters in its path.
begin() {
    ln -sfn "$folder/$2" "$served"
    : > "$asked"
    program="$place/$1/Мои программы/Nimb Tray.AppImage"
    data="$place/$1/data"
    mkdir -p "$(dirname "$program")" "$data"
    cp "$folder/old.AppImage" "$program"
}
start() {
    "$program" --data-dir "$data" "$@" > "$data/output.txt" 2>&1 &
    process=$!
}

# What a finished update has to leave behind, also a failed one.
expect() {
    until_ 100 "the old version ends" has_ended "$process" &&
        until_ 30 "the version is $1" is_version "$1" &&
        until_ 30 "it is running" is_running &&
        until_ 40 "nothing is left over" not workshop && sleep 4 &&
        until_ 1 "it keeps running" is_running
}

updates() {
    begin updates good
    start --open --update
    expect "$new" || return 1
    import -window root "$out/updated.png"
    until_ 10 "only the new version is mounted" one_mount &&
        until_ 1 "nothing has failed" not has_failed
}
by_itself() {
    begin by-itself good
    { echo "checked = $(date +%s)"; echo "manifest = '''"; cat "$served/releases/latest/download/update.toml"; echo "'''"; } \
        > "$data/updates.toml"
    printf '[updates]\ncheck = true\ninstall = true\n' > "$data/settings.toml"
    start
    expect "$new" && grep -q 'install = true' "$data/settings.toml"
}
without_mount() {
    begin without-mount good
    APPIMAGE_EXTRACT_AND_RUN=1 start --update
    expect "$new"
}
broken() {
    begin "$1" "$1"
    start --update
    expect "$old" && until_ 1 "the version is remembered" has_failed
}
refused() {
    begin "$1" "$1"
    start --update
    until_ 30 "the server was asked" was_asked "$2" || return 1
    sleep 6
    until_ 1 "the old version goes on" not has_ended "$process" &&
        until_ 1 "nothing is left over" not workshop &&
        until_ 1 "the old version is there" is_version "$old" || return 1
    [ "$2" = .AppImage ] || until_ 1 "nothing else was asked for" not was_asked .AppImage
}
forbidden() {
    begin forbidden good
    chmod a-w "$(dirname "$program")"
    start --update
    until_ 30 "the server was asked" was_asked .minisig && sleep 6 &&
        until_ 1 "the old version goes on" not has_ended "$process" &&
        until_ 1 "nothing was downloaded" not was_asked .AppImage
}
leftovers() {
    begin leftovers good
    mkdir "$(dirname "$program")/.NimbTray-update"
    cp "$program" "$(dirname "$program")/.NimbTray-update/NimbTray.old"
    start
    until_ 40 "nothing is left over" not workshop && until_ 1 "it keeps running" is_running
}
# A terminal that is an AppImage starts NimbTray, which is installed in another way.
of_another() {
    begin another good
    local other="$place/another/terminal.AppImage"
    cp "$folder/old.AppImage" "$other"
    (cd "$place/another" && "$program" --appimage-extract > /dev/null)
    APPIMAGE=$other APPDIR=/tmp "$place/another/squashfs-root/usr/bin/nimbtray" \
        --data-dir "$data" --update > "$data/output.txt" 2>&1 &
    process=$!
    until_ 30 "the server was asked" was_asked .minisig && sleep 6 &&
        until_ 1 "nothing was downloaded" not was_asked .AppImage &&
        cmp "$other" "$folder/old.AppImage"
}
# The switch for the start with the system was on, and then the file has got another name.
moved() {
    begin moved good
    local entry="$HOME/.config/autostart/io.github.remdee13.nimbtray.desktop"
    mkdir -p "$(dirname "$entry")"
    printf '[Desktop Entry]\nType=Application\nName=NimbTray\nTryExec=/gone/a.AppImage\nExec="/gone/a.AppImage"\n' \
        > "$entry"
    start
    names_it() { grep -qxF "TryExec=$program" "$entry" && grep -qxF "Exec=\"$program\"" "$entry"; }
    until_ 20 "the entry names the new place" names_it
    local result=$?
    cat "$entry"
    rm "$entry"
    return $result
}

try() {
    local name=$1 begun=$SECONDS answer process
    shift
    # In the same shell, because a part of it waits for its own children.
    if "$@" > "$out/now.txt" 2>&1; then
        echo "ok      $name, $((SECONDS - begun)) s"
    else
        failed=$((failed + 1))
        echo "FAILED  $name, $((SECONDS - begun)) s"
        sed 's/^/        /' "$out/now.txt"
        cut -d'"' -f2- "$asked" | sed 's/^/        asked for: /'
        tail -n 20 "$data/output.txt" "$data/nimbtray.log" 2> /dev/null | sed 's/^/        /'
    fi
    cp "$data/nimbtray.log" "$out/$(basename "$(dirname "$data")").log" 2> /dev/null
    for process in $(running); do kill "$process"; done
    chmod -R u+w "$place"
    sleep 1
    until_ 10 "every AppImage is unmounted" no_mount || failed=$((failed + 1))
}

try "an AppImage updates after a press" updates
try "an AppImage updates by itself" by_itself
try "an AppImage updates where it cannot be mounted" without_mount
try "a version that ends" broken ends
try "a version that hangs" broken hangs
try "a list with another signature" refused stranger .minisig
try "a damaged package" refused damaged .AppImage
try "a folder that the user may not change" forbidden
try "leftovers after a power cut" leftovers
try "the AppImage of another program" of_another
try "a file that was moved starts with the system" moved
[ "$failed" = 0 ] || { echo "$failed cases have failed"; exit 1; }
