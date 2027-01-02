#!/bin/bash
# Starts a desktop without a display and uses the program on it, see docs/linux.md.
# linux-trial.sh DESKTOP PROGRAM TRIAL FOLDER [PART]
set -euo pipefail

desktop=$1
program=$(realpath "$2")
trial=$(realpath "$3")
mkdir -p "$4"
folder=$(realpath "$4")
export TRIAL_PART=${5:-}
size=1600x1000
width=${size%x*}
height=${size#*x}

export XDG_RUNTIME_DIR=$(mktemp -d)
chmod 700 "$XDG_RUNTIME_DIR"
work=$(mktemp -d)
trap 'kill $(jobs -p) 2> /dev/null || true' EXIT

# What should open is only written down. Firefox would open here, and take the keyboard whenever it
# is ready.
mkdir "$work/bin"
cat > "$work/bin/xdg-open" <<EOF
#!/bin/bash
echo "\$1" >> "$folder/opened.txt"
EOF
chmod +x "$work/bin/xdg-open"
export PATH="$work/bin:$PATH"

export TRIAL_DESK=$(realpath "$(dirname "$0")/linux-desk.py")
# A battery that the kernel has for tests.
battery=/sys/module/test_power/parameters
if [ -d "$battery" ]; then export TRIAL_BATTERY=$battery; fi
if command -v bwrap > /dev/null && ! bwrap --unshare-all --ro-bind / / true; then
    echo "GTK cannot read pictures here, so its windows will not open"
fi
# GNOME would really lock the screen.
if [ "$desktop" != gnome ]; then export TRIAL_LID=1; fi

# The windows of GTK stand in for those of every desktop.
portals=gtk
gtk_windows=x11
if [ "$TRIAL_PART" = keys ]; then
    # Here the desktops answer themselves, and know the program as after an installation.
    case $desktop in kde | gnome) portals="$desktop;gtk" gtk_windows='' ;; esac
    mkdir -p "$HOME/.local/share/applications"
    printf '[Desktop Entry]\nType=Application\nName=NimbTray\nExec=%s\n' "$program" \
        > "$HOME/.local/share/applications/io.github.remdee13.nimbtray.desktop"
fi
# Two outputs and a microphone that are only there for programs. One desktop has the older server as
# its authors made it: there a loud program moves the volume of the whole output.
if [ "$TRIAL_PART" = sound ]; then
    export TRIAL_SOUND=$work/sound.sh
    cat > "$TRIAL_SOUND" <<EOF
#!/bin/bash
if [ "\$1" = stop ]; then
    pkill -u "\$(id -u)" -x 'pulseaudio|pipewire-pulse|wireplumber|pipewire'
    sleep 0.5
    exit 0
fi
mkdir -p "\$HOME/.config/pulse"
# Otherwise every question starts the older server.
echo 'autospawn = no' > "\$HOME/.config/pulse/client.conf"
if [ "$desktop" = openbox ]; then
    echo 'flat-volumes = yes' > "\$HOME/.config/pulse/daemon.conf"
    setsid pulseaudio --daemonize=no --exit-idle-time=-1 -n \
        --load=module-native-protocol-unix >> "$folder/sound.txt" 2>&1 &
else
    for program in pipewire wireplumber pipewire-pulse; do
        setsid "\$program" >> "$folder/sound.txt" 2>&1 &
        sleep 0.5
    done
fi
for _ in \$(seq 100); do pactl info > /dev/null 2>&1 && break; sleep 0.1; done
for name in first second; do
    pactl load-module module-null-sink "sink_name=\$name" \
        "sink_properties='device.description=\"The \$name output\"'"
done
pactl load-module module-remap-source master=second.monitor source_name=microphone \
    "source_properties='device.description=\"Trial microphone\"'"
pactl set-default-sink first
pactl set-default-source microphone
pactl set-sink-volume first 80%
pactl list short
EOF
    chmod +x "$TRIAL_SOUND"
fi
mkdir -p "$HOME/.config/xdg-desktop-portal"
printf '[preferred]\ndefault=%s\n' "$portals" > "$HOME/.config/xdg-desktop-portal/portals.conf"

# Who asks for a file in its folder is written down, because no file manager is there.
inside=$work/inside.sh
cat > "$inside" <<EOF
#!/bin/bash
# The keys of the trial reach only windows of X11.
if [ -n "$gtk_windows" ]; then export GDK_BACKEND=$gtk_windows; fi
# Services that the bus starts need to know the display as well.
dbus-update-activation-environment GDK_BACKEND DISPLAY XAUTHORITY WAYLAND_DISPLAY XDG_CURRENT_DESKTOP \
    XDG_SESSION_TYPE XDG_RUNTIME_DIR PATH
# KWin has asked for the portal before there was a display for X11. The next one who asks starts it again.
pkill -u "\$(id -u)" -f /xdg-desktop-portal || true
loginctl session-status auto --no-pager --lines 0
if [ "$desktop-$TRIAL_PART" = kde-keys ]; then
    # Nobody is there to press the button in the question of KDE. The trial itself has no name.
    for name in '' io.github.remdee13.nimbtray; do
        gdbus call --session --dest org.freedesktop.impl.portal.PermissionStore \\
            --object-path /org/freedesktop/impl/portal/PermissionStore \\
            --method org.freedesktop.impl.portal.PermissionStore.SetPermission \\
            kde-authorized true remote-desktop "'\$name'" "['yes']"
    done
fi
dbus-monitor --session "interface='org.freedesktop.FileManager1'" > "$folder/bus.txt" 2>&1 &
timeout 1500 "$trial" "$program" "$folder" 2>&1 | tee "$folder/log.txt"
echo "\${PIPESTATUS[0]}" > "$folder/status"
EOF
chmod +x "$inside"

on_x11() {
    export XDG_SESSION_TYPE=x11 DISPLAY=:77
    Xvfb "$DISPLAY" -screen 0 "${size}x24" -nolisten tcp &
    for _ in $(seq 50); do xdpyinfo > /dev/null 2>&1 && break; sleep 0.1; done
    hsetroot -solid '#35506b'
    "$@" &
    sleep 1
    # Without a compositor nothing is transparent.
    picom --backend xrender --no-use-damage --config /dev/null &
    sleep 1
    dbus-run-session "$inside"
}

# Without a graphics card KWin takes no pictures, and GNOME sometimes writes empty ones. So these are
# the windows of X11 alone, each at its place, and what is transparent in them is black.
windows_of_x11() {
    cat > "$work/picture.sh" <<EOF
#!/bin/bash
convert -size $size 'xc:#35506b' "\$1"
for window in \$(xdotool search --onlyvisible --class 'xterm|nimbtray|xdg-desktop-portal'); do
    X=0 Y=0
    eval "\$(xdotool getwindowgeometry --shell "\$window")"
    import -window "\$window" "$work/window.png" || continue
    convert "\$1" "$work/window.png" -geometry "+\$X+\$Y" -composite "\$1"
done
EOF
    chmod +x "$work/picture.sh"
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
    export XDG_CURRENT_DESKTOP=i3
    echo '# i3 config file (v4)' > "$work/i3"
    on_x11 i3 -c "$work/i3"
    ;;
kde)
    export XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=KDE
    # A whole session knows which programs may do more than others. This one is only KWin.
    if [ "$TRIAL_PART" = keys ]; then export KWIN_WAYLAND_NO_PERMISSION_CHECKS=1; fi
    windows_of_x11
    export TRIAL_PICTURE="$work/picture.sh \"\$1\""
    dbus-run-session kwin_wayland --virtual --xwayland --no-lockscreen \
        --width "$width" --height "$height" --exit-with-session "$inside" || true
    ;;
sway)
    export XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=sway
    export WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman
    export TRIAL_PICTURE='grim "$1"' TRIAL_WTYPE=1
    cat > "$work/sway" <<EOF
output HEADLESS-1 resolution $size
output * bg #35506b solid_color
xwayland force
exec "$inside; swaymsg exit"
EOF
    dbus-run-session sway -c "$work/sway" || true
    ;;
gnome)
    export XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=GNOME
    export TRIAL_PICTURE='gdbus call --session --dest org.gnome.Shell.Screenshot --object-path /org/gnome/Shell/Screenshot --method org.gnome.Shell.Screenshot.Screenshot false false "$1"; [ -s "$1" ] || '"$work/picture.sh"' "$1"'
    windows_of_x11
    cat > "$work/session.sh" <<EOF
#!/bin/bash
gnome-shell --headless --unsafe-mode --virtual-monitor $size &
shell=\$!
for _ in \$(seq 300); do [ -S /tmp/.X11-unix/X0 ] && break; sleep 0.1; done
sleep 5
export DISPLAY=:0 XAUTHORITY=\$(ls "\$XDG_RUNTIME_DIR"/.mutter-Xwaylandauth.* | head -1)
export WAYLAND_DISPLAY=\$(ls "\$XDG_RUNTIME_DIR" | grep -m1 '^wayland-[0-9]*\$')
gsettings set org.gnome.desktop.interface enable-hot-corners false
# It begins with its overview, and with a notification about the missing lock of the screen.
gdbus call --session --dest org.gnome.Shell --object-path /org/gnome/Shell \
    --method org.gnome.Shell.Eval \
    'Main.overview.hide(); Main.messageTray.getSources().forEach(source => source.destroy())'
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
