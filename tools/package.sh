#!/usr/bin/env bash
# Builds Windows release binaries and writes dist/ (NSIS setup, portable exe, cli, source zip).
set -euo pipefail
cd "$(dirname "$0")/.."
case "$(uname -s)" in
  MINGW*|MSYS*) T=x86_64-pc-windows-msvc ;;
  *)
    T=x86_64-pc-windows-gnu
    : "${GPUI_SHADERS_DIR:?Set GPUI_SHADERS_DIR to the matching Windows gpui_renderer_d3d11 build output}"
    ;;
esac
V=$(grep -m1 '^version' crates/gagadown-app/Cargo.toml | cut -d'"' -f2)
cargo build --release --target $T -p gagadown-app -p gagadown-cli
rm -rf dist && mkdir -p dist
if [[ "$T" == *-msvc ]]; then
  MSYS2_ARG_CONV_EXCL='*' makensis /INPUTCHARSET UTF8 /V2 /DVERSION="$V" /DTARGET="$T" installer/gagadown.nsi
else
  makensis -INPUTCHARSET UTF8 -V2 -DVERSION="$V" -DTARGET="$T" installer/gagadown.nsi
fi
cp target/$T/release/GagaDown.exe "dist/GagaDown-$V-portable.exe"
cp target/$T/release/gagadown-cli.exe "dist/gagadown-cli-$V.exe"
sources=(Cargo.toml Cargo.lock README.md LICENSE .gitignore assets crates extension installer packaging tools)
if [[ "$T" == *-msvc ]]; then
  7z a -tzip "dist/GagaDown-$V-src.zip" "${sources[@]}" '-xr!target' '-xr!__pycache__'
else
  zip -qr "dist/GagaDown-$V-src.zip" "${sources[@]}" -x '*/target/*' '*__pycache__*'
fi
ls -la dist
