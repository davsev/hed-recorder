#!/usr/bin/env bash
# Builds llama.cpp's server, the AI built into Hed, and puts it next to hed in target/release.
set -euo pipefail
cd "$(dirname "$0")/.."
version=v1.2.0
commit=7b923e60af99239b876f33c192b736623ab573cf
exe=
[[ "${OS:-}" == Windows_NT ]] && exe=.exe
out=target/ai/llama-server$exe

if [[ ! -f "$out" || "$(cat target/ai/commit 2>/dev/null)" != "$commit" ]]; then
  src=target/llama.cpp
  rm -rf "$src"
  git -c advice.detachedHead=false clone --quiet --depth 1 --branch "$version" \
    https://github.com/ggml-org/llama.cpp "$src"
  found=$(git -C "$src" rev-parse HEAD)
  if [[ "$found" != "$commit" ]]; then
    echo "llama.cpp $version is $found, expected $commit" >&2
    exit 1
  fi
  # One file that runs on other computers: no shared libraries, no instructions that only the
  # building machine has, no web page.
  flags=(
    -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF
    -DGGML_NATIVE=OFF -DGGML_OPENMP=OFF -DLLAMA_OPENSSL=OFF
    -DLLAMA_BUILD_TESTS=OFF -DLLAMA_BUILD_EXAMPLES=OFF -DLLAMA_BUILD_APP=OFF
    -DLLAMA_BUILD_UI=OFF -DLLAMA_USE_PREBUILT_UI=OFF
  )
  case "$(uname -s)" in
    Darwin)
      flags+=(-DCMAKE_OSX_DEPLOYMENT_TARGET=13.3)
      # Metal is for Apple's own chips; on Intel Macs the processor does the work.
      [[ "$(uname -m)" == x86_64 ]] && flags+=(-DGGML_METAL=OFF)
      ;;
    Linux) flags+=(-DCMAKE_EXE_LINKER_FLAGS="-static-libstdc++ -static-libgcc") ;;
    *) flags+=(-DCMAKE_MSVC_RUNTIME_LIBRARY=MultiThreaded) ;;
  esac
  cmake -S "$src" -B "$src/build" "${flags[@]}"
  cmake --build "$src/build" --config Release --target llama-server --parallel 4
  mkdir -p target/ai
  built="$src/build/bin/llama-server$exe"
  [[ -f "$built" ]] || built="$src/build/bin/Release/llama-server$exe"
  cp "$built" "$out"
  cp "$src/LICENSE" target/ai/llama.cpp-LICENSE.txt
  echo "$commit" > target/ai/commit
fi
mkdir -p target/release
cp "$out" "target/release/llama-server$exe"
cp target/ai/llama.cpp-LICENSE.txt target/release/
"target/release/llama-server$exe" --version
