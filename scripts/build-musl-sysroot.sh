#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BUILD_DIR="$ROOT_DIR/build"
SYSROOT="$BUILD_DIR/sysroot-musl"
MUSL_SRC="/home/pep/Projects/refs/musl"
MUSL_BUILD="$BUILD_DIR/musl-build"
SEATD_SRC="/home/pep/Projects/refs/seatd"
SEATD_BUILD="$BUILD_DIR/seatd-build"
USER_DIR="$BUILD_DIR/userland"

if [[ ! -d "$MUSL_SRC" || ! -d "$SEATD_SRC" ]]; then
    echo "[SYSROOT] Aviso: faltan ../refs/musl o ../refs/seatd; omitiendo build de sysroot."
    exit 0
fi

mkdir -p "$SYSROOT/lib" "$SYSROOT/usr/lib" "$SYSROOT/usr/include" "$USER_DIR" "$SEATD_BUILD"

# 1. Instalar sysroot musl (headers + libc.so / ld-musl-x86_64.so.1 + crt*)
if [[ ! -f "$SYSROOT/lib/libc.so" || ! -f "$SYSROOT/usr/include/stdio.h" ]]; then
    echo "[SYSROOT] Compilando e instalando musl en $SYSROOT..."
    mkdir -p "$MUSL_BUILD"
    (
        cd "$MUSL_BUILD"
        if [[ ! -f Makefile ]]; then
            "$MUSL_SRC/configure" --prefix=/usr --syslibdir=/lib --disable-static >/dev/null
        fi
        make -j"$(nproc)" >/dev/null
        make DESTDIR="$SYSROOT" install >/dev/null
    )
fi

# Enlaces de compatibilidad para /lib/ld-musl-x86_64.so.1 y Linux UAPI headers
rm -f "$SYSROOT/lib/ld-musl-x86_64.so.1"
cp -f "$SYSROOT/usr/lib/libc.so" "$SYSROOT/lib/libc.so"
cp -f "$SYSROOT/usr/lib/libc.so" "$SYSROOT/lib/ld-musl-x86_64.so.1"
cp -f "$SYSROOT/usr/lib/libc.so" "$SYSROOT/lib/libc.musl-x86_64.so.1"
for uapi_dir in linux asm asm-generic; do
    if [[ -d "/usr/include/$uapi_dir" && ! -e "$SYSROOT/usr/include/$uapi_dir" ]]; then
        ln -s "/usr/include/$uapi_dir" "$SYSROOT/usr/include/$uapi_dir"
    fi
done
for d in EGL KHR; do
    if [[ -d "/usr/include/$d" && ! -e "$SYSROOT/usr/include/$d" ]]; then
        ln -s "/usr/include/$d" "$SYSROOT/usr/include/$d"
    fi
done
mkdir -p "$SYSROOT/usr/lib/pkgconfig"
cat > "$SYSROOT/usr/lib/pkgconfig/egl.pc" <<'EOF'
prefix=/usr
includedir=${prefix}/include

Name: egl
Description: Khronos EGL headers for libepoxy dlopen dispatch
Version: 1.5
Cflags: -I${includedir}
EOF

MUSL_CFLAGS=(
    -O2 -std=c11 -nostdinc
    -isystem "$SYSROOT/usr/include"
    -isystem "$(gcc -print-file-name=include)"
    -fno-stack-protector
)
MUSL_LDFLAGS=(
    -nostdlib
    -Wl,--dynamic-linker=/lib/ld-musl-x86_64.so.1
    -Wl,-z,separate-code -Wl,-z,max-page-size=0x1000
    -L"$SYSROOT/usr/lib" -L"$SYSROOT/lib"
)

# 2. Compilar libseat.so.1 upstream desde ../refs/seatd (0.9.3)
if [[ ! -f "$SYSROOT/usr/lib/libseat.so.1" ]]; then
    echo "[SYSROOT] Compilando libseat.so.1 upstream desde $SEATD_SRC..."
    SEAT_DEFS=(
        -D_XOPEN_SOURCE=700 -D__BSD_VISIBLE -D_NETBSD_SOURCE
        -DLIBSEAT=1 -DSEATD_ENABLED=1
        -DSEATD_VERSION='"0.9.3"'
        -DSEATD_DEFAULTPATH='"/run/seatd.sock"'
        -DSEATD_INSTALLPATH='"/bin/seatd-upstream.elf"'
        -DREL_SRC_DIR='""'
        -I"$SEATD_SRC" -I"$SEATD_SRC/include"
    )
    LIBSEAT_SRCS=(
        "$SEATD_SRC/libseat/libseat.c"
        "$SEATD_SRC/libseat/backend/noop.c"
        "$SEATD_SRC/libseat/backend/seatd.c"
        "$SEATD_SRC/common/connection.c"
        "$SEATD_SRC/common/linked_list.c"
        "$SEATD_SRC/common/log.c"
    )
    gcc "${MUSL_CFLAGS[@]}" -fPIC -shared "${SEAT_DEFS[@]}" \
        -nostdlib -Wl,-soname,libseat.so.1 -Wl,--no-undefined \
        "${LIBSEAT_SRCS[@]}" \
        -L"$SYSROOT/lib" -lc \
        -o "$SYSROOT/usr/lib/libseat.so.1"
    ln -sf libseat.so.1 "$SYSROOT/usr/lib/libseat.so"
    cp -f "$SEATD_SRC/include/libseat.h" "$SYSROOT/usr/include/libseat.h"
fi

# 3. Compilar seatd-upstream.elf (0.9.3) contra musl
if [[ ! -f "$USER_DIR/seatd-upstream.elf" ]]; then
    echo "[SYSROOT] Compilando seatd-upstream.elf desde $SEATD_SRC..."
    SEATD_DEFS=(
        -D_XOPEN_SOURCE=700 -D__BSD_VISIBLE -D_NETBSD_SOURCE
        -DSEATD_VERSION='"0.9.3"'
        -DSEATD_DEFAULTPATH='"/run/seatd.sock"'
        -DSEATD_INSTALLPATH='"/bin/seatd-upstream.elf"'
        -DREL_SRC_DIR='""'
        -I"$SEATD_SRC" -I"$SEATD_SRC/include"
    )
    SEATD_SRCS=(
        "$SEATD_SRC/seatd/seatd.c"
        "$SEATD_SRC/seatd/poller.c"
        "$SEATD_SRC/seatd/seat.c"
        "$SEATD_SRC/seatd/client.c"
        "$SEATD_SRC/seatd/server.c"
        "$SEATD_SRC/common/log.c"
        "$SEATD_SRC/common/linked_list.c"
        "$SEATD_SRC/common/terminal.c"
        "$SEATD_SRC/common/connection.c"
        "$SEATD_SRC/common/evdev.c"
        "$SEATD_SRC/common/hidraw.c"
        "$SEATD_SRC/common/drm.c"
        "$SEATD_SRC/common/wscons.c"
    )
    gcc "${MUSL_CFLAGS[@]}" -fPIE -pie "${SEATD_DEFS[@]}" \
        "${MUSL_LDFLAGS[@]}" \
        "$SYSROOT/usr/lib/Scrt1.o" "$SYSROOT/usr/lib/crti.o" \
        "${SEATD_SRCS[@]}" \
        "$SYSROOT/usr/lib/crtn.o" \
        -lc \
        -o "$USER_DIR/seatd-upstream.elf"
fi

# 4. Generar specs de GCC y cross-file de Meson para build/sysroot-musl
GCC_INC_DIR="$(gcc -print-file-name=include)"
cat > "$SYSROOT/roket-musl.specs" <<EOF
%rename cpp_options old_cpp_options

*cpp_options:
-nostdinc -isystem $SYSROOT/usr/include -isystem $GCC_INC_DIR %(old_cpp_options)

*cc1:
%(cc1_cpu) -nostdinc -isystem $SYSROOT/usr/include -isystem $GCC_INC_DIR

*link_libgcc:
-L$SYSROOT/usr/lib -L$SYSROOT/lib -L .%s

*libgcc:
libgcc.a%s %:if-exists(libgcc_eh.a%s)

*startfile:
%{!shared: $SYSROOT/usr/lib/Scrt1.o} $SYSROOT/usr/lib/crti.o crtbeginS.o%s

*endfile:
crtendS.o%s $SYSROOT/usr/lib/crtn.o

*link:
-dynamic-linker /lib/ld-musl-x86_64.so.1 -nostdlib %{shared:-shared} %{static:-static} %{rdynamic:-export-dynamic}
EOF

cat > "$SYSROOT/meson-cross.ini" <<EOF
[binaries]
c = '$ROOT_DIR/scripts/roket-musl-cc'
cpp = '$ROOT_DIR/scripts/roket-musl-cxx'
ar = 'ar'
strip = 'strip'
pkg-config = 'pkg-config'
exe_wrapper = '$ROOT_DIR/scripts/roket-musl-run'
xdt-gen-visibility = '$ROOT_DIR/scripts/xdt-gen-visibility'
glib-genmarshal = '$SYSROOT/usr/bin/glib-genmarshal'
glib-mkenums = '$SYSROOT/usr/bin/glib-mkenums'
gdbus-codegen = '$SYSROOT/usr/bin/gdbus-codegen'
glib-compile-resources = '/usr/bin/glib-compile-resources'
glib-compile-schemas = '/usr/bin/glib-compile-schemas'
gdk-pixbuf-pixdata = '/usr/bin/gdk-pixbuf-pixdata'
wayland-scanner = '/usr/bin/wayland-scanner'

[built-in options]
c_args = ['-fno-stack-protector']
c_link_args = ['-Wl,-rpath-link,$SYSROOT/usr/lib']
cpp_link_args = ['-Wl,-rpath-link,$SYSROOT/usr/lib']
pkg_config_path = '$SYSROOT/usr/lib/pkgconfig:$SYSROOT/usr/share/pkgconfig'

[properties]
sys_root = '$SYSROOT'
pkg_config_libdir = '$SYSROOT/usr/lib/pkgconfig:$SYSROOT/usr/share/pkgconfig'
needs_exe_wrapper = true

[host_machine]
system = 'linux'
cpu_family = 'x86_64'
cpu = 'x86_64'
endian = 'little'
EOF

# 5. Compilar GLib 2.0 upstream desde ../refs/glib con Meson (si está disponible)
GLIB_SRC="/home/pep/Projects/refs/glib"
GLIB_BUILD="$BUILD_DIR/glib-build"
if command -v meson >/dev/null 2>&1 && [[ -d "$GLIB_SRC" ]]; then
    if [[ ! -f "$SYSROOT/usr/lib/libglib-2.0.so.0" ]]; then
        echo "[SYSROOT] Configurando y compilando GLib 2.0 upstream desde $GLIB_SRC..."
        meson setup "$GLIB_BUILD" "$GLIB_SRC" \
            --cross-file "$SYSROOT/meson-cross.ini" \
            --prefix=/usr --libdir=lib --buildtype=release \
            -Dtests=false -Dintrospection=disabled -Dnls=disabled \
            -Dlibmount=disabled -Dselinux=disabled -Dxattr=false \
            -Dlibelf=disabled -Dman-pages=disabled -Ddocumentation=false \
            -Dsysprof=disabled \
            -Dforce_fallback_for=zlib,libffi,pcre2,gvdb
        ninja -C "$GLIB_BUILD"
        DESTDIR="$SYSROOT" ninja -C "$GLIB_BUILD" install
    fi
    if [[ -f "$SYSROOT/usr/lib/libglib-2.0.so.0" ]]; then
        mkdir -p "$USER_DIR/libs"
        for so in "$SYSROOT"/usr/lib/libglib-2.0.so.0 "$SYSROOT"/usr/lib/libgobject-2.0.so.0 "$SYSROOT"/usr/lib/libgmodule-2.0.so.0 "$SYSROOT"/usr/lib/libpcre2-8.so.0 "$SYSROOT"/usr/lib/libffi.so.* "$SYSROOT"/usr/lib/libz.so.*; do
            [[ -f "$so" ]] || continue
            base="$(basename "$so")"
            cp -L "$so" "$USER_DIR/libs/$base"
            strip --strip-unneeded "$USER_DIR/libs/$base" 2>/dev/null || true
        done
        echo "[SYSROOT] Compilando glib_test.elf..."
        GLIB_CFLAGS=$(PKG_CONFIG_SYSROOT_DIR="$SYSROOT" PKG_CONFIG_LIBDIR="$SYSROOT/usr/lib/pkgconfig" pkg-config --cflags glib-2.0 gobject-2.0)
        GLIB_LIBS=$(PKG_CONFIG_SYSROOT_DIR="$SYSROOT" PKG_CONFIG_LIBDIR="$SYSROOT/usr/lib/pkgconfig" pkg-config --libs glib-2.0 gobject-2.0)
        "$ROOT_DIR/scripts/roket-musl-cc" -O2 -fPIE -pie $GLIB_CFLAGS \
            "$ROOT_DIR/userland/tests/linux/glib_test.c" \
            -Wl,-rpath-link,"$SYSROOT/usr/lib" \
            $GLIB_LIBS -lc \
            -o "$USER_DIR/glib_test.elf"
    fi
fi

# 6. Compilar dbus upstream desde ../refs/dbus con Meson
DBUS_SRC="/home/pep/Projects/refs/dbus"
DBUS_BUILD="$BUILD_DIR/dbus-build"
if command -v meson >/dev/null 2>&1 && [[ -d "$DBUS_SRC" ]]; then
    if [[ ! -f "$SYSROOT/usr/lib/libdbus-1.so.3" ]]; then
        echo "[SYSROOT] Configurando y compilando dbus upstream desde $DBUS_SRC..."
        meson setup "$DBUS_BUILD" "$DBUS_SRC" \
            --cross-file "$SYSROOT/meson-cross.ini" \
            --prefix=/usr --libdir=lib --buildtype=release \
            -Dmodular_tests=disabled -Dtools=false \
            -Ddoxygen_docs=disabled -Dxml_docs=disabled \
            -Dqt_help=disabled -Dducktype_docs=disabled \
            -Dselinux=disabled -Dapparmor=disabled \
            -Dsystemd=disabled -Delogind=disabled \
            -Dlibaudit=disabled -Dx11_autolaunch=disabled \
            -Dforce_fallback_for=expat
        ninja -C "$DBUS_BUILD"
        DESTDIR="$SYSROOT" ninja -C "$DBUS_BUILD" install
    fi
    if [[ -f "$SYSROOT/usr/lib/libdbus-1.so.3" ]]; then
        mkdir -p "$USER_DIR/libs"
        for so in "$SYSROOT"/usr/lib/libdbus-1.so.3 "$SYSROOT"/usr/lib/libexpat.so.1; do
            [[ -f "$so" ]] || continue
            base="$(basename "$so")"
            cp -L "$so" "$USER_DIR/libs/$base"
            strip --strip-unneeded "$USER_DIR/libs/$base" 2>/dev/null || true
        done
        if [[ -f "$SYSROOT/usr/bin/dbus-daemon" ]]; then
            cp -f "$SYSROOT/usr/bin/dbus-daemon" "$USER_DIR/dbus-daemon-upstream.elf"
            strip --strip-unneeded "$USER_DIR/dbus-daemon-upstream.elf" 2>/dev/null || true
        fi
    fi
fi

# 7. Compilar libxfce4util upstream desde ../refs/libxfce4util con Meson
XFCE4UTIL_SRC="/home/pep/Projects/refs/libxfce4util"
XFCE4UTIL_BUILD="$BUILD_DIR/libxfce4util-build"
if command -v meson >/dev/null 2>&1 && [[ -d "$XFCE4UTIL_SRC" ]]; then
    if [[ ! -f "$SYSROOT/usr/lib/libxfce4util.so.7" ]]; then
        echo "[SYSROOT] Configurando y compilando libxfce4util upstream desde $XFCE4UTIL_SRC..."
        meson setup "$XFCE4UTIL_BUILD" "$XFCE4UTIL_SRC" \
            --cross-file "$SYSROOT/meson-cross.ini" \
            --prefix=/usr --libdir=lib --buildtype=release \
            -Dintrospection=false -Dvala=disabled -Dgtk-doc=false -Dvisibility=false
        ninja -C "$XFCE4UTIL_BUILD"
        DESTDIR="$SYSROOT" ninja -C "$XFCE4UTIL_BUILD" install
    fi
    if [[ -f "$SYSROOT/usr/lib/libxfce4util.so.7" ]]; then
        mkdir -p "$USER_DIR/libs"
        cp -L "$SYSROOT/usr/lib/libxfce4util.so.7" "$USER_DIR/libs/libxfce4util.so.7"
        strip --strip-unneeded "$USER_DIR/libs/libxfce4util.so.7" 2>/dev/null || true
    fi
fi

# 8. Compilar xfconf upstream desde ../refs/xfconf con Meson
XFCONF_SRC="/home/pep/Projects/refs/xfconf"
XFCONF_BUILD="$BUILD_DIR/xfconf-build"
if command -v meson >/dev/null 2>&1 && [[ -d "$XFCONF_SRC" && -f "$SYSROOT/usr/lib/libxfce4util.so.7" ]]; then
    if [[ ! -f "$SYSROOT/usr/lib/libxfconf-0.so.3" ]]; then
        echo "[SYSROOT] Configurando y compilando xfconf upstream desde $XFCONF_SRC..."
        meson setup "$XFCONF_BUILD" "$XFCONF_SRC" \
            --cross-file "$SYSROOT/meson-cross.ini" \
            --prefix=/usr --libdir=lib --buildtype=release \
            -Dintrospection=false -Dvala=disabled -Dgtk-doc=false -Dvisibility=false \
            -Dtests=false -Dgsettings-backend=false
        ninja -C "$XFCONF_BUILD"
        DESTDIR="$SYSROOT" ninja -C "$XFCONF_BUILD" install
    fi
    if [[ -f "$SYSROOT/usr/lib/libxfconf-0.so.3" ]]; then
        mkdir -p "$USER_DIR/libs"
        for so in "$SYSROOT"/usr/lib/libxfconf-0.so.3 "$SYSROOT"/usr/lib/libgio-2.0.so.0 "$SYSROOT"/usr/lib/libgthread-2.0.so.0; do
            [[ -f "$so" ]] || continue
            base="$(basename "$so")"
            cp -L "$so" "$USER_DIR/libs/$base"
            strip --strip-unneeded "$USER_DIR/libs/$base" 2>/dev/null || true
        done
        if [[ -f "$SYSROOT/usr/bin/xfconf-query" ]]; then
            cp -f "$SYSROOT/usr/bin/xfconf-query" "$USER_DIR/xfconf-query.elf"
            strip --strip-unneeded "$USER_DIR/xfconf-query.elf" 2>/dev/null || true
        fi
        if [[ -f "$SYSROOT/usr/lib/xfce4/xfconf/xfconfd" ]]; then
            cp -f "$SYSROOT/usr/lib/xfce4/xfconf/xfconfd" "$USER_DIR/xfconfd.elf"
            strip --strip-unneeded "$USER_DIR/xfconfd.elf" 2>/dev/null || true
        fi
    fi
fi

if [[ -f "$SYSROOT/usr/lib/libxfce4util.so.7" && -f "$SYSROOT/usr/lib/libdbus-1.so.3" ]]; then
    echo "[SYSROOT] Compilando xfce_core_test.elf..."
    XC_CFLAGS=$(PKG_CONFIG_SYSROOT_DIR="$SYSROOT" PKG_CONFIG_LIBDIR="$SYSROOT/usr/lib/pkgconfig" pkg-config --cflags libxfce4util-1.0 dbus-1 glib-2.0)
    XC_LIBS=$(PKG_CONFIG_SYSROOT_DIR="$SYSROOT" PKG_CONFIG_LIBDIR="$SYSROOT/usr/lib/pkgconfig" pkg-config --libs libxfce4util-1.0 dbus-1 glib-2.0)
    "$ROOT_DIR/scripts/roket-musl-cc" -O2 -fPIE -pie $XC_CFLAGS \
        "$ROOT_DIR/userland/tests/linux/xfce_core_test.c" \
        -Wl,-rpath-link,"$SYSROOT/usr/lib" \
        $XC_LIBS -lc \
        -o "$USER_DIR/xfce_core_test.elf"
fi

# 9. Compilar wayland 1.23.1, pixman 0.44.2 y cairo 1.18.4 upstream
SRC_GFX="$BUILD_DIR/src-gfx"
mkdir -p "$SRC_GFX"

fetch_and_extract() {
    local url="$1"
    local archive="$2"
    local dir="$3"
    if [[ ! -d "$SRC_GFX/$dir" ]]; then
        echo "[SYSROOT] Descargando $archive..."
        curl -fL "$url" -o "$SRC_GFX/$archive"
        tar -xf "$SRC_GFX/$archive" -C "$SRC_GFX"
    fi
}

if command -v meson >/dev/null 2>&1; then
    # wayland 1.26.0 (matches host wayland-scanner 1.26.0)
    if [[ ! -f "$SYSROOT/usr/lib/libwayland-client.so.0" ]]; then
        fetch_and_extract \
            "https://gitlab.freedesktop.org/wayland/wayland/-/releases/1.26.0/downloads/wayland-1.26.0.tar.xz" \
            "wayland-1.26.0.tar.xz" \
            "wayland-1.26.0"
        echo "[SYSROOT] Configurando y compilando wayland 1.26.0..."
        meson setup "$BUILD_DIR/wayland-build" "$SRC_GFX/wayland-1.26.0" \
            --cross-file "$SYSROOT/meson-cross.ini" \
            --prefix=/usr --libdir=lib --buildtype=release \
            -Ddocumentation=false -Dtests=false -Dscanner=false -Ddtd_validation=false
        ninja -C "$BUILD_DIR/wayland-build"
        DESTDIR="$SYSROOT" ninja -C "$BUILD_DIR/wayland-build" install
    fi
    for so in libwayland-client.so.0 libwayland-server.so.0 libwayland-cursor.so.0 libwayland-egl.so.1; do
        if [[ -f "$SYSROOT/usr/lib/$so" ]]; then
            cp -L "$SYSROOT/usr/lib/$so" "$USER_DIR/libs/$so"
            strip --strip-unneeded "$USER_DIR/libs/$so" 2>/dev/null || true
        fi
    done

    # pixman 0.44.2
    if [[ ! -f "$SYSROOT/usr/lib/libpixman-1.so.0" ]]; then
        fetch_and_extract \
            "https://www.cairographics.org/releases/pixman-0.44.2.tar.gz" \
            "pixman-0.44.2.tar.gz" \
            "pixman-0.44.2"
        echo "[SYSROOT] Configurando y compilando pixman 0.44.2..."
        meson setup "$BUILD_DIR/pixman-build" "$SRC_GFX/pixman-0.44.2" \
            --cross-file "$SYSROOT/meson-cross.ini" \
            --prefix=/usr --libdir=lib --buildtype=release \
            -Dtests=disabled -Ddemos=disabled -Dgtk=disabled -Dlibpng=disabled
        ninja -C "$BUILD_DIR/pixman-build"
        DESTDIR="$SYSROOT" ninja -C "$BUILD_DIR/pixman-build" install
    fi
    if [[ -f "$SYSROOT/usr/lib/libpixman-1.so.0" ]]; then
        cp -L "$SYSROOT/usr/lib/libpixman-1.so.0" "$USER_DIR/libs/libpixman-1.so.0"
        strip --strip-unneeded "$USER_DIR/libs/libpixman-1.so.0" 2>/dev/null || true
    fi

    # libpng 1.6.47
    if [[ ! -f "$SYSROOT/usr/lib/libpng16.so.16" ]]; then
        fetch_and_extract \
            "https://downloads.sourceforge.net/project/libpng/libpng16/1.6.47/libpng-1.6.47.tar.xz" \
            "libpng-1.6.47.tar.xz" \
            "libpng-1.6.47"
        echo "[SYSROOT] Configurando y compilando libpng 1.6.47..."
        mkdir -p "$BUILD_DIR/libpng-build"
        (
            cd "$BUILD_DIR/libpng-build"
            if [[ ! -f Makefile ]]; then
                CC="$ROOT_DIR/scripts/roket-musl-cc" \
                CFLAGS="-O2 -I$SYSROOT/usr/include" \
                LDFLAGS="-L$SYSROOT/usr/lib -L$SYSROOT/lib -Wl,-rpath-link,$SYSROOT/usr/lib" \
                "$SRC_GFX/libpng-1.6.47/configure" \
                    --host=x86_64-linux-musl --prefix=/usr --disable-static --with-zlib-prefix="$SYSROOT/usr"
            fi
            make -j"$(nproc)"
            make DESTDIR="$SYSROOT" install
        )
    fi
    if [[ -f "$SYSROOT/usr/lib/libpng16.so.16" ]]; then
        cp -L "$SYSROOT/usr/lib/libpng16.so.16" "$USER_DIR/libs/libpng16.so.16"
        strip --strip-unneeded "$USER_DIR/libs/libpng16.so.16" 2>/dev/null || true
    fi

    # freetype 2.13.3
    if [[ ! -f "$SYSROOT/usr/lib/libfreetype.so.6" ]]; then
        fetch_and_extract \
            "https://download.savannah.gnu.org/releases/freetype/freetype-2.13.3.tar.xz" \
            "freetype-2.13.3.tar.xz" \
            "freetype-2.13.3"
        echo "[SYSROOT] Configurando y compilando freetype 2.13.3..."
        meson setup "$BUILD_DIR/freetype-build" "$SRC_GFX/freetype-2.13.3" \
            --cross-file "$SYSROOT/meson-cross.ini" \
            --prefix=/usr --libdir=lib --buildtype=release \
            -Dzlib=enabled -Dpng=enabled -Dbzip2=disabled -Dbrotli=disabled \
            -Dharfbuzz=disabled -Dtests=disabled
        ninja -C "$BUILD_DIR/freetype-build"
        DESTDIR="$SYSROOT" ninja -C "$BUILD_DIR/freetype-build" install
    fi
    if [[ -f "$SYSROOT/usr/lib/libfreetype.so.6" ]]; then
        cp -L "$SYSROOT/usr/lib/libfreetype.so.6" "$USER_DIR/libs/libfreetype.so.6"
        strip --strip-unneeded "$USER_DIR/libs/libfreetype.so.6" 2>/dev/null || true
    fi

    # fribidi 1.0.16
    if [[ ! -f "$SYSROOT/usr/lib/libfribidi.so.0" ]]; then
        fetch_and_extract \
            "https://github.com/fribidi/fribidi/releases/download/v1.0.16/fribidi-1.0.16.tar.xz" \
            "fribidi-1.0.16.tar.xz" \
            "fribidi-1.0.16"
        echo "[SYSROOT] Configurando y compilando fribidi 1.0.16..."
        meson setup "$BUILD_DIR/fribidi-build" "$SRC_GFX/fribidi-1.0.16" \
            --cross-file "$SYSROOT/meson-cross.ini" \
            --prefix=/usr --libdir=lib --buildtype=release \
            -Ddocs=false -Dtests=false -Dbin=false
        ninja -C "$BUILD_DIR/fribidi-build"
        DESTDIR="$SYSROOT" ninja -C "$BUILD_DIR/fribidi-build" install
    fi
    if [[ -f "$SYSROOT/usr/lib/libfribidi.so.0" ]]; then
        cp -L "$SYSROOT/usr/lib/libfribidi.so.0" "$USER_DIR/libs/libfribidi.so.0"
        strip --strip-unneeded "$USER_DIR/libs/libfribidi.so.0" 2>/dev/null || true
    fi

    # harfbuzz 10.4.0
    if [[ ! -f "$SYSROOT/usr/lib/libharfbuzz.so.0" ]]; then
        fetch_and_extract \
            "https://github.com/harfbuzz/harfbuzz/releases/download/10.4.0/harfbuzz-10.4.0.tar.xz" \
            "harfbuzz-10.4.0.tar.xz" \
            "harfbuzz-10.4.0"
        echo "[SYSROOT] Configurando y compilando harfbuzz 10.4.0..."
        meson setup "$BUILD_DIR/harfbuzz-build" "$SRC_GFX/harfbuzz-10.4.0" \
            --cross-file "$SYSROOT/meson-cross.ini" \
            --prefix=/usr --libdir=lib --buildtype=release \
            -Dfreetype=enabled -Dglib=enabled -Dgobject=enabled \
            -Dcairo=disabled -Dicu=disabled -Dgraphite=disabled \
            -Dgraphite2=disabled -Dtests=disabled -Ddocs=disabled \
            -Dutilities=disabled -Dintrospection=disabled
        ninja -C "$BUILD_DIR/harfbuzz-build"
        DESTDIR="$SYSROOT" ninja -C "$BUILD_DIR/harfbuzz-build" install
    fi
    if [[ -f "$SYSROOT/usr/lib/libharfbuzz.so.0" ]]; then
        cp -L "$SYSROOT/usr/lib/libharfbuzz.so.0" "$USER_DIR/libs/libharfbuzz.so.0"
        strip --strip-unneeded "$USER_DIR/libs/libharfbuzz.so.0" 2>/dev/null || true
    fi

    # fontconfig 2.16.0 (gperf 3.3 compatible)
    if [[ ! -f "$SYSROOT/usr/lib/libfontconfig.so.1" ]]; then
        fetch_and_extract \
            "https://gitlab.freedesktop.org/api/v4/projects/890/packages/generic/fontconfig/2.16.0/fontconfig-2.16.0.tar.xz" \
            "fontconfig-2.16.0.tar.xz" \
            "fontconfig-2.16.0"
        echo "[SYSROOT] Configurando y compilando fontconfig 2.16.0..."
        meson setup "$BUILD_DIR/fontconfig-build" "$SRC_GFX/fontconfig-2.16.0" \
            --cross-file "$SYSROOT/meson-cross.ini" \
            --prefix=/usr --libdir=lib --buildtype=release \
            -Ddoc=disabled -Dtests=disabled -Dtools=disabled -Dnls=disabled -Dcache-build=disabled
        ninja -C "$BUILD_DIR/fontconfig-build"
        DESTDIR="$SYSROOT" ninja -C "$BUILD_DIR/fontconfig-build" install
    fi
    if [[ -f "$SYSROOT/usr/lib/libfontconfig.so.1" ]]; then
        cp -L "$SYSROOT/usr/lib/libfontconfig.so.1" "$USER_DIR/libs/libfontconfig.so.1"
        strip --strip-unneeded "$USER_DIR/libs/libfontconfig.so.1" 2>/dev/null || true
    fi
    if [[ -f "$SYSROOT/usr/lib/libexpat.so.1" ]]; then
        cp -L "$SYSROOT/usr/lib/libexpat.so.1" "$USER_DIR/libs/libexpat.so.1"
        strip --strip-unneeded "$USER_DIR/libs/libexpat.so.1" 2>/dev/null || true
    fi

    # cairo 1.18.4 (with Fontconfig + FreeType + PNG enabled)
    if [[ ! -f "$SYSROOT/usr/lib/libcairo.so.2" || ! -f "$SYSROOT/usr/include/cairo/cairo-ft.h" ]] || ! grep -q "CAIRO_HAS_FC_FONT 1" "$SYSROOT/usr/include/cairo/cairo-features.h" 2>/dev/null; then
        fetch_and_extract \
            "https://www.cairographics.org/releases/cairo-1.18.4.tar.xz" \
            "cairo-1.18.4.tar.xz" \
            "cairo-1.18.4"
        echo "[SYSROOT] Configurando y compilando cairo 1.18.4 (con Fontconfig+FreeType+PNG)..."
        rm -rf "$BUILD_DIR/cairo-build"
        meson setup "$BUILD_DIR/cairo-build" "$SRC_GFX/cairo-1.18.4" \
            --cross-file "$SYSROOT/meson-cross.ini" \
            --prefix=/usr --libdir=lib --buildtype=release \
            -Dfontconfig=enabled -Dfreetype=enabled -Dpng=enabled \
            -Dxcb=disabled -Dxlib=disabled -Dglib=enabled \
            -Dtests=disabled -Dspectre=disabled -Dsymbol-lookup=disabled \
            -Dzlib=enabled
        ninja -C "$BUILD_DIR/cairo-build"
        DESTDIR="$SYSROOT" ninja -C "$BUILD_DIR/cairo-build" install
    fi
    for so in libcairo.so.2 libcairo-gobject.so.2; do
        if [[ -f "$SYSROOT/usr/lib/$so" ]]; then
            cp -L "$SYSROOT/usr/lib/$so" "$USER_DIR/libs/$so"
            strip --strip-unneeded "$USER_DIR/libs/$so" 2>/dev/null || true
        fi
    done

    # pango 1.56.3
    if [[ ! -f "$SYSROOT/usr/lib/libpangocairo-1.0.so.0" ]]; then
        fetch_and_extract \
            "https://download.gnome.org/sources/pango/1.56/pango-1.56.3.tar.xz" \
            "pango-1.56.3.tar.xz" \
            "pango-1.56.3"
        echo "[SYSROOT] Configurando y compilando pango 1.56.3..."
        rm -rf "$BUILD_DIR/pango-build"
        meson setup "$BUILD_DIR/pango-build" "$SRC_GFX/pango-1.56.3" \
            --cross-file "$SYSROOT/meson-cross.ini" \
            --prefix=/usr --libdir=lib --buildtype=release \
            -Dintrospection=disabled -Ddocumentation=false \
            -Dbuild-testsuite=false -Dbuild-examples=false \
            -Dxft=disabled -Dlibthai=disabled -Dsysprof=disabled \
            -Dfontconfig=enabled -Dfreetype=enabled -Dcairo=enabled
        ninja -C "$BUILD_DIR/pango-build"
        DESTDIR="$SYSROOT" ninja -C "$BUILD_DIR/pango-build" install
    fi
    for so in libpango-1.0.so.0 libpangoft2-1.0.so.0 libpangocairo-1.0.so.0; do
        if [[ -f "$SYSROOT/usr/lib/$so" ]]; then
            cp -L "$SYSROOT/usr/lib/$so" "$USER_DIR/libs/$so"
            strip --strip-unneeded "$USER_DIR/libs/$so" 2>/dev/null || true
        fi
    done

    # gdk-pixbuf 2.42.12 (builtin PNG loader)
    if [[ ! -f "$SYSROOT/usr/lib/libgdk_pixbuf-2.0.so.0" ]]; then
        fetch_and_extract \
            "https://download.gnome.org/sources/gdk-pixbuf/2.42/gdk-pixbuf-2.42.12.tar.xz" \
            "gdk-pixbuf-2.42.12.tar.xz" \
            "gdk-pixbuf-2.42.12"
        echo "[SYSROOT] Configurando y compilando gdk-pixbuf 2.42.12..."
        rm -rf "$BUILD_DIR/gdk-pixbuf-build"
        meson setup "$BUILD_DIR/gdk-pixbuf-build" "$SRC_GFX/gdk-pixbuf-2.42.12" \
            --cross-file "$SYSROOT/meson-cross.ini" \
            --prefix=/usr --libdir=lib --buildtype=release \
            -Dpng=enabled -Djpeg=disabled -Dtiff=disabled -Dgif=disabled -Dothers=disabled \
            -Dbuiltin_loaders=png -Dintrospection=disabled -Dgtk_doc=false \
            -Dman=false -Dtests=false -Dinstalled_tests=false -Dgio_sniffing=false
        ninja -C "$BUILD_DIR/gdk-pixbuf-build"
        DESTDIR="$SYSROOT" ninja -C "$BUILD_DIR/gdk-pixbuf-build" install
    fi
    if [[ -f "$SYSROOT/usr/lib/libgdk_pixbuf-2.0.so.0" ]]; then
        cp -L "$SYSROOT/usr/lib/libgdk_pixbuf-2.0.so.0" "$USER_DIR/libs/libgdk_pixbuf-2.0.so.0"
        strip --strip-unneeded "$USER_DIR/libs/libgdk_pixbuf-2.0.so.0" 2>/dev/null || true
    fi

    # atk 2.38.0
    if [[ ! -f "$SYSROOT/usr/lib/libatk-1.0.so.0" ]]; then
        fetch_and_extract \
            "https://download.gnome.org/sources/atk/2.38/atk-2.38.0.tar.xz" \
            "atk-2.38.0.tar.xz" \
            "atk-2.38.0"
        echo "[SYSROOT] Configurando y compilando atk 2.38.0..."
        rm -rf "$BUILD_DIR/atk-build"
        meson setup "$BUILD_DIR/atk-build" "$SRC_GFX/atk-2.38.0" \
            --cross-file "$SYSROOT/meson-cross.ini" \
            --prefix=/usr --libdir=lib --buildtype=release \
            -Dintrospection=false -Ddocs=false
        ninja -C "$BUILD_DIR/atk-build"
        DESTDIR="$SYSROOT" ninja -C "$BUILD_DIR/atk-build" install
    fi
    if [[ -f "$SYSROOT/usr/lib/libatk-1.0.so.0" ]]; then
        cp -L "$SYSROOT/usr/lib/libatk-1.0.so.0" "$USER_DIR/libs/libatk-1.0.so.0"
        strip --strip-unneeded "$USER_DIR/libs/libatk-1.0.so.0" 2>/dev/null || true
    fi

    # libxkbcommon 1.7.0
    if [[ ! -f "$SYSROOT/usr/lib/libxkbcommon.so.0" ]]; then
        fetch_and_extract \
            "https://xkbcommon.org/download/libxkbcommon-1.7.0.tar.xz" \
            "libxkbcommon-1.7.0.tar.xz" \
            "libxkbcommon-1.7.0"
        echo "[SYSROOT] Configurando y compilando libxkbcommon 1.7.0..."
        rm -rf "$BUILD_DIR/libxkbcommon-build"
        meson setup "$BUILD_DIR/libxkbcommon-build" "$SRC_GFX/libxkbcommon-1.7.0" \
            --cross-file "$SYSROOT/meson-cross.ini" \
            --prefix=/usr --libdir=lib --buildtype=release \
            -Denable-x11=false -Denable-wayland=false -Denable-docs=false \
            -Denable-tools=false -Denable-bash-completion=false -Denable-xkbregistry=false
        ninja -C "$BUILD_DIR/libxkbcommon-build"
        DESTDIR="$SYSROOT" ninja -C "$BUILD_DIR/libxkbcommon-build" install
    fi
    if [[ -f "$SYSROOT/usr/lib/libxkbcommon.so.0" ]]; then
        cp -L "$SYSROOT/usr/lib/libxkbcommon.so.0" "$USER_DIR/libs/libxkbcommon.so.0"
        strip --strip-unneeded "$USER_DIR/libs/libxkbcommon.so.0" 2>/dev/null || true
    fi

    # wayland-protocols 1.45 (required by libxfce4ui >= 1.45)
    if ! grep -q "Version: 1.45" "$SYSROOT/usr/share/pkgconfig/wayland-protocols.pc" 2>/dev/null; then
        fetch_and_extract \
            "https://gitlab.freedesktop.org/wayland/wayland-protocols/-/releases/1.45/downloads/wayland-protocols-1.45.tar.xz" \
            "wayland-protocols-1.45.tar.xz" \
            "wayland-protocols-1.45"
        echo "[SYSROOT] Configurando e instalando wayland-protocols 1.45..."
        rm -rf "$BUILD_DIR/wayland-protocols-build"
        meson setup "$BUILD_DIR/wayland-protocols-build" "$SRC_GFX/wayland-protocols-1.45" \
            --cross-file "$SYSROOT/meson-cross.ini" \
            --prefix=/usr --buildtype=release -Dtests=false
        ninja -C "$BUILD_DIR/wayland-protocols-build"
        DESTDIR="$SYSROOT" ninja -C "$BUILD_DIR/wayland-protocols-build" install
    fi

    # libepoxy 1.5.10 (EGL header-only dlopen dispatch for GTK3 Wayland)
    if [[ ! -f "$SYSROOT/usr/lib/libepoxy.so.0" ]]; then
        fetch_and_extract \
            "https://github.com/anholt/libepoxy/archive/refs/tags/1.5.10.tar.gz" \
            "libepoxy-1.5.10.tar.gz" \
            "libepoxy-1.5.10"
        echo "[SYSROOT] Configurando y compilando libepoxy 1.5.10..."
        rm -rf "$BUILD_DIR/libepoxy-build"
        meson setup "$BUILD_DIR/libepoxy-build" "$SRC_GFX/libepoxy-1.5.10" \
            --cross-file "$SYSROOT/meson-cross.ini" \
            --prefix=/usr --libdir=lib --buildtype=release \
            -Degl=yes -Dglx=no -Dx11=false -Dtests=false -Ddocs=false
        ninja -C "$BUILD_DIR/libepoxy-build"
        DESTDIR="$SYSROOT" ninja -C "$BUILD_DIR/libepoxy-build" install
    fi
    if [[ -f "$SYSROOT/usr/lib/libepoxy.so.0" ]]; then
        cp -L "$SYSROOT/usr/lib/libepoxy.so.0" "$USER_DIR/libs/libepoxy.so.0"
        strip --strip-unneeded "$USER_DIR/libs/libepoxy.so.0" 2>/dev/null || true
    fi

    # GTK 3.24.53 (Wayland backend only) from ../refs/gtk-3-24
    GTK3_SRC="/home/pep/Projects/refs/gtk-3-24"
    GTK3_BUILD="$BUILD_DIR/gtk3-build"
    if [[ -d "$GTK3_SRC" && -f "$SYSROOT/usr/lib/libpangocairo-1.0.so.0" && -f "$SYSROOT/usr/lib/libepoxy.so.0" ]]; then
        if [[ ! -f "$SYSROOT/usr/lib/libgtk-3.so.0" ]]; then
            echo "[SYSROOT] Configurando y compilando GTK 3.24 (Wayland) desde $GTK3_SRC..."
            rm -rf "$GTK3_BUILD"
            meson setup "$GTK3_BUILD" "$GTK3_SRC" \
                --cross-file "$SYSROOT/meson-cross.ini" \
                --prefix=/usr --libdir=lib --buildtype=release \
                -Dx11_backend=false -Dwayland_backend=true -Dbroadway_backend=false \
                -Dprint_backends=file -Dcolord=no \
                -Dcloudproviders=false -Dprofiler=false -Dtracker3=false \
                -Dintrospection=false -Dgtk_doc=false -Dman=false \
                -Ddemos=false -Dexamples=false -Dtests=false -Dinstalled_tests=false \
                -Dbuiltin_immodules=backend
            ninja -C "$GTK3_BUILD"
            DESTDIR="$SYSROOT" ninja -C "$GTK3_BUILD" install
        fi
        for so in libgdk-3.so.0 libgtk-3.so.0; do
            if [[ -f "$SYSROOT/usr/lib/$so" ]]; then
                cp -L "$SYSROOT/usr/lib/$so" "$USER_DIR/libs/$so"
                strip --strip-unneeded "$USER_DIR/libs/$so" 2>/dev/null || true
            fi
        done
        if [[ -f "$SYSROOT/usr/lib/libgtk-3.so.0" ]]; then
            echo "[SYSROOT] Compilando gtk3_test.elf..."
            GTK3_CFLAGS=$(PKG_CONFIG_SYSROOT_DIR="$SYSROOT" PKG_CONFIG_LIBDIR="$SYSROOT/usr/lib/pkgconfig:$SYSROOT/usr/share/pkgconfig" pkg-config --cflags gtk+-3.0)
            GTK3_LIBS=$(PKG_CONFIG_SYSROOT_DIR="$SYSROOT" PKG_CONFIG_LIBDIR="$SYSROOT/usr/lib/pkgconfig:$SYSROOT/usr/share/pkgconfig" pkg-config --libs gtk+-3.0)
            "$ROOT_DIR/scripts/roket-musl-cc" -O2 -fPIE -pie $GTK3_CFLAGS \
                "$ROOT_DIR/userland/tests/linux/gtk3_test.c" \
                -Wl,-rpath-link,"$SYSROOT/usr/lib" \
                $GTK3_LIBS -lc \
                -o "$USER_DIR/gtk3_test.elf"

            echo "[SYSROOT] Compilando roket-compositor.elf, roket-panel.elf y gtk_window_demo.elf..."
            XDG_GEN="$BUILD_DIR/xdg-shell-gen"
            mkdir -p "$XDG_GEN"
            XDG_XML="$SYSROOT/usr/share/wayland-protocols/stable/xdg-shell/xdg-shell.xml"
            LAYER_XML="/home/pep/Projects/refs/labwc/protocols/wlr-layer-shell-unstable-v1.xml"
            wayland-scanner server-header "$XDG_XML" "$XDG_GEN/xdg-shell-server-protocol.h"
            wayland-scanner client-header "$XDG_XML" "$XDG_GEN/xdg-shell-client-protocol.h"
            wayland-scanner private-code "$XDG_XML" "$XDG_GEN/xdg-shell-protocol.c"
            wayland-scanner server-header "$LAYER_XML" "$XDG_GEN/wlr-layer-shell-unstable-v1-server-protocol.h"
            wayland-scanner client-header "$LAYER_XML" "$XDG_GEN/wlr-layer-shell-unstable-v1-client-protocol.h"
            wayland-scanner private-code "$LAYER_XML" "$XDG_GEN/wlr-layer-shell-unstable-v1-protocol.c"

            WLS_CFLAGS=$(PKG_CONFIG_SYSROOT_DIR="$SYSROOT" PKG_CONFIG_LIBDIR="$SYSROOT/usr/lib/pkgconfig:$SYSROOT/usr/share/pkgconfig" pkg-config --cflags wayland-server xkbcommon)
            WLS_LIBS=$(PKG_CONFIG_SYSROOT_DIR="$SYSROOT" PKG_CONFIG_LIBDIR="$SYSROOT/usr/lib/pkgconfig:$SYSROOT/usr/share/pkgconfig" pkg-config --libs wayland-server xkbcommon)
            "$ROOT_DIR/scripts/roket-musl-cc" -O2 -fPIE -pie -I"$XDG_GEN" $WLS_CFLAGS \
                "$ROOT_DIR/userland/desktop/roket_compositor.c" \
                "$XDG_GEN/xdg-shell-protocol.c" \
                "$XDG_GEN/wlr-layer-shell-unstable-v1-protocol.c" \
                -Wl,-rpath-link,"$SYSROOT/usr/lib" \
                $WLS_LIBS -lc \
                -o "$USER_DIR/roket-compositor.elf"

            WLC_CFLAGS=$(PKG_CONFIG_SYSROOT_DIR="$SYSROOT" PKG_CONFIG_LIBDIR="$SYSROOT/usr/lib/pkgconfig:$SYSROOT/usr/share/pkgconfig" pkg-config --cflags wayland-client)
            WLC_LIBS=$(PKG_CONFIG_SYSROOT_DIR="$SYSROOT" PKG_CONFIG_LIBDIR="$SYSROOT/usr/lib/pkgconfig:$SYSROOT/usr/share/pkgconfig" pkg-config --libs wayland-client)
            "$ROOT_DIR/scripts/roket-musl-cc" -O2 -fPIE -pie -I"$XDG_GEN" $WLC_CFLAGS \
                "$ROOT_DIR/userland/desktop/roket_panel.c" \
                "$XDG_GEN/xdg-shell-protocol.c" \
                "$XDG_GEN/wlr-layer-shell-unstable-v1-protocol.c" \
                -Wl,-rpath-link,"$SYSROOT/usr/lib" \
                $WLC_LIBS -lc \
                -o "$USER_DIR/roket-panel.elf"

            "$ROOT_DIR/scripts/roket-musl-cc" -O2 -fPIE -pie $GTK3_CFLAGS \
                "$ROOT_DIR/userland/desktop/gtk_window_demo.c" \
                -Wl,-rpath-link,"$SYSROOT/usr/lib" \
                $GTK3_LIBS -lc \
                -o "$USER_DIR/gtk_window_demo.elf"

            if [[ -f "$SYSROOT/usr/lib/libxfconf-0.so.3" && -f "$USER_DIR/roket-compositor.elf" ]]; then
                echo "[SYSROOT] Compilando roket-session.elf..."
                RS_CFLAGS=$(PKG_CONFIG_SYSROOT_DIR="$SYSROOT" PKG_CONFIG_LIBDIR="$SYSROOT/usr/lib/pkgconfig:$SYSROOT/usr/share/pkgconfig" pkg-config --cflags libxfconf-0 glib-2.0 gobject-2.0 gio-2.0)
                RS_LIBS=$(PKG_CONFIG_SYSROOT_DIR="$SYSROOT" PKG_CONFIG_LIBDIR="$SYSROOT/usr/lib/pkgconfig:$SYSROOT/usr/share/pkgconfig" pkg-config --libs libxfconf-0 glib-2.0 gobject-2.0 gio-2.0)
                "$ROOT_DIR/scripts/roket-musl-cc" -O2 -fPIE -pie $RS_CFLAGS \
                    "$ROOT_DIR/userland/desktop/roket_session.c" \
                    -Wl,-rpath-link,"$SYSROOT/usr/lib" \
                    $RS_LIBS -lc \
                    -o "$USER_DIR/roket-session.elf"
            fi
        fi
    fi

    # libxfce4ui 4.21.12-dev (Wayland/GTK3) from ../refs/libxfce4ui
    XFCE4UI_SRC="/home/pep/Projects/refs/libxfce4ui"
    XFCE4UI_BUILD="$BUILD_DIR/libxfce4ui-build"
    if [[ -d "$XFCE4UI_SRC" && -f "$SYSROOT/usr/lib/libgtk-3.so.0" && -f "$SYSROOT/usr/lib/libxfconf-0.so.3" ]]; then
        if [[ ! -f "$SYSROOT/usr/lib/libxfce4ui-2.so.0" ]]; then
            echo "[SYSROOT] Configurando y compilando libxfce4ui upstream desde $XFCE4UI_SRC..."
            rm -rf "$XFCE4UI_BUILD"
            meson setup "$XFCE4UI_BUILD" "$XFCE4UI_SRC" \
                --cross-file "$SYSROOT/meson-cross.ini" \
                --prefix=/usr --libdir=lib --buildtype=release \
                -Dx11=disabled -Dwayland=enabled -Dsession-management=disabled \
                -Dlibgtop=disabled -Depoxy=disabled -Dgudev=disabled \
                -Dintrospection=false -Dvala=disabled -Dgtk-doc=false \
                -Dvisibility=false -Dkeyboard-library=true
            ninja -C "$XFCE4UI_BUILD"
            DESTDIR="$SYSROOT" ninja -C "$XFCE4UI_BUILD" install
        fi
        for so in libxfce4ui-2.so.0 libxfce4kbd-private-3.so.0; do
            if [[ -f "$SYSROOT/usr/lib/$so" ]]; then
                cp -L "$SYSROOT/usr/lib/$so" "$USER_DIR/libs/$so"
                strip --strip-unneeded "$USER_DIR/libs/$so" 2>/dev/null || true
            fi
        done
        if [[ -f "$SYSROOT/usr/bin/xfce4-about" ]]; then
            cp -f "$SYSROOT/usr/bin/xfce4-about" "$USER_DIR/xfce4-about.elf"
            strip --strip-unneeded "$USER_DIR/xfce4-about.elf" 2>/dev/null || true
        fi
        if [[ -f "$SYSROOT/usr/lib/libxfce4ui-2.so.0" ]]; then
            echo "[SYSROOT] Compilando xfce4ui_test.elf..."
            XUI_CFLAGS=$(PKG_CONFIG_SYSROOT_DIR="$SYSROOT" PKG_CONFIG_LIBDIR="$SYSROOT/usr/lib/pkgconfig:$SYSROOT/usr/share/pkgconfig" pkg-config --cflags libxfce4ui-2 gtk+-3.0)
            XUI_LIBS=$(PKG_CONFIG_SYSROOT_DIR="$SYSROOT" PKG_CONFIG_LIBDIR="$SYSROOT/usr/lib/pkgconfig:$SYSROOT/usr/share/pkgconfig" pkg-config --libs libxfce4ui-2 gtk+-3.0)
            "$ROOT_DIR/scripts/roket-musl-cc" -O2 -fPIE -pie $XUI_CFLAGS \
                "$ROOT_DIR/userland/tests/linux/xfce4ui_test.c" \
                -Wl,-rpath-link,"$SYSROOT/usr/lib" \
                $XUI_LIBS -lc \
                -o "$USER_DIR/xfce4ui_test.elf"
        fi
    fi

    # Thunar (XFCE file manager, Wayland/GTK3) from ../refs/thunar
    THUNAR_SRC="/home/pep/Projects/refs/thunar"
    THUNAR_BUILD="$BUILD_DIR/thunar-build"
    if [[ -d "$THUNAR_SRC" && -f "$SYSROOT/usr/lib/libxfce4ui-2.so.0" ]]; then
        if [[ ! -f "$SYSROOT/usr/bin/thunar" ]]; then
            echo "[SYSROOT] Configurando y compilando Thunar upstream desde $THUNAR_SRC..."
            rm -rf "$THUNAR_BUILD"
            meson setup "$THUNAR_BUILD" "$THUNAR_SRC" \
                --cross-file "$SYSROOT/meson-cross.ini" \
                --prefix=/usr --libdir=lib --buildtype=release \
                -Dx11=disabled -Dsession-management=disabled -Dgio-unix=enabled \
                -Dgudev=disabled -Dlibcanberra=disabled -Dlibnotify=disabled \
                -Dpolkit=disabled -Dterminal=disabled \
                -Dthunar-apr=disabled -Dthunar-sbr=disabled -Dthunar-tpa=disabled \
                -Dthunar-wallpaper=disabled -Dgexiv2=disabled -Dpcre2=disabled \
                -Dintrospection=false -Dgtk-doc=false -Dvisibility=false -Dtests=false
            ninja -C "$THUNAR_BUILD" thunarx/libthunarx-3.so.0 thunar/thunar
            mkdir -p "$SYSROOT/usr/bin" "$SYSROOT/usr/lib"
            cp -f "$THUNAR_BUILD/thunar/thunar" "$SYSROOT/usr/bin/thunar"
            cp -f "$THUNAR_BUILD/thunarx/libthunarx-3.so.0.0.0" "$SYSROOT/usr/lib/libthunarx-3.so.0.0.0"
            ln -sf libthunarx-3.so.0.0.0 "$SYSROOT/usr/lib/libthunarx-3.so.0"
            ln -sf libthunarx-3.so.0 "$SYSROOT/usr/lib/libthunarx-3.so"
        fi
        if [[ -f "$SYSROOT/usr/lib/libthunarx-3.so.0" ]]; then
            cp -L "$SYSROOT/usr/lib/libthunarx-3.so.0" "$USER_DIR/libs/libthunarx-3.so.0"
            strip --strip-unneeded "$USER_DIR/libs/libthunarx-3.so.0" 2>/dev/null || true
        fi
        if [[ -f "$SYSROOT/usr/bin/thunar" ]]; then
            cp -f "$SYSROOT/usr/bin/thunar" "$USER_DIR/thunar.elf"
            strip --strip-unneeded "$USER_DIR/thunar.elf" 2>/dev/null || true
        fi
    fi

    if [[ -f "$SYSROOT/usr/lib/libgdk_pixbuf-2.0.so.0" && -f "$SYSROOT/usr/lib/libatk-1.0.so.0" && -f "$SYSROOT/usr/lib/libxkbcommon.so.0" && -f "$SYSROOT/usr/lib/libepoxy.so.0" ]]; then
        echo "[SYSROOT] Compilando gtk_prereqs_test.elf..."
        GTKP_CFLAGS=$(PKG_CONFIG_SYSROOT_DIR="$SYSROOT" PKG_CONFIG_LIBDIR="$SYSROOT/usr/lib/pkgconfig:$SYSROOT/usr/share/pkgconfig" pkg-config --cflags gdk-pixbuf-2.0 atk xkbcommon epoxy)
        GTKP_LIBS=$(PKG_CONFIG_SYSROOT_DIR="$SYSROOT" PKG_CONFIG_LIBDIR="$SYSROOT/usr/lib/pkgconfig:$SYSROOT/usr/share/pkgconfig" pkg-config --libs gdk-pixbuf-2.0 atk xkbcommon epoxy)
        "$ROOT_DIR/scripts/roket-musl-cc" -O2 -fPIE -pie $GTKP_CFLAGS \
            "$ROOT_DIR/userland/tests/linux/gtk_prereqs_test.c" \
            -Wl,-rpath-link,"$SYSROOT/usr/lib" \
            $GTKP_LIBS -lc \
            -o "$USER_DIR/gtk_prereqs_test.elf"
    fi

    if [[ -f "$SYSROOT/usr/lib/libpangocairo-1.0.so.0" && -f "$SYSROOT/usr/lib/libfontconfig.so.1" ]]; then
        echo "[SYSROOT] Compilando pango_test.elf..."
        PANGO_CFLAGS=$(PKG_CONFIG_SYSROOT_DIR="$SYSROOT" PKG_CONFIG_LIBDIR="$SYSROOT/usr/lib/pkgconfig" pkg-config --cflags pangocairo fontconfig cairo)
        PANGO_LIBS=$(PKG_CONFIG_SYSROOT_DIR="$SYSROOT" PKG_CONFIG_LIBDIR="$SYSROOT/usr/lib/pkgconfig" pkg-config --libs pangocairo fontconfig cairo)
        "$ROOT_DIR/scripts/roket-musl-cc" -O2 -fPIE -pie $PANGO_CFLAGS \
            "$ROOT_DIR/userland/tests/linux/pango_test.c" \
            -Wl,-rpath-link,"$SYSROOT/usr/lib" \
            $PANGO_LIBS -lc \
            -o "$USER_DIR/pango_test.elf"
    fi

    if [[ -f "$SYSROOT/usr/lib/libharfbuzz.so.0" && -f "$SYSROOT/usr/lib/libfreetype.so.6" && -f "$SYSROOT/usr/include/cairo/cairo-ft.h" ]]; then
        echo "[SYSROOT] Compilando text_stack_test.elf..."
        TXT_CFLAGS=$(PKG_CONFIG_SYSROOT_DIR="$SYSROOT" PKG_CONFIG_LIBDIR="$SYSROOT/usr/lib/pkgconfig" pkg-config --cflags freetype2 harfbuzz fribidi libpng cairo)
        TXT_LIBS=$(PKG_CONFIG_SYSROOT_DIR="$SYSROOT" PKG_CONFIG_LIBDIR="$SYSROOT/usr/lib/pkgconfig" pkg-config --libs freetype2 harfbuzz fribidi libpng cairo)
        "$ROOT_DIR/scripts/roket-musl-cc" -O2 -fPIE -pie $TXT_CFLAGS \
            "$ROOT_DIR/userland/tests/linux/text_stack_test.c" \
            -Wl,-rpath-link,"$SYSROOT/usr/lib" \
            $TXT_LIBS -lc \
            -o "$USER_DIR/text_stack_test.elf"
    fi

    if [[ -f "$SYSROOT/usr/lib/libcairo.so.2" && -f "$SYSROOT/usr/lib/libwayland-client.so.0" ]]; then
        echo "[SYSROOT] Compilando gfx_stack_test.elf..."
        GFX_CFLAGS=$(PKG_CONFIG_SYSROOT_DIR="$SYSROOT" PKG_CONFIG_LIBDIR="$SYSROOT/usr/lib/pkgconfig" pkg-config --cflags cairo pixman-1 wayland-client)
        GFX_LIBS=$(PKG_CONFIG_SYSROOT_DIR="$SYSROOT" PKG_CONFIG_LIBDIR="$SYSROOT/usr/lib/pkgconfig" pkg-config --libs cairo pixman-1 wayland-client)
        "$ROOT_DIR/scripts/roket-musl-cc" -O2 -fPIE -pie $GFX_CFLAGS \
            "$ROOT_DIR/userland/tests/linux/gfx_stack_test.c" \
            -Wl,-rpath-link,"$SYSROOT/usr/lib" \
            $GFX_LIBS -lc \
            -o "$USER_DIR/gfx_stack_test.elf"
    fi
fi

# 10. Compilar test dinámico libseat_test.elf
echo "[SYSROOT] Compilando libseat_test.elf..."
gcc "${MUSL_CFLAGS[@]}" -fPIE -pie \
    "${MUSL_LDFLAGS[@]}" \
    "$SYSROOT/usr/lib/Scrt1.o" "$SYSROOT/usr/lib/crti.o" \
    "$ROOT_DIR/userland/tests/linux/libseat_test.c" \
    "$SYSROOT/usr/lib/crtn.o" \
    -lseat -lc \
    -o "$USER_DIR/libseat_test.elf"

echo "[SYSROOT] OK: $SYSROOT (musl + libseat.so.1 + seatd-upstream.elf + libseat_test.elf)"
