#!/bin/sh
# A stand-in for `niructl` that speaks the phase 9 contract: the layout
# list, `layout set`, ratio, master count and scroll column width, and a
# `subscribe` stream that starts with a hello snapshot and then follows
# $FX/events. Every argument vector is recorded in $FX/argv.log. It never
# talks to a window manager.
FX=${NLY_FX:?}
printf '%s\n' "$*" >> "$FX/argv.log"
state() { cat "$FX/$1" 2>/dev/null || printf '%s' "$2"; }
layout_event() {
  scroll=null
  [ "$(state layout tile)" = scroll ] && scroll="{\"column_width\":\"$(state width 1/2)\"}"
  printf '{"event":"layout","monitor":1,"workspace":3,"layout":"%s","master_ratio":%s,"master_count":%s,"scroll":%s}\n' \
    "$(state layout tile)" "$(state ratio 0.55)" "$(state masters 1)" "$scroll" >> "$FX/events"
}
case "$1 $2" in
"layouts --json")
  [ -f "$FX/old" ] && { echo "niructl: unknown command" >&2; exit 2; }
  cat <<'JSON'
[{"name":"tile","label":"Tile","key":"Super+T","icon":"","description":"Master left, stack right"},
{"name":"left","label":"Left","key":"","icon":"","description":"Master right, stack left"},
{"name":"bstack","label":"Bottom stack","key":"Super+Shift+T","icon":"","description":"Master on top, stack below side by side"},
{"name":"bstackhoriz","label":"Bottom rows","key":"","icon":"","description":"Master on top, stack below in rows"},
{"name":"monocle","label":"Monocle","key":"Super+M","icon":"","description":"One window fills the screen"},
{"name":"deck","label":"Deck","key":"","icon":"","description":"Master left, one stack window at a time"},
{"name":"centered","label":"Centered","key":"Super+U","icon":"","description":"Master in the middle, stack either side"},
{"name":"centeredfloat","label":"Centered float","key":"","icon":"","description":"Master floating in the middle"},
{"name":"fibonacci","label":"Spiral","key":"","icon":"","description":"Each window half of the rest, turning"},
{"name":"grid","label":"Grid","key":"Super+G","icon":"","description":"Windows in an even grid"},
{"name":"scroll","label":"Scroll","key":"Super+S","icon":"","description":"Columns that scroll sideways"},
{"name":"floating","label":"Floating","key":"Super+Shift+F","icon":"","description":"Windows keep their own size and place"}]
JSON
  ;;
"layout set")
  printf '%s' "$3" > "$FX/layout"; layout_event ;;
"layout ratio")
  r=$(awk -v r="$(state ratio 0.55)" -v d="$4" 'BEGIN { if (d ~ /^[+-]/) r += d; else r = d; if (r < 0.1) r = 0.1; if (r > 0.9) r = 0.9; printf "%.2f", r }')
  printf '%s' "$r" > "$FX/ratio"; layout_event ;;
"layout master")
  m=$(awk -v m="$(state masters 1)" -v d="$4" 'BEGIN { if (d ~ /^[+-]/) m += d; else m = d; if (m < 0) m = 0; print m }')
  printf '%s' "$m" > "$FX/masters"; layout_event ;;
"layout scroll")
  [ "$(state layout tile)" = scroll ] || { echo "niructl: the workspace does not use the scroll layout" >&2; exit 1; }
  printf '%s' "$4" > "$FX/width"; layout_event ;;
"subscribe --events")
  [ -f "$FX/nostream" ] && exit 1
  printf '{"event":"hello","version":1,"state":{"monitors":[{"index":0,"name":"LEFT","workspace":1,"layout":"tile","master_ratio":0.5,"master_count":1},{"index":1,"name":"FX-1","workspace":3,"layout":"%s","master_ratio":%s,"master_count":%s}],"focused":null,"mode":{"event":"mode","active":"normal","source":"manual","until":null,"available":["normal"]}}}\n' \
    "$(state layout tile)" "$(state ratio 0.55)" "$(state masters 1)"
  touch "$FX/events"
  exec tail -n 0 -f "$FX/events" ;;
*) echo "fixture: $*" >&2; exit 2 ;;
esac
