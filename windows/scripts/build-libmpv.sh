#!/usr/bin/env bash
# Builds an LGPL-only libmpv-2.dll for Segno for Windows, for x64 or arm64.
#
# x64:   MSYS2 UCRT64 environment (MSYSTEM=UCRT64, GCC), output in .build/libmpv/.
# arm64: MSYS2 CLANGARM64 environment (MSYSTEM=CLANGARM64, Clang/libc++, on a Windows on ARM machine),
#        output in .build/libmpv-arm64/.
# Run as `C:\msys64\usr\bin\bash.exe -lc ./scripts/build-libmpv.sh` with MSYSTEM set. The pinned versions, checksums,
# patches and LGPL-only flags are the same for both and match the Mac's mac/scripts/build-libmpv, so
# gapless behaviour is the same on every platform. The text stack that mpv 0.41 needs (FreeType, HarfBuzz, FriBidi,
# libunibreak) comes from MSYS2 packages.
#
# Output: <work>/prefix/bin/libmpv-2.dll plus the runtime DLLs it needs, copied to <work>/dist/ together with
# Licenses/ and BundledLibraries.txt.
#
# Parallel jobs: nproc, capped by RAM (about 1 GB per job) so small VMs do not swap; SEGNO_APP_LIBMPV_JOBS overrides.

set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
case "${MSYSTEM:-}" in
  UCRT64)
    arch="x64"
    work="$root/.build/libmpv"
    mingw_root="/ucrt64"
    pkg_prefix="mingw-w64-ucrt-x86_64"
    cc="gcc"
    # The C++ parts (libplacebo, graphite2) need the C++ runtime linked statically by hand (see the mpv step).
    cxx_runtime_libs="-l:libstdc++.a"
    base_ldflags="-static-libgcc -static-libstdc++"
    runtime_license_packages=("gcc|libstdc++, libatomic (GCC)|GPL-3.0-or-later WITH GCC-exception-3.1|https://gcc.gnu.org")
    ;;
  CLANGARM64)
    arch="arm64"
    work="$root/.build/libmpv-arm64"
    mingw_root="/clangarm64"
    pkg_prefix="mingw-w64-clang-aarch64"
    cc="clang"
    cxx_runtime_libs="-l:libc++.a -l:libunwind.a"
    base_ldflags=""
    runtime_license_packages=(
      "libc++|libc++, libc++abi (LLVM)|Apache-2.0 WITH LLVM-exception|https://libcxx.llvm.org"
      "libunwind|libunwind (LLVM)|Apache-2.0 WITH LLVM-exception|https://github.com/llvm/llvm-project"
      "compiler-rt|compiler-rt builtins (LLVM)|Apache-2.0 WITH LLVM-exception|https://compiler-rt.llvm.org"
    )
    ;;
  *)
    echo "Run this in the MSYS2 UCRT64 (x64) or CLANGARM64 (arm64) environment (MSYSTEM=UCRT64 or CLANGARM64)." >&2
    exit 1
    ;;
esac
downloads="$work/downloads"
sources="$work/sources"
prefix="$work/prefix"
dist="$work/dist"
jobs="$(nproc 2>/dev/null || echo 4)"
mem_gb="$(awk '/MemTotal/ {print int($2 / 1048576)}' /proc/meminfo 2>/dev/null || echo 0)"
if (( mem_gb > 0 )); then
  mem_jobs=$(( mem_gb )); (( mem_jobs < 1 )) && mem_jobs=1
  (( mem_jobs < jobs )) && jobs=$mem_jobs
fi
jobs="${SEGNO_APP_LIBMPV_JOBS:-$jobs}"
echo "Building libmpv for $arch with $jobs parallel jobs in $work"

ffmpeg_version="8.1.3"
ffmpeg_sha="7138d28c96d9d3e3af4ee3d8cad72741f8ffb40da90c1112235dea3ecd3178a3"
libass_version="0.17.5"
libass_sha="2dca25c0e0c837ddf00b52011b3f82cac1e4ddd3ad018227806b0c2288864acc"
libplacebo_version="7.360.1"
libplacebo_sha="937aa5eeea596798b3274d362de2e3bd32bc537a66d149dd85043349c74dffb6"
mpv_version="0.41.0"
mpv_sha="ee21092a5ee427353392360929dc64645c54479aefdb5babc5cfbb5fad626209"

mkdir -p "$downloads" "$sources" "$prefix"

fetch() {
  local url="$1" output="$2" expected_sha="$3"
  if [[ ! -f "$output" ]]; then
    curl --fail --location --retry 3 --output "$output.part" "$url"
    mv "$output.part" "$output"
  fi
  local actual_sha
  actual_sha="$(sha256sum "$output" | awk '{print $1}')"
  if [[ "$actual_sha" != "$expected_sha" ]]; then
    echo "Checksum mismatch for $(basename "$output")" >&2
    exit 1
  fi
}

fetch "https://ffmpeg.org/releases/ffmpeg-${ffmpeg_version}.tar.xz" \
  "$downloads/ffmpeg-${ffmpeg_version}.tar.xz" "$ffmpeg_sha"
fetch "https://github.com/libass/libass/releases/download/${libass_version}/libass-${libass_version}.tar.xz" \
  "$downloads/libass-${libass_version}.tar.xz" "$libass_sha"
fetch "https://code.videolan.org/videolan/libplacebo/-/archive/v${libplacebo_version}/libplacebo-v${libplacebo_version}.tar.bz2" \
  "$downloads/libplacebo-${libplacebo_version}.tar.bz2" "$libplacebo_sha"
fetch "https://github.com/mpv-player/mpv/archive/refs/tags/v${mpv_version}.tar.gz" \
  "$downloads/mpv-${mpv_version}.tar.gz" "$mpv_sha"

# Small upstream-style fixes for exact gapless track lengths; see the patch headers.
shopt -s nullglob
ffmpeg_patches=("$root"/../patches/ffmpeg/*.patch)
shopt -u nullglob
ffmpeg_patch_fingerprint="$(cat "${ffmpeg_patches[@]}" </dev/null | sha256sum | awk '{print $1}')"
ffmpeg_source="$sources/ffmpeg-${ffmpeg_version}"
ffmpeg_patch_stamp="$ffmpeg_source/.patches"
if [[ ! -f "$ffmpeg_patch_stamp" || "$(<"$ffmpeg_patch_stamp")" != "$ffmpeg_patch_fingerprint" ]]; then
  rm -rf "$ffmpeg_source"
  tar -xf "$downloads/ffmpeg-${ffmpeg_version}.tar.xz" -C "$sources"
  for patch_file in "${ffmpeg_patches[@]}"; do
    patch -d "$ffmpeg_source" -p1 --forward --quiet < "$patch_file"
  done
  printf '%s' "$ffmpeg_patch_fingerprint" > "$ffmpeg_patch_stamp"
fi
[[ -d "$sources/libass-${libass_version}" ]] || tar -xf "$downloads/libass-${libass_version}.tar.xz" -C "$sources"
[[ -d "$sources/libplacebo-v${libplacebo_version}" ]] || tar -xf "$downloads/libplacebo-${libplacebo_version}.tar.bz2" -C "$sources"

# What the app needs of the audio output; see the patch headers. A new patch builds only mpv again.
shopt -s nullglob
mpv_patches=("$root"/../patches/mpv/*.patch "$root"/../patches/mpv-windows/*.patch)
shopt -u nullglob
mpv_patch_fingerprint="$(cat "${mpv_patches[@]}" </dev/null | sha256sum | awk '{print $1}')"
mpv_source="$sources/mpv-${mpv_version}"
mpv_patch_stamp="$mpv_source/.patches"
if [[ ! -f "$mpv_patch_stamp" || "$(<"$mpv_patch_stamp")" != "$mpv_patch_fingerprint" ]]; then
  rm -rf "$mpv_source"
  tar -xf "$downloads/mpv-${mpv_version}.tar.gz" -C "$sources"
  for patch_file in "${mpv_patches[@]}"; do
    patch -d "$mpv_source" -p1 --forward --quiet < "$patch_file"
  done
  rm -rf "$work/build-mpv" "$prefix/bin/libmpv-2.dll"
  printf '%s' "$mpv_patch_fingerprint" > "$mpv_patch_stamp"
fi

# FFmpeg and mpv keep the folder they are made for in the library: not the one of this computer. Windows' own programs
# write it with a drive letter.
forget_folder() {
  local form pattern
  for form in "$work" "$(cygpath -m "$work")"; do
    pattern="$(printf '%s' "$form" | sed 's|/|[\\\\/]+|g')"
    if grep -qiE "$pattern" "$1"; then sed -i -E "s#$pattern#/libmpv#gI" "$1"; fi
  done
}
# For FFmpeg, libass and mpv, whose checks name source files or headers by the full path. Without a slash in front of the
# new name, or MSYS2 makes a Windows path of it.
file_names="-ffile-prefix-map=$(cygpath -m "$work")=libmpv"

pkg_version() { pacman -Q "$pkg_prefix-$1" | awk '{print $2}'; }

dependency_fingerprint="format 4
compiler $("$cc" --version | head -1)
mpv ${mpv_version} ${mpv_sha}
FFmpeg ${ffmpeg_version} ${ffmpeg_sha} patches ${ffmpeg_patch_fingerprint}
libass ${libass_version} ${libass_sha}
libplacebo ${libplacebo_version} ${libplacebo_sha}
freetype $(pkg_version freetype)
harfbuzz $(pkg_version harfbuzz)
fribidi $(pkg_version fribidi)
libunibreak $(pkg_version libunibreak)"

libmpv="$prefix/bin/libmpv-2.dll"
# The fingerprint (versions, checksums, patches, compiler, text stack) is stored before building, so a build stopped
# half-way (a reboot) resumes: every step below skips what is already installed and continues incrementally in its
# build directory. Only a changed fingerprint wipes. After changing a step's flags here, delete that step's
# .build/libmpv/build-* directory and installed library, or run with SEGNO_APP_REBUILD_LIBMPV=1.
fingerprint_file="$work/DependencyFingerprint.txt"
stored=""
[[ -f "$fingerprint_file" ]] && stored="$(<"$fingerprint_file")"
if [[ "${SEGNO_APP_REBUILD_LIBMPV:-0}" == "1" || "$stored" != "$dependency_fingerprint" ]]; then
  rm -rf "$prefix" "$work"/build-*
  mkdir -p "$prefix"
  printf '%s' "$dependency_fingerprint" > "$fingerprint_file"
fi

export PKG_CONFIG_PATH="$prefix/lib/pkgconfig"
export LDFLAGS="$base_ldflags"

# The app only decodes audio (covers come from Segno as WebP), so unlike the Mac build FFmpeg is built without encoders,
# muxers and video decoders: all demuxers (the gapless patches are in mov.c and mp3dec.c), parsers, protocols and the
# audio decoders below stay. This makes the build much shorter.
audio_decoders="aac,aac_fixed,aac_latm,ac3,ac3_fixed,eac3,alac,als,ape,atrac*,cook,dca,dsd_*,flac,gsm,gsm_ms,mlp,truehd,\
mp1,mp1float,mp2,mp2float,mp3,mp3float,mp3adu,mp3adufloat,mp3on4,mp3on4float,mpc7,mpc8,opus,vorbis,wavpack,tta,tak,\
shorten,wmav1,wmav2,wmapro,wmalossless,wmavoice,pcm_*,adpcm_*,qdm2,ra_144,ra_288,sipr,twinvq,amrnb,amrwb,metasound,\
nellymoser,dolby_e,s302m,qoa,osq"

if [[ ! -f "$prefix/lib/libavcodec.a" ]]; then
  b="$work/build-ffmpeg"; mkdir -p "$b"; cd "$b"
  if [[ ! -f "$b/ffbuild/config.mak" ]]; then
    "$ffmpeg_source/configure" \
      --prefix="$prefix" \
      --cc="$cc" \
      --extra-cflags="$file_names" \
      --disable-autodetect \
      --disable-gpl \
      --disable-nonfree \
      --disable-version3 \
      --disable-shared \
      --enable-static \
      --disable-programs \
      --disable-doc \
      --disable-debug \
      --disable-avdevice \
      --disable-encoders \
      --disable-muxers \
      --disable-hwaccels \
      --disable-decoders \
      --enable-decoder="$audio_decoders" \
      --enable-network \
      --enable-schannel \
      --enable-w32threads \
      --enable-zlib \
      --enable-bzlib
  fi
  forget_folder config.h
  make -j "$jobs"
  make install
fi

if [[ ! -f "$prefix/lib/libass.a" ]]; then
  b="$work/build-libass"; mkdir -p "$b"; cd "$b"
  if [[ ! -f "$b/Makefile" ]]; then
    CFLAGS="-O2 $file_names" "$sources/libass-${libass_version}/configure" \
      --prefix="$prefix" \
      --disable-shared \
      --enable-static \
      --disable-fontconfig \
      --disable-directwrite \
      --disable-require-system-font-provider
  fi
  make -j "$jobs"
  make install
fi

if [[ ! -f "$prefix/lib/libplacebo.a" ]]; then
  b="$work/build-libplacebo"
  [[ -f "$b/build.ninja" ]] || meson setup "$b" "$sources/libplacebo-v${libplacebo_version}" \
    --prefix="$prefix" \
    --default-library=static \
    --buildtype=release \
    -Ddemos=false \
    -Dtests=false \
    -Dvulkan=disabled \
    -Dshaderc=disabled \
    -Dglslang=disabled \
    -Dd3d11=disabled \
    -Dlcms=disabled \
    -Dopengl=disabled \
    -Ddovi=disabled \
    -Dxxhash=disabled
  meson compile -C "$b" -j "$jobs"
  meson install -C "$b"
fi

if [[ ! -f "$libmpv" ]]; then
  b="$work/build-mpv"
  # mpv 0.41 requires libass and libplacebo unconditionally. The app does not use
  # subtitles or video; everything optional is off and only WASAPI output is on.
  # libplacebo and graphite2 (from the static HarfBuzz) are C++, but the DLL is linked by the C driver, which does not
  # add the C++ runtime: link it statically by hand (inside meson's --start-group, so order does not matter).
  [[ -f "$b/build.ninja" ]] || CFLAGS="$file_names" LDFLAGS="$LDFLAGS $cxx_runtime_libs" PKG_CONFIG_ALL_STATIC=1 \
    meson setup "$b" "$sources/mpv-${mpv_version}" \
    --prefix="$prefix" \
    --buildtype=release \
    --default-library=shared \
    --prefer-static \
    --auto-features=disabled \
    -Dgpl=false \
    -Dcplayer=false \
    -Dlibmpv=true \
    -Dbuild-date=false \
    -Dlua=disabled \
    -Dwasapi=enabled \
    -Dwin32-threads=enabled \
    -Diconv=disabled \
    -Dzlib=enabled \
    -Dgl=disabled
  forget_folder "$b/config.h"
  meson compile -C "$b" -j "$jobs"
  meson install -C "$b"
fi

# Collect the DLL and whatever non-system DLLs it imports.
rm -rf "$dist"
mkdir -p "$dist/Licenses"
cp "$libmpv" "$dist/"
# The release carries no debug data: stripping drops the DWARF sections and the symbol table (exports stay) (about 2 MB on arm64, 4 MB on x64).
"$mingw_root/bin/$( [[ $cc == clang ]] && echo llvm-strip || echo strip ).exe" --strip-all "$dist/libmpv-2.dll"
runtime_dlls=()
while read -r dll; do
  path="$mingw_root/bin/$dll"
  if [[ -f "$path" ]]; then
    cp "$path" "$dist/"
    runtime_dlls+=("$dll")
  fi
done < <(objdump -p "$libmpv" | awk '/DLL Name:/ {print $3}')

lic="$dist/Licenses"
cp "$sources/mpv-${mpv_version}/LICENSE.LGPL" "$lic/mpv-LGPL-2.1-or-later.txt"
cp "$ffmpeg_source/COPYING.LGPLv2.1" "$lic/FFmpeg-LGPL-2.1-or-later.txt"
cp "$sources/libass-${libass_version}/COPYING" "$lic/libass-ISC.txt"
cp "$sources/libplacebo-v${libplacebo_version}/LICENSE" "$lic/libplacebo-LGPL-2.1.txt"
cp "$root/Support/Licenses/FreeType-FTL.txt" "$lic/FreeType-FTL.txt"
cp "$root/Support/Licenses/libunibreak-Zlib.txt" "$lic/libunibreak-Zlib.txt"
# MSYS2 packages linked statically (directly or through the static HarfBuzz, FreeType and GLib) or shipped as DLLs.
# Keep this list in step with the static libraries on libmpv's link line (.build/libmpv/build-mpv/build.ninja).
msys_libraries=(
  "harfbuzz|HarfBuzz|Old MIT|https://github.com/harfbuzz/harfbuzz"
  "graphite2|Graphite2|LGPL-2.1-or-later OR MPL-2.0 OR GPL-2.0-or-later|https://github.com/silnrsi/graphite"
  "freetype|FreeType|FreeType License|https://freetype.org"
  "fribidi|FriBidi|LGPL-2.1-or-later|https://github.com/fribidi/fribidi"
  "libunibreak|libunibreak|Zlib|https://github.com/adah1972/libunibreak"
  "glib2|GLib|LGPL-2.1-or-later|https://gitlab.gnome.org/GNOME/glib"
  "gettext-runtime|libintl (gettext)|LGPL-2.1-or-later|https://www.gnu.org/software/gettext/"
  "libiconv|libiconv|LGPL-2.1-or-later|https://www.gnu.org/software/libiconv/"
  "pcre2|PCRE2|BSD-3-Clause WITH PCRE2-exception|https://github.com/PCRE2Project/pcre2"
  "libpng|libpng|libpng-2.0|http://www.libpng.org/pub/png/libpng.html"
  "brotli|Brotli (decoder)|MIT|https://github.com/google/brotli"
  "bzip2|bzip2|bzip2-1.0.6|https://sourceware.org/bzip2/"
  "zlib|zlib|Zlib|https://zlib.net"
  "${runtime_license_packages[@]}"
)
for entry in "${msys_libraries[@]}"; do
  package="${entry%%|*}"
  for f in "$mingw_root"/share/licenses/"$package"/*; do
    [[ -f "$f" ]] && cp "$f" "$lic/$package-$(basename "$f").txt"
  done
done
for f in "$mingw_root"/share/licenses/libwinpthread/*; do
  [[ -f "$f" ]] && cp "$f" "$lic/libwinpthread-$(basename "$f").txt"
done

source_revision="$(git -C "$root" describe --always --dirty 2>/dev/null || echo unknown)"
{
  echo "The playback libraries in Segno for Windows"
  echo "==========================================="
  echo
  echo "libmpv-2.dll is loaded dynamically by the app and can be replaced by a rebuilt copy."
  echo "The libraries below are statically incorporated into it unless marked dynamic."
  echo "The app's source tree, including scripts/build-libmpv.sh, provides the build and"
  echo "relinking instructions. Source revision: ${source_revision}"
  echo
  echo "This software is based in part on the work of the FreeType Team."
  echo
  echo "mpv ${mpv_version} with the app's patches/mpv and patches/mpv-windows | LGPL-2.1-or-later | dynamic | https://github.com/mpv-player/mpv"
  echo "FFmpeg ${ffmpeg_version} with the app's patches/ffmpeg | LGPL-2.1-or-later | static | https://ffmpeg.org"
  echo "libass ${libass_version} | ISC | static | https://github.com/libass/libass"
  echo "libplacebo ${libplacebo_version} | LGPL-2.1-or-later | static | https://code.videolan.org/videolan/libplacebo"
  for entry in "${msys_libraries[@]}"; do
    IFS='|' read -r package name license url <<< "$entry"
    echo "$name $(pkg_version "$package") | $license | static | $url"
  done
  for dll in "${runtime_dlls[@]}"; do
    echo "$dll | see Licenses | dynamic | MSYS2 $MSYSTEM"
  done
} > "$dist/BundledLibraries.txt"

echo "Built $libmpv"
objdump -p "$libmpv" | awk '/DLL Name:/ {print "  imports " $3}'
