#!/bin/bash
# Starts a desktop without a display and uses the program on it, see docs/linux.md.
# linux-trial.sh DESKTOP PROGRAM TRIAL FOLDER
set -euo pipefail

desktop=$1
program=$(realpath "$2")
trial=$(realpath "$3")
mkdir -p "$4"
folder=$(realpath "$4")
size=1600x1000
width=${size%x*}
height=${size#*x}

export XDG_RUNTIME_DIR=$(mktemp -d)
chmod 700 "$XDG_RUNTIME_DIR"
work=$(mktemp -d)
trap 'kill $(jobs -p) 2> /dev/null || true' EXIT

# Who asks for a file in its folder is written down, because no file manager is there.
inside=$work/inside.sh
cat > "$inside" <<EOF
#!/bin/bash
dbus-monitor --session "interface='org.freedesktop.FileManager1'" > "$folder/bus.txt" 2>&1 &
timeout 900 "$trial" "$program" "$folder" 2>&1 | tee "$folder/log.txt"
echo "\${PIPESTATUS[0]}" > "$folder/status"
EOF
chmod +x "$inside"

on_x11() {
    export XDG_SESSION_TYPE=x11 DISPLAY=:77
    Xvfb "$DISPLAY" -screen 0 "${size}x24" -nolisten tcp &
    for _ in $(seq 50); do xdpyinfo > /dev/null 2>&1 && break; sleep 0.1; done
    xsetroot -solid '#35506b'
    "$@" &
    sleep 1
    # Without a compositor nothing is transparent.
    picom --backend xrender --config /dev/null &
    sleep 1
    dbus-run-session "$inside"
}

case $desktop in
openbox)
    export XDG_CURRENT_DESKTOP=Openbox
    cat > "$work/tint2rc" <<EOF
panel_items = C
panel_size = 100% 32
panel_position = top center horizontal
panel_layer = top
strut_policy = follow_size
time1_format = %H:%M
rounded = 0
background_color = #202020 100
panel_background_id = 1
EOF
    export TRIAL_BAR="tint2 -c $work/tint2rc"
    on_x11 openbox
    ;;
i3)
    export XDG_CURRENT_DESKTOP=i3 TRIAL_SHORT=1
    echo '# i3 config file (v4)' > "$work/i3"
    on_x11 i3 -c "$work/i3"
    ;;
kde)
    export XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=KDE TRIAL_SHORT=1
    export KWIN_SCREENSHOT_NO_PERMISSION_CHECKS=1
    cat > "$work/picture.py" <<'EOF'
import os, subprocess, sys, threading, time
import dbus

reader, writer = os.pipe()
pixels = bytearray()


def read():
    while part := os.read(reader, 1 << 20):
        pixels.extend(part)


threading.Thread(target=read, daemon=True).start()
screen = dbus.SessionBus().get_object("org.kde.KWin", "/org/kde/KWin/ScreenShot2")
screen = dbus.Interface(screen, "org.kde.KWin.ScreenShot2")
about = screen.CaptureWorkspace({}, dbus.types.UnixFd(writer))
# The end of the pipe is never seen here, because the library keeps the other side of it.
whole = int(about["stride"]) * int(about["height"])
while len(pixels) < whole:
    time.sleep(0.02)
size = f"{int(about['stride']) // 4}x{int(about['height'])}"
convert = ["convert", "-size", size, "-depth", "8", "bgra:-", sys.argv[1]]
subprocess.run(convert, input=bytes(pixels), check=True)
EOF
    export TRIAL_PICTURE="python3 -I $work/picture.py \"\$1\""
    dbus-run-session kwin_wayland --virtual --xwayland --no-lockscreen \
        --width "$width" --height "$height" --exit-with-session "$inside" || true
    ;;
sway)
    export XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=sway TRIAL_SHORT=1
    export WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman
    export TRIAL_PICTURE='grim "$1"'
    cat > "$work/sway" <<EOF
output HEADLESS-1 resolution $size
output * bg #35506b solid_color
xwayland force
exec "$inside; swaymsg exit"
EOF
    dbus-run-session sway -c "$work/sway" || true
    ;;
gnome)
    export XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=GNOME TRIAL_SHORT=1
    export TRIAL_PICTURE='gdbus call --session --dest org.gnome.Shell.Screenshot --object-path /org/gnome/Shell/Screenshot --method org.gnome.Shell.Screenshot.Screenshot false false "$1"'
    cat > "$work/session.sh" <<EOF
#!/bin/bash
gnome-shell --headless --unsafe-mode --virtual-monitor $size &
shell=\$!
for _ in \$(seq 300); do [ -S /tmp/.X11-unix/X0 ] && break; sleep 0.1; done
sleep 5
export DISPLAY=:0 XAUTHORITY=\$(ls "\$XDG_RUNTIME_DIR"/.mutter-Xwaylandauth.* | head -1)
# It begins with its overview.
gdbus call --session --dest org.gnome.Shell --object-path /org/gnome/Shell \
    --method org.gnome.Shell.Eval 'Main.overview.hide()'
"$inside"
kill "\$shell"
EOF
    chmod +x "$work/session.sh"
    dbus-run-session "$work/session.sh" || true
    ;;
*)
    echo "unknown desktop $desktop" >&2
    exit 2
    ;;
esac

# The desktop ends with a status of its own.
exit "$(cat "$folder/status" 2> /dev/null || echo 3)"
