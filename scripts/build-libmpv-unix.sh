#!/usr/bin/env bash
# Builds an LGPL libmpv for Linux or macOS from the pinned sources in
# scripts/libmpv-unix-pins.json (ADR-002). Every dependency except system
# libraries (libc, ALSA/PulseAudio, fontconfig on Linux; system frameworks
# on macOS) is built static and linked into one shared library:
#   Linux:  libmpv.so.2      (SONAME libmpv.so.2)
#   macOS:  libmpv.2.dylib   (install name @rpath/libmpv.2.dylib)
#
# Usage: scripts/build-libmpv-unix.sh <work-dir> <out-dir>
#   PIN_ONLY=1   download and print hashes, build nothing
#
# Runs in CI (.github/workflows/build-libmpv.yml); Linux builds run inside an
# Ubuntu 20.04 container so the result needs glibc 2.31 at most.
# Requires: curl, jq, git, python3 (meson, jinja2), ninja, nasm, pkg-config,
# a C/C++ compiler, make.
set -euo pipefail

work="$(mkdir -p "$1" && cd "$1" && pwd)"
out="$(mkdir -p "$2" && cd "$2" && pwd)"
here="$(cd "$(dirname "$0")" && pwd)"
pins="$here/libmpv-unix-pins.json"
os="$(uname -s)"
prefix="$work/prefix"
jobs="$(getconf _NPROCESSORS_ONLN 2>/dev/null || echo 4)"

export PKG_CONFIG_PATH="$prefix/lib/pkgconfig:$prefix/lib64/pkgconfig"
# macOS: only our own prefix (no Homebrew libraries end up linked). Linux keeps
# the system search path: ALSA, PulseAudio and fontconfig come from the system.
# (An empty PKG_CONFIG_LIBDIR turns the system path off.)
if [ "$os" = Darwin ]; then
  export PKG_CONFIG_LIBDIR="${PKG_CONFIG_LIBDIR:-}"
fi
export CFLAGS="-O2 -fPIC ${CFLAGS:-}"
export CXXFLAGS="-O2 -fPIC ${CXXFLAGS:-}"
if [ "$os" = Darwin ]; then
  export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-11.0}"
fi

meson_static=(--prefix "$prefix" --libdir lib --buildtype release
  --default-library static -Db_staticpic=true --wrap-mode nodownload)

# ---- sources ------------------------------------------------------------------

missing_pins=0
fetch() { # name -> extracted source dir in $work/src/<name>
  local name="$1" entry url sha git ref commit file dir
  entry="$(jq -c --arg n "$name" '.sources[] | select(.name == $n)' "$pins")"
  dir="$work/src/$name"
  if [ -d "$dir" ]; then echo "$dir"; return; fi
  mkdir -p "$work/src" "$work/dl"
  git="$(jq -r '.git // empty' <<<"$entry")"
  if [ -n "$git" ]; then
    ref="$(jq -r .ref <<<"$entry")"
    commit="$(jq -r '.commit // empty' <<<"$entry")"
    git clone --quiet --depth 1 --branch "$ref" --recurse-submodules --shallow-submodules \
      "$git" "$dir" >&2
    local actual
    actual="$(git -C "$dir" rev-parse HEAD)"
    if [ -z "$commit" ]; then
      echo "PIN $name commit $actual" >&2
      missing_pins=1
    elif [ "$actual" != "$commit" ]; then
      echo "error: $name $ref is $actual, pinned $commit" >&2
      exit 1
    fi
  else
    url="$(jq -r .url <<<"$entry")"
    sha="$(jq -r '.sha256 // empty' <<<"$entry")"
    file="$work/dl/$(basename "$url")"
    [ -f "$file" ] || curl -fsSL --retry 3 -o "$file" "$url"
    local actual
    actual="$( (sha256sum "$file" 2>/dev/null || shasum -a 256 "$file") | cut -d' ' -f1)"
    if [ -z "$sha" ]; then
      echo "PIN $name sha256 $actual" >&2
      missing_pins=1
    elif [ "$actual" != "$sha" ]; then
      echo "error: $name: sha256 $actual, pinned $sha" >&2
      exit 1
    fi
    mkdir -p "$dir"
    tar -xf "$file" -C "$dir" --strip-components 1
  fi
  echo "$dir"
}

for name in $(jq -r '.sources[].name' "$pins"); do
  fetch "$name" >/dev/null
done
if [ "$missing_pins" = 1 ]; then
  echo "error: pins incomplete; copy the PIN lines above into scripts/libmpv-unix-pins.json" >&2
  exit 3
fi
[ "${PIN_ONLY:-0}" = 1 ] && exit 0

# ---- dependencies (static) -------------------------------------------------------

meson_build() { # src-dir [meson options...]
  local src="$1"; shift
  meson setup "$src/_build" "$src" "${meson_static[@]}" "$@"
  ninja -C "$src/_build" install
}

meson_build "$(fetch dav1d)" -Denable_tools=false -Denable_tests=false
meson_build "$(fetch freetype)" -Dzlib=disabled -Dbzip2=disabled -Dpng=disabled \
  -Dharfbuzz=disabled -Dbrotli=disabled
meson_build "$(fetch fribidi)" -Ddocs=false -Dbin=false -Dtests=false
meson_build "$(fetch harfbuzz)" -Dfreetype=enabled -Dglib=disabled -Dgobject=disabled \
  -Dicu=disabled -Dcairo=disabled -Dtests=disabled -Ddocs=disabled -Dutilities=disabled

(
  cd "$(fetch libass)"
  if [ "$os" = Darwin ]; then fonts=(--enable-coretext --disable-fontconfig)
  else fonts=(--enable-fontconfig --disable-coretext); fi
  ./configure --prefix="$prefix" --enable-static --disable-shared --with-pic \
    --disable-require-system-font-provider "${fonts[@]}"
  make -j"$jobs" install
)

(
  cd "$(fetch ffmpeg)"
  if [ "$os" = Darwin ]; then hw=(--enable-videotoolbox --enable-audiotoolbox)
  else hw=(); fi
  # LGPL only: no --enable-gpl, no --enable-nonfree. --disable-autodetect keeps
  # optional system libraries (and their licenses) out of the build.
  ./configure --prefix="$prefix" --enable-static --disable-shared --enable-pic \
    --disable-programs --disable-doc --disable-debug --disable-autodetect \
    --enable-libdav1d --enable-zlib "${hw[@]}"
  make -j"$jobs" install
)
if grep -q -- '--enable-gpl' "$prefix/lib/pkgconfig/libavutil.pc" "$(fetch ffmpeg)/ffbuild/config.mak" 2>/dev/null; then
  echo "error: FFmpeg was configured with --enable-gpl" >&2
  exit 1
fi

meson_build "$(fetch libplacebo)" -Dvulkan=disabled -Dopengl=enabled -Dd3d11=disabled \
  -Dglslang=disabled -Dshaderc=disabled -Dlcms=disabled -Ddovi=disabled -Dlibdovi=disabled \
  -Ddemos=false -Dtests=false

# ---- libmpv (shared) -------------------------------------------------------------

mpv_src="$(fetch mpv)"
common=(-Dlibmpv=true -Dcplayer=false -Dgpl=false -Dlua=disabled -Djavascript=disabled
  -Dlibarchive=disabled -Dcdda=disabled -Ddvdnav=disabled -Dlibbluray=disabled
  -Dlibcurl=disabled -Dsubrandr=disabled -Duchardet=disabled -Drubberband=disabled -Dvapoursynth=disabled -Dlcms2=disabled
  -Dzimg=disabled -Djpeg=disabled -Dsdl2-audio=disabled -Dsdl2-video=disabled
  -Dx11=disabled -Dwayland=disabled -Ddrm=disabled -Dvulkan=disabled -Dshaderc=disabled
  -Dspirv-cross=disabled -Dgl=enabled -Dplain-gl=enabled)
if [ "$os" = Darwin ]; then
  platform=(-Dcoreaudio=enabled -Daudiounit=disabled -Dcocoa=disabled -Dmacos-cocoa-cb=disabled
    -Dswift-build=disabled -Dmacos-media-player=disabled -Dvideotoolbox-gl=disabled)
else
  platform=(-Dalsa=enabled -Dpulse=enabled -Dpipewire=disabled -Djack=disabled
    -Dvaapi=disabled -Dvdpau=disabled -Degl=disabled)
fi
if [ "$os" != Darwin ]; then
  # Static FFmpeg inside a shared library: bind its symbols locally.
  export LDFLAGS="-Wl,-Bsymbolic ${LDFLAGS:-}"
fi
meson setup "$mpv_src/_build" "$mpv_src" --prefix "$prefix" --libdir lib --buildtype release \
  --default-library shared --prefer-static "${common[@]}" "${platform[@]}"
ninja -C "$mpv_src/_build" install

# ---- package -----------------------------------------------------------------------

mkdir -p "$out/lib"
if [ "$os" = Darwin ]; then
  lib="libmpv.2.dylib"
  cp "$prefix/lib/$lib" "$out/lib/$lib"
  install_name_tool -id "@rpath/$lib" "$out/lib/$lib"
  echo "== otool -L"; otool -L "$out/lib/$lib"
  if otool -L "$out/lib/$lib" | tail -n +2 | grep -v -E '^\s*(/usr/lib/|/System/|@rpath/libmpv)'; then
    echo "error: libmpv links a non-system library" >&2
    exit 1
  fi
else
  lib="libmpv.so.2"
  cp -L "$prefix/lib/$lib" "$out/lib/$lib"
  strip --strip-unneeded "$out/lib/$lib"
  echo "== ldd"; ldd "$out/lib/$lib"
  if ldd "$out/lib/$lib" | grep -q "$prefix"; then
    echo "error: libmpv links a library from the build prefix" >&2
    exit 1
  fi
  MAX_GLIBC="${MAX_GLIBC:-2.31}"
  needed=$(objdump -T "$out/lib/$lib" | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -uV | tail -1)
  echo "newest glibc symbol: $needed (baseline $MAX_GLIBC)"
fi

# Licence and provenance next to the library.
jq '{sources: [.sources[] | {name, version, license, url, git, ref, commit, sha256}]}' "$pins" \
  > "$out/SOURCES.json"
cp "$mpv_src/LICENSE.LGPL" "$out/LICENSE.LGPL" 2>/dev/null || true
echo "built $out/lib/$lib"
