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

# 4. Compilar test dinámico libseat_test.elf
echo "[SYSROOT] Compilando libseat_test.elf..."
gcc "${MUSL_CFLAGS[@]}" -fPIE -pie \
    "${MUSL_LDFLAGS[@]}" \
    "$SYSROOT/usr/lib/Scrt1.o" "$SYSROOT/usr/lib/crti.o" \
    "$ROOT_DIR/userland/tests/linux/libseat_test.c" \
    "$SYSROOT/usr/lib/crtn.o" \
    -lseat -lc \
    -o "$USER_DIR/libseat_test.elf"

echo "[SYSROOT] OK: $SYSROOT (musl + libseat.so.1 + seatd-upstream.elf + libseat_test.elf)"
