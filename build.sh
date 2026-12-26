#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
CLI="${SOLIDCRAFT_CLI:-solidcraft-cli}"
(cd crate && cargo test --quiet && cargo build --release --target wasm32-unknown-unknown)
wasm-tools component new crate/target/wasm32-unknown-unknown/release/openscad_import.wasm -o openscad-import/openscad-import.wasm
"$CLI" plugin check openscad-import
"$CLI" plugin test openscad-import --require-cases
SOLIDCRAFT_CLI="$CLI" node scripts/check-reuse.mjs openscad-import
rm -f openscad-import.zip
(cd openscad-import && zip -rq ../openscad-import.zip plugin.json openscad-import.wasm icons)
echo "done: openscad-import.zip"
