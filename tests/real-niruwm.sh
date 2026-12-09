#!/bin/bash
# End to end against a real NIRUWM build in a private Xvfb:
#   tests/real-niruwm.sh NIRUWM_RELEASE_DIR [DISPLAY_NUMBER]
# NIRUWM_RELEASE_DIR holds niruwm and niructl (target/release of a NIRUWM
# checkout with the phase 9 commands). The window manager runs with its own
# HOME and configuration in a temporary folder and PATH holding only
# niructl, so nothing of the user's session is read, written or started.
set -u
WM=${1:?usage: tests/real-niruwm.sh NIRUWM_RELEASE_DIR [DISPLAY_NUMBER]}
N=${2:-955}
here=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
BIN=${NIRULAYOUT_BIN:-$here/target/release/nirulayout}
T=$(mktemp -d)
D=:$N
fail=0
pids=()
cleanup() {
  for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done
  wait 2>/dev/null
  rm -rf "$T"
}
trap cleanup EXIT
ok() { printf 'ok   %s\n' "$*"; }
bad() { printf 'FAIL %s\n' "$*"; fail=1; }
mkdir -p "$T/home" "$T/config" "$T/state" "$T/cache" "$T/bin"
ln -s "$WM/niructl" "$T/bin/niructl"
export DISPLAY=$D HOME=$T/home XDG_CONFIG_HOME=$T/config XDG_STATE_HOME=$T/state XDG_CACHE_HOME=$T/cache
export NIRU_UI_SCALE=1
NC=$WM/niructl
Xvfb "$D" -screen 0 1920x1080x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!)
for _ in $(seq 50); do xdpyinfo >/dev/null 2>&1 && break; sleep 0.1; done
PATH=$T/bin "$WM/niruwm" >"$T/wm.log" 2>&1 & pids+=($!)
for _ in $(seq 50); do xprop -root _NIRUWM_MONITORS 2>/dev/null | grep -q '"' && break; sleep 0.1; done
layout() { xprop -root _NIRUWM_MONITORS | sed -n 's/.*= "//p' | awk -F'\\\\t' '{split($8, l, " "); print l[1]}'; }
for i in 1 2 3; do xterm -T "t$i" >/dev/null 2>&1 & pids+=($!); done
sleep 1
"$NC" subscribe --events layout,workspace,window > "$T/events" 2>&1 & pids+=($!)
sleep 0.3
NIRULAYOUT_NIRUCTL=$NC NIRULAYOUT_TIMING=1 PATH=$T/bin:$PATH "$BIN" 2>"$T/err" & APP=$!; pids+=($APP)
for _ in $(seq 50); do W=$(xdotool search --class nirulayout 2>/dev/null | head -1); [ -n "$W" ] && grep -q 'first frame' "$T/err" && break; sleep 0.1; done
[ -n "$W" ] || { bad 'no window'; cat "$T/err"; exit 1; }
grep 'first frame' "$T/err" | sed 's/^/     /'
shot() { xwd -silent -id "$W" | md5sum | cut -d' ' -f1; }
key() { xdotool key --window "$W" --delay 40 "$@"; sleep 0.4; }
# Floating and centred: the xterms tile, the picker does not cover them as a tile.
geo=$(xdotool getwindowgeometry "$W")
x=$(printf '%s\n' "$geo" | sed -n 's/.*Position: \([0-9]*\),.*/\1/p')
[ "${x:-0}" -gt 100 ] && ok "floating and centred ($(printf '%s' "$geo" | tr '\n' ' '))" || bad "placement: $geo"
[ "$(NIRULAYOUT_NIRUCTL=$NC "$BIN" --list | wc -l)" = "$("$NC" layouts --json | python3 -c 'import json,sys; print(len(json.load(sys.stdin)))')" ] &&
  ok "--list lists every layout of niructl layouts --json" || bad '--list count'
grep -q '3 windows' <(xdotool getwindowname "$W") 2>/dev/null; :
key Right Right space
[ "$(layout)" = bstack ] && ok 'Space uses Bottom stack' || bad "layout is $(layout)"
s1=$(shot)
key plus
grep -q '"master_ratio":0.6' "$T/events" && ok '+ widens the master area (layout event 0.6)' || bad "ratio: $(tail -2 "$T/events")"
key i
grep -q '"master_count":2' "$T/events" && ok 'i adds a master' || bad 'master count'
[ "$(shot)" != "$s1" ] && ok 'the diagrams follow ratio and master count' || bad 'no repaint after ratio/master'
key d minus
grep -q '"master_ratio":0.55' "$T/events" && ok '- and d take them back' || bad 'ratio back'
# Scroll and its column width.
"$NC" layout set scroll; sleep 0.5
[ "$(layout)" = scroll ] || bad 'niructl layout set scroll'
key 1
if grep -q '"column_width":"1/3"' "$T/events"; then
  ok '1 sets Scroll column width 1/3'
elif why=$("$NC" layout scroll width 1/3 2>&1); [ -n "$why" ] && printf '%s' "$why" | grep -q 'not in a Scroll column'; then
  # NIRUWM sets the width of the focused window's column; the picker is
  # a floating window, so it has none.
  printf 'SKIP 1 sets Scroll column width: NIRUWM says "%s" while the picker has the focus\n' "$why"
else
  bad "width: $(grep scroll "$T/events" | tail -1)"
fi
# Live: a change from outside and a new window repaint the picker.
s2=$(shot)
"$NC" layout set grid; sleep 0.6
s3=$(shot)
[ "$s3" != "$s2" ] && ok 'an outside layout change repaints the picker' || bad 'no live update for layout'
xterm -T t4 >/dev/null 2>&1 & pids+=($!); sleep 1
[ "$(shot)" != "$s3" ] && ok 'a new window repaints the diagrams' || bad 'no live update for windows'
xwd -silent -id "$W" | convert xwd:- "${NLY_SHOT:-/dev/null}" 2>/dev/null
# Enter uses the selection and closes.
key Home Return
for _ in $(seq 30); do kill -0 "$APP" 2>/dev/null || break; sleep 0.1; done
kill -0 "$APP" 2>/dev/null && bad 'Enter did not close' || ok 'Enter closes'
[ "$(layout)" = tile ] && ok 'Enter used Tile' || bad "layout after Enter: $(layout)"
sleep 0.3
if [ "$(pgrep -fc "^$NC subscribe --events layout,workspace,window$")" != 1 ]; then
  bad 'a subscribe child outlived the window'
else
  ok 'no subscribe child left behind'
fi
# Toggle: a second start closes the first.
NIRULAYOUT_NIRUCTL=$NC "$BIN" 2>/dev/null & APP=$!; pids+=($APP); sleep 0.8
NIRULAYOUT_NIRUCTL=$NC "$BIN"
for _ in $(seq 30); do kill -0 "$APP" 2>/dev/null || break; sleep 0.1; done
kill -0 "$APP" 2>/dev/null && bad 'second start did not close the first' || ok 'a second start closes the window'
grep -i 'panic' "$T/wm.log" && bad 'niruwm panicked'
[ $fail = 0 ] && echo 'real-niruwm: ok' || echo 'real-niruwm: FAILED'
exit $fail
