#!/usr/bin/env bash
# コミットしてある Linux と Windows の exe（excel-read・db-read）を、今のソースから作り直して、同じバイトになるかを確かめる。
# 一時の場所で作り、skills/<名前>/scripts の exe と比べる。違うファイルがあれば、名前を出して 1 で終わる。
# CI で走らせる（agent-config では .github/workflows/rebuild.yml）。手元で走らせるには build-all.sh と同じもの（rustup・mingw-w64・musl-tools）が要る。
# Mac の exe は作るたびに変わるので比べない（tools/reproducible-build.sh）。
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
. "$root/tools/reproducible-build.sh"
if [ -n "${REBUILD_OUT:-}" ]; then
  out=$REBUILD_OUT  # CI は REBUILD_OUT に作り、食い違ったときに artifact に置く
else
  out=$(mktemp -d)
  trap 'rm -rf "$out"' EXIT  # 数 GB になるので、終わったら消す
fi
fail=0
for tool in excel-read db-read; do
  # build-all.sh と同じく、target ごとに分けて作る（1回の cargo build に2つの target を渡すと、db-read の Linux の exe のバイトが変わった。2026-12-31）
  for target in x86_64-unknown-linux-musl x86_64-pc-windows-gnu; do
    (cd "$root/tools/$tool" && CARGO_TARGET_DIR="$out/$tool" cargo build --release --locked --target "$target")
  done
  for pair in "x86_64-unknown-linux-musl/release/$tool:linux-x64/$tool" "x86_64-pc-windows-gnu/release/$tool.exe:windows-x64/$tool.exe"; do
    built="$out/$tool/${pair%%:*}"
    rel="skills/$tool/scripts/${pair#*:}"
    sum=$(sha256sum < "$root/$rel" | cut -c1-64)
    if cmp -s "$built" "$root/$rel"; then
      echo "一致：$rel（SHA-256 $sum）"
    else
      echo "::error::不一致：$rel（作り直した物 $(sha256sum < "$built" | cut -c1-64)、コミットしてある物 $sum）"
      fail=1
    fi
  done
done
exit "$fail"
