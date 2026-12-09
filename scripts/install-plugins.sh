#!/usr/bin/env bash
# Compila los plugins oficiales a wasm32-wasip2 y los deja instalados en <destino>/<editor>__<nombre>/
# (por defecto ./plugins, la carpeta [plugins].dir de config.toml). Reinicia el servidor después.
#
#   scripts/install-plugins.sh              # todos los de plugins-official/
#   scripts/install-plugins.sh /srv/plugins # en otra carpeta
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
dest="${1:-$root/plugins}"

for dir in "$root"/plugins-official/*/; do
    manifest="$dir/plugin.toml"
    [ -f "$manifest" ] || continue
    package="$(sed -n 's/^name = "\(.*\)"/\1/p' "$dir/Cargo.toml" | head -n1)"
    id="$(sed -n 's/^id = "\(.*\)"/\1/p' "$manifest" | head -n1)"
    wasm="$(sed -n 's/^wasm = "\(.*\)"/\1/p' "$manifest" | head -n1)"
    folder="${id//\//__}"
    echo "== $id ($package)"
    cargo build --manifest-path "$root/Cargo.toml" --release --target wasm32-wasip2 -p "$package"
    mkdir -p "$dest/$folder"
    cp "$manifest" "$dest/$folder/plugin.toml"
    cp "$root/target/wasm32-wasip2/release/${package//-/_}.wasm" "$dest/$folder/$wasm"
    # Textos propios del plugin (D-75), si los trae.
    if [ -d "$dir/locales" ]; then
        rm -rf "$dest/$folder/locales"
        cp -r "$dir/locales" "$dest/$folder/locales"
    fi
    echo "   instalado en $dest/$folder"
done
