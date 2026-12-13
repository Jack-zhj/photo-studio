#!/usr/bin/env bash
# 构建 Windows 7 兼容的原生版（单文件 exe，静态 CRT）
#
# 前置：
#   - Rust 1.77.2 (x86_64-pc-windows-gnu)，这是最后一个把 Win7 列为受支持基线的稳定版
#   - MSYS2 的 mingw-w64 GCC（提供链接器）：mingw64 出 64 位，mingw32 出 32 位
#
# 用法：bash scripts/build-native.sh [x64|x86|all]     # 默认 all
set -euo pipefail

export RUSTUP_DIST_SERVER="${RUSTUP_DIST_SERVER:-https://mirrors.ustc.edu.cn/rust-static}"
export PATH="$HOME/.cargo/bin:/c/msys64/mingw64/bin:/c/msys64/mingw32/bin:$PATH"

WHICH="${1:-all}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT/native"

build_x64() {
  echo "==> 64 位"
  gcc --version | head -1
  cargo build --release
  mkdir -p "$ROOT/dist"
  cp target/release/PhotoStudio.exe "$ROOT/dist/PhotoStudio.exe"
  # 兼容包里的那份同源，重编后必须同步，否则它会跑旧逻辑
  if [ -d "$ROOT/dist/compat" ]; then
    cp target/release/PhotoStudio.exe "$ROOT/dist/compat/PhotoStudio.exe"
  fi
  ls -lh "$ROOT/dist/PhotoStudio.exe"
}

build_x86() {
  echo "==> 32 位"
  # 32 位 exe 在 32 位 Windows 上跑；64 位机器上也能跑（WOW64），只是内存上限低。
  # 没有它，32 位系统双击就是「该版本的 PhotoStudio.exe 与你运行的 Windows 版本不兼容」。
  /c/msys64/mingw32/bin/gcc.exe --version | head -1
  cargo build --release --target i686-pc-windows-gnu
  mkdir -p "$ROOT/dist/x86"
  cp target/i686-pc-windows-gnu/release/PhotoStudio.exe "$ROOT/dist/x86/PhotoStudio.exe"
  ls -lh "$ROOT/dist/x86/PhotoStudio.exe"
}

echo "==> 工具链检查"
rustc --version

case "$WHICH" in
  x64) build_x64 ;;
  x86) build_x86 ;;
  all) build_x64; build_x86 ;;
  *) echo "用法: $0 [x64|x86|all]"; exit 2 ;;
esac

echo "==> 依赖 DLL（Win7 兼容性核对，64 位）"
if [ -f "$ROOT/dist/PhotoStudio.exe" ]; then
  objdump -p "$ROOT/dist/PhotoStudio.exe" | grep "DLL Name" | sort | sed 's/^\s*/    /'
fi

echo "==> 下一步：cd installer && makensis photostudio.nsi"
