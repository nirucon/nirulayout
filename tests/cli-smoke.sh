#!/bin/sh
# Check the command-line behaviour that needs no X server.
set -eu
bin=${1:-target/release/nirulayout}
here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail() { printf 'cli-smoke: %s\n' "$*" >&2; exit 1; }

version=$("$bin" --version)
field=$(printf '%s\n' "$version" | awk '{print $2}')
[ "$field" = "$(awk -F'"' '/^version = / {print $2; exit}' Cargo.toml)" ] ||
  fail "the second field of --version must be the version, got $field"

"$bin" --help | grep -q 'Usage: nirulayout' || fail '--help has no usage line'
if "$bin" nonsense >/dev/null 2>&1; then fail 'an unknown argument succeeded'; fi
if "$bin" --json >/dev/null 2>&1; then fail '--json without --list succeeded'; fi

# --list against the stand-in: one tab-separated line per layout.
mkdir -p "$tmp/fx"
out=$(NLY_FX="$tmp/fx" NIRULAYOUT_NIRUCTL="$here/niructl-fixture.sh" XDG_CACHE_HOME="$tmp/cache" "$bin" --list)
[ "$(printf '%s\n' "$out" | wc -l)" -eq 12 ] || fail '--list did not print 12 layouts'
printf '%s\n' "$out" | head -1 | grep -q "^tile	Tile	Super+T	" || fail "unexpected --list line: $(printf '%s\n' "$out" | head -1)"
NLY_FX="$tmp/fx" NIRULAYOUT_NIRUCTL="$here/niructl-fixture.sh" XDG_CACHE_HOME="$tmp/cache" "$bin" --list --json |
  grep -q '"name": "scroll"' || fail '--list --json has no scroll layout'
[ -f "$tmp/cache/nirulayout/layouts.json" ] || fail '--list did not cache the list'

# Without niructl, or with a NIRUWM that has no layout list: a clear error.
if NIRULAYOUT_NIRUCTL="$tmp/missing" "$bin" --list >/dev/null 2>"$tmp/err"; then
  fail '--list succeeded without niructl'
fi
grep -q 'niructl was not found' "$tmp/err" || fail "missing niructl not explained: $(cat "$tmp/err")"
touch "$tmp/fx/old"
if NLY_FX="$tmp/fx" NIRULAYOUT_NIRUCTL="$here/niructl-fixture.sh" "$bin" --list >/dev/null 2>"$tmp/err"; then
  fail '--list succeeded with an old niructl'
fi
grep -q 'could not list the layouts' "$tmp/err" || fail 'old niructl not explained'

printf 'cli-smoke: ok\n'
