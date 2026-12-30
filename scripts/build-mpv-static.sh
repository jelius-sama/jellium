#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
#
# Builds a self-contained static media stack (FFmpeg, libass, libplacebo, mpv)
# from third_party/ submodules for JELLIUM_STATIC_MPV=ON.

set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
FFMPEG_SRC="${ROOT_DIR}/third_party/ffmpeg"
LIBASS_SRC="${ROOT_DIR}/third_party/libass"
LIBPLACEBO_SRC="${ROOT_DIR}/third_party/libplacebo"
MPV_SRC="${ROOT_DIR}/third_party/mpv"

for dir in "${FFMPEG_SRC}" "${LIBASS_SRC}" "${LIBPLACEBO_SRC}" "${MPV_SRC}"; do
    if [ ! -e "${dir}/.git" ]; then
        echo "ERROR: submodule ${dir#${ROOT_DIR}/} is not initialized." >&2
        echo "Run: git submodule update --init --recursive --depth 1" >&2
        exit 1
    fi
done

for tool in meson ninja pkg-config python3 make; do
    if ! command -v "${tool}" >/dev/null 2>&1; then
        echo "ERROR: required build tool '${tool}' not found in PATH." >&2
        exit 1
    fi
done

if ! command -v rustc >/dev/null 2>&1 && [ -z "${JELLIUM_MPV_TRIPLE:-}" ]; then
    echo "ERROR: rustc not found and JELLIUM_MPV_TRIPLE is unset." >&2
    exit 1
fi

BUILD_RAW="${JELLIUM_BUILD:-Debug}"
case "${BUILD_RAW}" in
    Debug|debug|DEBUG)
        BUILD_TYPE="Debug"
        BUILD_DIR="debug"
        MESON_BUILDTYPE="debug"
        FF_BUILD_ARGS=(--enable-debug=3 --disable-optimizations --disable-stripping)
        ;;
    Release|release|RELEASE)
        BUILD_TYPE="Release"
        BUILD_DIR="release"
        MESON_BUILDTYPE="release"
        FF_BUILD_ARGS=(--disable-debug)
        ;;
    *)
        echo "ERROR: Invalid JELLIUM_BUILD='${BUILD_RAW}' (expected Debug or Release)" >&2
        exit 1
        ;;
esac

HOST_TRIPLE="$(rustc -vV | awk '/^host:/{print $2}')"
TRIPLE="${JELLIUM_MPV_TRIPLE:-${HOST_TRIPLE}}"
TRIPLE_UNDER="${TRIPLE//-/_}"
TARGET_DIR="${CARGO_TARGET_DIR:-target}"
case "${TARGET_DIR}" in
    /*) ;;
    *) TARGET_DIR="${ROOT_DIR}/${TARGET_DIR}" ;;
esac
WORK_DIR="${JELLIUM_MPV_WORK_DIR:-${TARGET_DIR}/mpv-static/${TRIPLE}/${BUILD_DIR}}"
SYSROOT="${PKG_CONFIG_SYSROOT_DIR:-}"
PREFIX="${JELLIUM_MPV_PREFIX:-${WORK_DIR}/prefix}"

IS_CROSS=0
if [ "${TRIPLE}" != "${HOST_TRIPLE}" ] || [ -n "${SYSROOT}" ]; then
    IS_CROSS=1
fi

# Resolve compiler/binutils matching Cargo target env conventions.
cc_var="CC_${TRIPLE_UNDER}"
cxx_var="CXX_${TRIPLE_UNDER}"
cflags_var="CFLAGS_${TRIPLE_UNDER}"
cxxflags_var="CXXFLAGS_${TRIPLE_UNDER}"
ar_var="AR_${TRIPLE_UNDER}"

CC_BIN="${!cc_var:-${CC:-cc}}"
CXX_BIN="${!cxx_var:-${CXX:-c++}}"
EXTRA_CFLAGS="${!cflags_var:-${CFLAGS:-}}"
EXTRA_CXXFLAGS="${!cxxflags_var:-${CXXFLAGS:-}}"
AR_BIN="${!ar_var:-${AR:-ar}}"

if [ "${AR_BIN}" != "ar" ] && [[ "${AR_BIN}" == *-ar ]]; then
    BINUTILS_PREFIX="${AR_BIN%-ar}"
    RANLIB_BIN="${RANLIB:-${BINUTILS_PREFIX}-ranlib}"
    NM_BIN="${NM:-${BINUTILS_PREFIX}-nm}"
    STRIP_BIN="${STRIP:-${BINUTILS_PREFIX}-strip}"
else
    RANLIB_BIN="${RANLIB:-ranlib}"
    NM_BIN="${NM:-nm}"
    STRIP_BIN="${STRIP:-strip}"
fi

JOBS="${JELLIUM_MPV_JOBS:-$(getconf _NPROCESSORS_ONLN 2>/dev/null || nproc 2>/dev/null || echo 4)}"

# Map Rust target triple -> FFmpeg --arch and Meson cpu_family/cpu.
case "${TRIPLE}" in
    x86_64-*)
        FF_ARCH="x86_64"
        MESON_CPU_FAMILY="x86_64"
        MESON_CPU="x86_64"
        ;;
    aarch64-*)
        FF_ARCH="aarch64"
        MESON_CPU_FAMILY="aarch64"
        MESON_CPU="aarch64"
        ;;
    powerpc64le-*)
        FF_ARCH="ppc64le"
        MESON_CPU_FAMILY="ppc64"
        MESON_CPU="ppc64le"
        ;;
    riscv64gc-*|riscv64-*)
        FF_ARCH="riscv64"
        MESON_CPU_FAMILY="riscv64"
        MESON_CPU="riscv64"
        ;;
    *)
        echo "ERROR: unsupported JELLIUM_MPV_TRIPLE='${TRIPLE}'" >&2
        exit 1
        ;;
esac

# Compose pkg-config search path with our static prefix ahead of base paths.
BASE_PC_LIBDIR="${PKG_CONFIG_LIBDIR:-}"
if [ -z "${BASE_PC_LIBDIR}" ]; then
    BASE_PC_LIBDIR="$(pkg-config --variable pc_path pkg-config 2>/dev/null || echo '/usr/lib64/pkgconfig:/usr/share/pkgconfig')"
fi
export PKG_CONFIG_LIBDIR="${PREFIX}/lib/pkgconfig:${BASE_PC_LIBDIR}"
unset PKG_CONFIG_PATH

# Check optional hardware decoding backends.
HAS_VAAPI=0
if pkg-config --exists libdrm libva libva-drm; then
    HAS_VAAPI=1
fi

HAS_NVDEC=0
case "${FF_ARCH}" in
    # FFmpeg disables ffnvcodec/nvdec on other architectures (e.g. riscv64).
    x86_64|aarch64|ppc64le)
        if pkg-config --exists ffnvcodec; then
            HAS_NVDEC=1
        fi
        ;;
esac

HAS_VULKAN=0
if pkg-config --atleast-version=1.3.277 vulkan 2>/dev/null; then
    HAS_VULKAN=1
fi

HAS_NASM=0
if [ "${FF_ARCH}" = "x86_64" ] && command -v nasm >/dev/null 2>&1; then
    HAS_NASM=1
fi

# Fingerprint inputs so unchanged builds are skipped immediately.
STAMP_FILE="${PREFIX}/.jellium-mpv-stamp"
FF_REV="$(git -C "${FFMPEG_SRC}" rev-parse HEAD)"
ASS_REV="$(git -C "${LIBASS_SRC}" rev-parse HEAD)"
PL_REV="$(git -C "${LIBPLACEBO_SRC}" rev-parse HEAD)"
MPV_REV="$(git -C "${MPV_SRC}" rev-parse HEAD)"
STAMP_CONTENT="build=${BUILD_TYPE}
triple=${TRIPLE}
sysroot=${SYSROOT}
prefix=${PREFIX}
cc=${CC_BIN}
cflags=${EXTRA_CFLAGS}
vaapi=${HAS_VAAPI}
nvdec=${HAS_NVDEC}
vulkan=${HAS_VULKAN}
ffmpeg=${FF_REV}
libass=${ASS_REV}
libplacebo=${PL_REV}
mpv=${MPV_REV}
"

if [ -f "${STAMP_FILE}" ] && cmp -s "${STAMP_FILE}" <(printf '%s' "${STAMP_CONTENT}") \
    && [ -f "${PREFIX}/lib/libmpv.a" ] \
    && [ -f "${PREFIX}/lib/libplacebo.a" ] \
    && [ -f "${PREFIX}/lib/libass.a" ] \
    && [ -f "${PREFIX}/lib/libavcodec.a" ]; then
    echo "=== Static mpv stack already up to date at ${PREFIX} ==="
    exit 0
fi

mkdir -p "${WORK_DIR}" "${PREFIX}/lib/pkgconfig"

# When cross-compiling with PKG_CONFIG_SYSROOT_DIR, pkgconf prepends the sysroot
# to absolute -I/-L paths even for our prefix inside target/. Wrap pkg-config
# so the double-prefixed path is stripped back to PREFIX without writing to the
# sysroot or /opt.
PKG_CONFIG_BIN="$(command -v pkg-config)"
if [ -n "${SYSROOT}" ]; then
    PKG_CONFIG_WRAPPER="${WORK_DIR}/pkg-config-wrapper.sh"
    cat > "${PKG_CONFIG_WRAPPER}" <<EOF
#!/usr/bin/env bash
set -euo pipefail
out="\$("${PKG_CONFIG_BIN}" "\$@")"
bad="${SYSROOT%/}${PREFIX}"
good="${PREFIX}"
if [ -n "\${out}" ]; then
    printf '%s\n' "\${out//"\${bad}"/"\${good}"}"
fi
EOF
    chmod +x "${PKG_CONFIG_WRAPPER}"
    PKG_CONFIG_BIN="${PKG_CONFIG_WRAPPER}"
fi

# Generate Meson cross-file when cross-compiling.
MESON_CROSS_ARGS=()
if [ "${IS_CROSS}" -eq 1 ]; then
    CROSS_FILE="${WORK_DIR}/meson-cross.ini"
    LINK_FLAGS="${EXTRA_CFLAGS}"
    if command -v lld >/dev/null 2>&1 || [ -x /usr/bin/ld.lld ]; then
        LINK_FLAGS="${LINK_FLAGS} -fuse-ld=lld"
    fi
    python3 - "${CROSS_FILE}" "${CC_BIN}" "${CXX_BIN}" "${AR_BIN}" "${STRIP_BIN}" \
        "${PKG_CONFIG_BIN}" "${EXTRA_CFLAGS}" "${EXTRA_CXXFLAGS}" "${LINK_FLAGS}" \
        "${MESON_CPU_FAMILY}" "${MESON_CPU}" <<'PY'
import shlex
import sys

out_path, cc, cxx, ar, strip, pkgconfig, cflags, cxxflags, ldflags, cpu_family, cpu = sys.argv[1:]

def toml_list(raw):
    items = shlex.split(raw)
    return "[" + ", ".join(repr(x) for x in items) + "]"

content = f"""[binaries]
c = {repr(cc)}
cpp = {repr(cxx)}
ar = {repr(ar)}
strip = {repr(strip)}
pkg-config = {repr(pkgconfig)}

[built-in options]
c_args = {toml_list(cflags)}
cpp_args = {toml_list(cxxflags)}
c_link_args = {toml_list(ldflags)}
cpp_link_args = {toml_list(ldflags)}

[host_machine]
system = 'linux'
cpu_family = {repr(cpu_family)}
cpu = {repr(cpu)}
endian = 'little'
"""
with open(out_path, "w", encoding="utf-8") as f:
    f.write(content)
PY
    MESON_CROSS_ARGS=(--cross-file "${CROSS_FILE}")
fi

echo "=== Building static FFmpeg (${FF_REV:0:12}, ${BUILD_TYPE}) for ${TRIPLE} ==="
FF_BUILD="${WORK_DIR}/ffmpeg-build"
rm -rf "${FF_BUILD}"
mkdir -p "${FF_BUILD}"

FF_ARGS=(
    "--prefix=${PREFIX}"
    "--libdir=${PREFIX}/lib"
    "--pkg-config=${PKG_CONFIG_BIN}"
    --enable-static
    --disable-shared
    --enable-pic
    --enable-gpl
    --disable-programs
    --disable-doc
    "${FF_BUILD_ARGS[@]}"
    --disable-avdevice
    --disable-encoders
    --disable-muxers
    --disable-devices
    --disable-autodetect
    --enable-pthreads
    --enable-network
    --enable-zlib
    --enable-bzlib
    --enable-gnutls
    "--cc=${CC_BIN}"
    "--cxx=${CXX_BIN}"
    "--ar=${AR_BIN}"
    "--ranlib=${RANLIB_BIN}"
    "--nm=${NM_BIN}"
    "--strip=${STRIP_BIN}"
)

if [ "${HAS_VAAPI}" -eq 1 ]; then
    FF_ARGS+=(--enable-vaapi)
fi

if [ "${HAS_NVDEC}" -eq 1 ]; then
    FF_ARGS+=(--enable-ffnvcodec --enable-nvdec)
fi

if [ "${HAS_VULKAN}" -eq 1 ]; then
    FF_ARGS+=(--enable-vulkan)
fi

if [ "${FF_ARCH}" = "x86_64" ] && [ "${HAS_NASM}" -eq 0 ]; then
    echo "WARNING: nasm not found; disabling x86 assembly in FFmpeg and libass." >&2
    FF_ARGS+=(--disable-x86asm)
fi

if [ "${IS_CROSS}" -eq 1 ]; then
    FF_LDFLAGS="${EXTRA_CFLAGS}"
    if command -v lld >/dev/null 2>&1 || [ -x /usr/bin/ld.lld ]; then
        FF_LDFLAGS="${FF_LDFLAGS} -fuse-ld=lld"
    fi
    FF_ARGS+=(
        --enable-cross-compile
        --target-os=linux
        "--arch=${FF_ARCH}"
        "--extra-cflags=${EXTRA_CFLAGS}"
        "--extra-ldflags=${FF_LDFLAGS}"
    )
elif [ -n "${EXTRA_CFLAGS}" ]; then
    FF_ARGS+=("--extra-cflags=${EXTRA_CFLAGS}")
fi

(
    cd "${FF_BUILD}"
    "${FFMPEG_SRC}/configure" "${FF_ARGS[@]}"
    make -j"${JOBS}"
    make install
)

echo "=== Building static libass (${ASS_REV:0:12}, ${BUILD_TYPE}) for ${TRIPLE} ==="
ASS_BUILD="${WORK_DIR}/libass-build"
rm -rf "${ASS_BUILD}"
ASS_ASM_OPT="auto"
if [ "${FF_ARCH}" = "x86_64" ] && [ "${HAS_NASM}" -eq 0 ]; then
    ASS_ASM_OPT="disabled"
fi
meson setup "${ASS_BUILD}" "${LIBASS_SRC}" \
    "${MESON_CROSS_ARGS[@]}" \
    --prefix="${PREFIX}" \
    --libdir=lib \
    --buildtype="${MESON_BUILDTYPE}" \
    --default-library=static \
    -Dtest=disabled \
    -Dcompare=disabled \
    -Dprofile=disabled \
    -Dfuzz=disabled \
    -Dcheckasm=disabled \
    -Dfontconfig=enabled \
    -Dlibunibreak=disabled \
    "-Dasm=${ASS_ASM_OPT}"
ninja -C "${ASS_BUILD}" -j"${JOBS}"
meson install -C "${ASS_BUILD}" --no-rebuild

echo "=== Building static libplacebo (${PL_REV:0:12}, ${BUILD_TYPE}) for ${TRIPLE} ==="
if [ ! -d "${LIBPLACEBO_SRC}/3rdparty/fast_float/include" ]; then
    echo "WARNING: libplacebo nested submodules missing (3rdparty/fast_float)." >&2
    echo "Run: git submodule update --init --recursive --depth 1" >&2
fi
PL_BUILD="${WORK_DIR}/libplacebo-build"
rm -rf "${PL_BUILD}"
meson setup "${PL_BUILD}" "${LIBPLACEBO_SRC}" \
    "${MESON_CROSS_ARGS[@]}" \
    --prefix="${PREFIX}" \
    --libdir=lib \
    --buildtype="${MESON_BUILDTYPE}" \
    --default-library=static \
    -Dvulkan=disabled \
    -Dopengl=disabled \
    -Dd3d11=disabled \
    -Dglslang=disabled \
    -Dshaderc=disabled \
    -Dlcms=disabled \
    -Ddovi=disabled \
    -Dlibdovi=disabled \
    -Ddemos=false \
    -Dtests=false \
    -Dbench=false \
    -Dfuzz=false \
    -Dunwind=disabled \
    -Dxxhash=disabled
ninja -C "${PL_BUILD}" -j"${JOBS}"
meson install -C "${PL_BUILD}" --no-rebuild

echo "=== Building static mpv (${MPV_REV:0:12}, ${BUILD_TYPE}) for ${TRIPLE} ==="
MPV_BUILD="${WORK_DIR}/mpv-build"
rm -rf "${MPV_BUILD}"
# Keep drm/vaapi disabled in mpv: drm pulls in libdisplay-info (EDID parsing for
# vo=drm, unused here) and mpv's vaapi feature is only for zero-copy GPU interop.
# vaapi-copy hwdec runs directly through FFmpeg's AV_HWDEVICE_TYPE_VAAPI.
meson setup "${MPV_BUILD}" "${MPV_SRC}" \
    "${MESON_CROSS_ARGS[@]}" \
    --prefix="${PREFIX}" \
    --libdir=lib \
    --buildtype="${MESON_BUILDTYPE}" \
    --default-library=static \
    -Dlibmpv=true \
    -Dcplayer=false \
    -Dtests=false \
    -Dbuild-date=false \
    -Dmanpage-build=disabled \
    -Dhtml-build=disabled \
    -Dpdf-build=disabled \
    -Dlibavdevice=disabled \
    -Dgl=disabled \
    -Degl=disabled \
    -Dplain-gl=disabled \
    -Dvulkan=disabled \
    -Dx11=disabled \
    -Dwayland=disabled \
    -Ddrm=disabled \
    -Dgbm=disabled \
    -Dvdpau=disabled \
    -Dvaapi=disabled \
    -Dsixel=disabled \
    -Dcaca=disabled \
    -Dd3d11=disabled \
    -Dlua=disabled \
    -Djavascript=disabled \
    -Dcdda=disabled \
    -Ddvbin=disabled \
    -Ddvdnav=disabled \
    -Ddvda=disabled \
    -Djpeg=disabled \
    -Dx11-clipboard=disabled \
    -Dlibbluray=disabled \
    -Dlibarchive=disabled \
    -Dvapoursynth=disabled \
    -Duchardet=disabled \
    -Drubberband=disabled \
    -Dzimg=disabled \
    -Dlcms2=disabled \
    -Dshaderc=disabled \
    -Dspirv-cross=disabled \
    -Dopenal=disabled \
    -Djack=disabled \
    -Doss-audio=disabled \
    -Dalsa=auto \
    -Dpulse=auto \
    -Dpipewire=auto \
    -Dzlib=enabled
ninja -C "${MPV_BUILD}" -j"${JOBS}"
meson install -C "${MPV_BUILD}" --no-rebuild

# Sanity check pkg-config resolution for crates/mpv/build.rs.
"${PKG_CONFIG_BIN}" --static --libs mpv >/dev/null
printf '%s' "${STAMP_CONTENT}" > "${STAMP_FILE}"
echo "=== Static mpv stack ready at ${PREFIX} ==="
