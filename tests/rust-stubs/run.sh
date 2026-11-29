#!/bin/sh
# Проверка Rust-связки сценариев и вкладки «Мемкоины» БЕЗ crates.io: свои мини-версии serde_json, tauri, tokio (папка tests/rust-stubs),
# а flows/ и memecoins/ подключаются НАСТОЯЩИЕ (#[path]). Запуск из корня проекта:  sh tests/rust-stubs/run.sh
# Нужен только rustc. Это НЕ настоящая сборка: twitch_rewards.rs, state.rs, main.rs, memealerts/mod.rs здесь заменены заглушками.
set -e
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
OUT=$(mktemp -d)
cp "$ROOT"/tests/rust-stubs/*.rs "$OUT"/
sed "s#@SRC@#$ROOT/src-tauri/src#g" "$ROOT/tests/rust-stubs/harness.rs.in" > "$OUT/harness.rs"
cd "$OUT"
rustc --crate-type proc-macro --crate-name stubmacros stubmacros.rs
rustc --edition 2021 --crate-type rlib --crate-name serde serde.rs --extern stubmacros=libstubmacros.so
rustc --edition 2021 --crate-type rlib --crate-name serde_json serde_json.rs
rustc --edition 2021 --crate-type rlib --crate-name tokio tokio.rs
rustc --edition 2021 --crate-type rlib --crate-name tauri tauri.rs --extern stubmacros=libstubmacros.so
rustc --edition 2021 --test harness.rs -o harness_test --extern serde=libserde.rlib --extern serde_json=libserde_json.rlib \
  --extern tokio=libtokio.rlib --extern tauri=libtauri.rlib --extern stubmacros=libstubmacros.so -L .
./harness_test --test-threads=1
rm -rf "$OUT"
