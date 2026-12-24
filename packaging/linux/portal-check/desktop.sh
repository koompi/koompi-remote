#!/bin/bash
# In the container (see check.sh): a desktop of its own, the check program on it, and the person
# who answers its question.   desktop.sh control|see-only
set -u
way=$1; D=/tmp/check-$way; rm -rf $D; mkdir -p $D/home/.local/share/applications $D/pictures; mkdir -m 700 $D/run
export XDG_RUNTIME_DIR=$D/run XDG_CURRENT_DESKTOP=GNOME XDG_SESSION_TYPE=wayland GDK_BACKEND=wayland WAYLAND_DISPLAY=wayland-9
export HOME=$D/home XDG_DATA_HOME=$D/home/.local/share LIBGL_ALWAYS_SOFTWARE=1 GSK_RENDERER=cairo
trap 'kill $(jobs -p) 2>/dev/null' EXIT   # or the container never ends
# Before anything starts the portal, which reads the desktop's name then.
dbus-update-activation-environment --all
pipewire > $D/pipewire.log 2>&1 &
sleep 0.4; wireplumber > $D/wireplumber.log 2>&1 &
mutter --headless --wayland --no-x11 --virtual-monitor 1280x800 --wayland-display wayland-9 > $D/mutter.log 2>&1 &
for _ in $(seq 1 40); do [ -S $XDG_RUNTIME_DIR/wayland-9 ] && break; sleep 0.25; done
stdbuf -oL wev > $D/window.log 2>&1 &   # prints every key and click it gets
sleep 1.5
printf '[Desktop Entry]\nType=Application\nName=KOOMPI Remote\nExec=/bin/true\n' > $XDG_DATA_HOME/applications/org.koompi.remote.desktop
KR_CHECK_APP_ID=org.koompi.remote timeout -k 2 40 /target/debug/examples/portal_check $D/state $D/pictures > $D/check.log 2>&1 &
check=$!
sleep 4
# Where GNOME 48 puts its "Allow Remote Interaction" switch and its Share button on this screen.
person="python3 -I /src/packaging/linux/portal-check/person.py"
if [ $way = control ]; then $person click 956 367 982 233; else $person click 982 233; fi > /dev/null 2>&1
wait $check
echo "== $way: the app"
grep -E "^(portal|first|displays|permissions|after|still|second|shared|done|thread)|WARN" $D/check.log | cut -c1-200
echo "== $way: the window received"
got=$(grep -E "sym:|\] button" $D/window.log | sed -E "s/serial.*(button:)/\1/; s/ +/ /g")
echo "${got:-nothing}"
