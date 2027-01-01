#!/bin/bash
# Exercise a local, trusted legacy collection with an isolated home and fake IPC.
set -euo pipefail
test "$#" -eq 2
bin=$(realpath "$1")
old=$(realpath "$2")
test -f "$old/current.json"
sandbox=$(mktemp -d)
trap 'rm -rf -- "$sandbox"' EXIT
export HOME=$sandbox
export PATH="$HOME/bin:/usr/bin:/bin"
export RICE_QS="$HOME/helpers/qs" RICE_POLKIT_AGENT="$HOME/helpers/agent"
unset XDG_CONFIG_HOME XDG_DATA_HOME XDG_CACHE_HOME XDG_STATE_HOME DISPLAY DBUS_SESSION_BUS_ADDRESS
export XDG_RUNTIME_DIR="$HOME/run" WAYLAND_DISPLAY=wayland-test HYPRLAND_INSTANCE_SIGNATURE=fixture
base="$HOME/.local/share/rice"
mkdir -p "$base" "$HOME/bin" "$HOME/helpers" "$XDG_RUNTIME_DIR"
cp -a "$old/profiles" "$old/current.json" "$base"
for part in previews favorites.json vim undo;do
    if test -e "$old/$part"; then cp -a "$old/$part" "$base";fi
done
current=$(jq -r . "$base/current.json")
test -d "$base/profiles/$current/home"
cp -a "$base/profiles/$current/home/." "$HOME"
cat > "$HOME/bin/stub" <<'STUB'
#!/bin/sh
echo "${0##*/} $*" >>"$HOME/calls"
case "${0##*/}" in
  Hyprland) echo 'config ok';;
  loginctl) echo no;;
  qs)
    case " $* " in
      *" --version "*) exit 0;;
      *" kill "*) touch "$HOME/stopped";;
      *" list --json "*) test -f "$HOME/stopped" && echo '[]';;
      *) test ! -f "$HOME/stopped";;
    esac;;
  systemd-run)
    case " $* " in
      *" --scope "*" setsid --fork "*" -n -c ii "*) rm -f "$HOME/stopped"; exit 0;;
    esac
    while test "$1" != --unit;do shift;done
    touch "$HOME/$2";;
  systemctl)
    case "$2" in
      is-active) test -f "$HOME/$4";;
      stop) rm -f "$HOME/$3";;
    esac;;
esac
STUB
chmod 700 "$HOME/bin/stub"
ln -s "$HOME/bin/stub" "$RICE_QS"
ln -s "$HOME/bin/stub" "$RICE_POLKIT_AGENT"
for app in hyprctl Hyprland loginctl systemctl systemd-run hyprlock rofi wofi fuzzel waybar awww awww-daemon swww swww-daemon mako dunst eww ags swaybg hyprpaper;do ln -s stub "$HOME/bin/$app";done
"$bin" migrate
mv "$base/profiles" "$HOME/retired"
"$bin" check
"$bin" catalog | jq -e --arg current "$current" '.current==$current and (.items|all(.missing==[]))'
"$bin" diff --json | jq -e '.files == []'
test ! -e "$HOME/calls"
snapshot() { (cd "$HOME" && find .config .local/state .local/share/konsole .local/share/color-schemes -type f -print0 | sort -z | xargs -0r sha256sum); }
snapshot > "$HOME/before"
while read -r profile; do
    echo "Switching to $profile"
    "$bin" plan "$profile" --json | jq -e '.dirty==[]'
    "$bin" use "$profile"
    "$bin" catalog | jq -e --arg p "$profile" '.current==$p'
    "$bin" diff --json | jq -e '.files|length == 0'
done < <("$bin" list)
"$bin" reset
snapshot > "$HOME/after"
diff -u "$HOME/before" "$HOME/after"
"$bin" restore pre-migration
for bundle in community/*/; do
    "$bin" import "$bundle"
done
other=$("$bin" catalog | jq -r --arg current "$current" '[.items[] | select(.imported and .name != $current) | .name][0] // $current')
"$bin" use "$other"
snapshot > "$HOME/before-overlay"
"$bin" plan 'Tidal Glass' --json | jq -e --arg p "$other" '.overlay and .base_profile==$p and (.files|length == 3)'
"$bin" use 'Tidal Glass'
"$bin" use 'Plum Dusk'
"$bin" catalog | jq -e --arg p "$other" '.current=="Plum Dusk" and .base_profile==$p'
"$bin" clear-overlay
snapshot > "$HOME/after-overlay"
diff -u "$HOME/before-overlay" "$HOME/after-overlay"
"$bin" reset
snapshot > "$HOME/after"
diff -u "$HOME/before" "$HOME/after"
"$bin" use "$current"
"$bin" gc --dry-run --json | jq '.bytes'
echo 'Session matrix passed'
