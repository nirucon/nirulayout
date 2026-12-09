#!/bin/sh
# Standalone install. NIRUX owns the normal suite installation.
set -eu
PREFIX=${NIRULAYOUT_PREFIX:-${NIRUX_PREFIX:-$HOME/.local}}
BIN=$PREFIX/bin
APPS=$PREFIX/share/applications
ICONS=$PREFIX/share/icons/hicolor/256x256/apps
here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
install -d "$BIN" "$APPS" "$ICONS"
install -m 755 "$here/target/release/nirulayout" "$BIN/nirulayout"
sed "s|^Exec=nirulayout$|Exec=$BIN/nirulayout|" "$here/nirulayout.desktop" > "$APPS/nirulayout.desktop"
install -m 644 "$here/assets/nirulayout.png" "$ICONS/nirulayout.png"
printf 'installed %s\n' "$BIN/nirulayout"
