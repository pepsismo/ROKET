#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BUILD_DIR="$ROOT_DIR/build"
LIMINE_DIR="$BUILD_DIR/limine"
LIMINE_BRANCH="v9.x-binary"

PROFILE="debug"
CARGO_PROFILE_FLAG=""
BUILD_ISO="auto"

for arg in "$@"; do
    case "$arg" in
        --release)
            PROFILE="release"
            CARGO_PROFILE_FLAG="--release"
            ;;
        --iso)
            BUILD_ISO="required"
            ;;
        --uefi-only)
            BUILD_ISO="no"
            ;;
        *)
            echo "Uso: $0 [--release] [--iso|--uefi-only]" >&2
            exit 2
            ;;
    esac
done

echo "[BUILD] Compilando roket-kernel ($PROFILE)..."
cargo build --manifest-path "$ROOT_DIR/Cargo.toml" \
    --target x86_64-unknown-none \
    -p roket-kernel \
    $CARGO_PROFILE_FLAG

KERNEL_ELF="$ROOT_DIR/target/x86_64-unknown-none/$PROFILE/roket-kernel"
if [[ ! -f "$KERNEL_ELF" ]]; then
    echo "[BUILD] ERROR: no se encontró el ELF en $KERNEL_ELF" >&2
    exit 1
fi

USER_LINUX_DIR="$BUILD_DIR/userland"
USER_HELLO_ELF="$USER_LINUX_DIR/hello.elf"
USER_C_APP_ELF="$USER_LINUX_DIR/c_app.elf"
USER_SH_ELF="$USER_LINUX_DIR/roket-sh.elf"
USER_FB_DEMO_ELF="$USER_LINUX_DIR/fb_demo.elf"
USER_LIBROKET_SO="$USER_LINUX_DIR/libroket.so"
USER_LD_ROKET_SO="$USER_LINUX_DIR/ld-roket.so"
USER_DYN_APP_ELF="$USER_LINUX_DIR/dyn_app.elf"
USER_NET_OPTS_ELF="$USER_LINUX_DIR/net_opts.elf"
USER_WIN_EXE="$USER_LINUX_DIR/hello_win.exe"
USER_WIN32_EXE="$USER_LINUX_DIR/win32_app.exe"
USER_ROKET_EXT_DLL="$USER_LINUX_DIR/roket_ext.dll"
USER_WIN_GFX_EXE="$USER_LINUX_DIR/win_gfx.exe"
USER_WIN_NET_EXE="$USER_LINUX_DIR/win_net.exe"
USER_MAC_BIN="$USER_LINUX_DIR/hello_mac.macho"
USER_MAC_DYLIB="$USER_LINUX_DIR/libroket.dylib"
USER_MAC_C_BIN="$USER_LINUX_DIR/mac_app.macho"
mkdir -p "$USER_LINUX_DIR"
echo "[BUILD] Compilando binarios de prueba Linux ELF64 (hello, c_app, roket-sh, fb_demo, libroket.so, ld-roket.so, dyn_app)..."
as --64 "$ROOT_DIR/userland/tests/linux/hello.S" -o "$USER_LINUX_DIR/hello.o"
ld -m elf_x86_64 -static -z separate-code -z max-page-size=0x1000 \
    -Ttext=0x401000 "$USER_LINUX_DIR/hello.o" -o "$USER_HELLO_ELF"
gcc -O2 -nostdlib -fPIE -pie -fno-stack-protector \
    -Wl,--no-dynamic-linker -Wl,-z,separate-code -Wl,-z,max-page-size=0x1000 \
    "$ROOT_DIR/userland/tests/linux/c_app.c" -o "$USER_C_APP_ELF"
gcc -O2 -nostdlib -fno-builtin -fPIE -pie -fno-stack-protector \
    -Wl,--no-dynamic-linker -Wl,-z,separate-code -Wl,-z,max-page-size=0x1000 \
    "$ROOT_DIR/userland/tests/linux/sh.c" -o "$USER_SH_ELF"
gcc -O2 -nostdlib -fno-builtin -fPIE -pie -fno-stack-protector \
    -Wl,--no-dynamic-linker -Wl,-z,separate-code -Wl,-z,max-page-size=0x1000 \
    "$ROOT_DIR/userland/tests/linux/fb_demo.c" -o "$USER_FB_DEMO_ELF"
gcc -O2 -shared -fPIC -nostdlib -fno-builtin -fno-stack-protector \
    -Wl,--build-id=none -Wl,-soname,libroket.so -Wl,-z,norelro -Wl,-z,separate-code -Wl,-z,max-page-size=0x1000 \
    "$ROOT_DIR/userland/tests/linux/libroket.c" -o "$USER_LIBROKET_SO"
gcc -O2 -nostdlib -fno-builtin -fPIE -pie -fno-stack-protector \
    -Wl,--build-id=none -Wl,--no-dynamic-linker -Wl,-z,norelro -Wl,-z,separate-code -Wl,-z,max-page-size=0x1000 \
    "$ROOT_DIR/userland/tests/linux/ld_roket.c" -o "$USER_LD_ROKET_SO"
gcc -O2 -nostdlib -fno-builtin -fPIE -pie -fno-stack-protector \
    -Wl,--build-id=none -Wl,--dynamic-linker=/boot/ld-roket.so -Wl,-z,norelro -Wl,-z,separate-code -Wl,-z,max-page-size=0x1000 \
    "$ROOT_DIR/userland/tests/linux/dyn_app.c" -L"$USER_LINUX_DIR" -lroket -o "$USER_DYN_APP_ELF"
gcc -O2 -nostdlib -fno-builtin -fPIE -pie -fno-stack-protector \
    -Wl,--build-id=none -Wl,--no-dynamic-linker -Wl,-z,separate-code -Wl,-z,max-page-size=0x1000 \
    "$ROOT_DIR/userland/tests/linux/net_opts.c" -o "$USER_NET_OPTS_ELF"

MINGW_CC="$(command -v x86_64-w64-mingw32-gcc || echo /opt/llvm-mingw/bin/x86_64-w64-mingw32-gcc)"
MINGW_DLLTOOL="$(command -v x86_64-w64-mingw32-dlltool || echo /opt/llvm-mingw/bin/x86_64-w64-mingw32-dlltool)"
echo "[BUILD] Compilando binarios de prueba Windows PE32+ (hello_win.exe, win32_app.exe, win_gfx.exe)..."
"$MINGW_DLLTOOL" -d "$ROOT_DIR/userland/tests/windows/ntdll.def" -l "$USER_LINUX_DIR/libntdll.a"
"$MINGW_DLLTOOL" -d "$ROOT_DIR/userland/tests/windows/kernel32.def" -l "$USER_LINUX_DIR/libkernel32.a"
"$MINGW_DLLTOOL" -d "$ROOT_DIR/userland/tests/windows/user32.def" -l "$USER_LINUX_DIR/libuser32.a"
"$MINGW_DLLTOOL" -d "$ROOT_DIR/userland/tests/windows/gdi32.def" -l "$USER_LINUX_DIR/libgdi32.a"
"$MINGW_DLLTOOL" -d "$ROOT_DIR/userland/tests/windows/ws2_32.def" -l "$USER_LINUX_DIR/libws2_32.a"
"$MINGW_DLLTOOL" -d "$ROOT_DIR/userland/tests/windows/roket_ext.def" -l "$USER_LINUX_DIR/libroket_ext.a"
"$MINGW_CC" -O2 -shared -nostdlib -fno-stack-protector -e DllMain \
    -Wl,--dynamicbase \
    -o "$USER_ROKET_EXT_DLL" "$ROOT_DIR/userland/tests/windows/roket_ext.c" \
    "$USER_LINUX_DIR/libkernel32.a"
"$MINGW_CC" -O2 -nostdlib -fno-stack-protector -e _start \
    -Wl,--dynamicbase \
    -o "$USER_WIN_EXE" "$ROOT_DIR/userland/tests/windows/hello_win.c" \
    "$USER_LINUX_DIR/libntdll.a"
"$MINGW_CC" -O2 -nostdlib -fno-stack-protector -e _start \
    -Wl,--dynamicbase \
    -o "$USER_WIN32_EXE" "$ROOT_DIR/userland/tests/windows/win32_app.c" \
    "$USER_LINUX_DIR/libroket_ext.a" "$USER_LINUX_DIR/libkernel32.a"
"$MINGW_CC" -O2 -nostdlib -fno-stack-protector -e _start \
    -Wl,--dynamicbase \
    -o "$USER_WIN_GFX_EXE" "$ROOT_DIR/userland/tests/windows/win_gfx.c" \
    "$USER_LINUX_DIR/libuser32.a" "$USER_LINUX_DIR/libgdi32.a" "$USER_LINUX_DIR/libkernel32.a"
"$MINGW_CC" -O2 -nostdlib -fno-stack-protector -e _start \
    -Wl,--dynamicbase \
    -o "$USER_WIN_NET_EXE" "$ROOT_DIR/userland/tests/windows/win_net.c" \
    "$USER_LINUX_DIR/libws2_32.a" "$USER_LINUX_DIR/libkernel32.a"

echo "[BUILD] Compilando binarios de prueba macOS Mach-O 64-bit (hello_mac.macho, libroket.dylib, mac_app.macho)..."
as --64 "$ROOT_DIR/userland/tests/macos/hello_mac.S" -o "$USER_LINUX_DIR/hello_mac.o"
objcopy -O binary -j .text "$USER_LINUX_DIR/hello_mac.o" "$USER_LINUX_DIR/hello_mac.bin"
python3 "$ROOT_DIR/userland/tests/macos/pack_macho.py" "$USER_LINUX_DIR/hello_mac.bin" "$USER_MAC_BIN"
gcc -O2 -nostdlib -fno-builtin -fPIC -fno-plt -fno-stack-protector \
    -Wl,--build-id=none -Wl,-z,separate-code -Wl,-T,"$ROOT_DIR/userland/tests/macos/dylib.ld" -Wl,-z,max-page-size=0x1000 \
    "$ROOT_DIR/userland/tests/macos/libroket_mac.c" -o "$USER_LINUX_DIR/libroket_mac.elf"
python3 "$ROOT_DIR/userland/tests/macos/elf_to_macho.py" --dylib /boot/libroket.dylib \
    "$USER_LINUX_DIR/libroket_mac.elf" "$USER_MAC_DYLIB"
gcc -O2 -nostdlib -fno-builtin -fPIC -fno-plt -fno-stack-protector \
    -Wl,--build-id=none -Wl,-z,separate-code -Wl,-T,"$ROOT_DIR/userland/tests/macos/mac_app.ld" -Wl,-z,max-page-size=0x1000 \
    "$ROOT_DIR/userland/tests/macos/mac_app.c" -o "$USER_LINUX_DIR/mac_app.elf"
python3 "$ROOT_DIR/userland/tests/macos/elf_to_macho.py" --load-dylib /boot/libroket.dylib \
    "$USER_LINUX_DIR/mac_app.elf" "$USER_MAC_C_BIN"

mkdir -p "$BUILD_DIR"

if [[ ! -d "$LIMINE_DIR/.git" ]]; then
    echo "[BUILD] Descargando binarios oficiales de Limine ($LIMINE_BRANCH)..."
    git clone --depth=1 --branch "$LIMINE_BRANCH" \
        https://github.com/limine-bootloader/limine.git "$LIMINE_DIR"
fi

LIMINE_CONF="$BUILD_DIR/limine.conf"
cat > "$LIMINE_CONF" <<'EOF'
timeout: 0
serial: yes

/roket
    protocol: limine
    path: boot():/boot/roket-kernel
EOF

SYSTEM_INI="$BUILD_DIR/system.ini"
cat > "$SYSTEM_INI" <<'EOF'
[roket]
drive=C:
mount=/c
os=roket-hybrid
EOF

# 1. Imagen UEFI FAT32 (usa dosfstools + mtools; no requiere root ni xorriso)
UEFI_IMG="$BUILD_DIR/roket-uefi.img"
echo "[BUILD] Generando imagen UEFI FAT32 en $UEFI_IMG..."
rm -f "$UEFI_IMG"
dd if=/dev/zero of="$UEFI_IMG" bs=1M count=64 status=none
mkfs.fat -F 32 -n ROKET "$UEFI_IMG" >/dev/null
mmd -i "$UEFI_IMG" ::/EFI ::/EFI/BOOT ::/boot ::/boot/limine \
    ::/c ::/c/Windows ::/c/Windows/System32 "::/c/Program Files" ::/c/Users ::/c/Users/roket ::/c/Temp
mcopy -i "$UEFI_IMG" "$LIMINE_DIR/BOOTX64.EFI" ::/EFI/BOOT/BOOTX64.EFI
mcopy -i "$UEFI_IMG" "$LIMINE_CONF" ::/boot/limine/limine.conf
mcopy -i "$UEFI_IMG" "$SYSTEM_INI" ::/c/Windows/system.ini
mcopy -i "$UEFI_IMG" "$USER_ROKET_EXT_DLL" ::/c/Windows/System32/roket_ext.dll
mcopy -i "$UEFI_IMG" "$KERNEL_ELF" ::/boot/roket-kernel
mcopy -i "$UEFI_IMG" "$USER_HELLO_ELF" ::/boot/hello.elf
mcopy -i "$UEFI_IMG" "$USER_C_APP_ELF" ::/boot/c_app.elf
mcopy -i "$UEFI_IMG" "$USER_SH_ELF" ::/boot/roket-sh.elf
mcopy -i "$UEFI_IMG" "$USER_FB_DEMO_ELF" ::/boot/fb_demo.elf
mcopy -i "$UEFI_IMG" "$USER_LIBROKET_SO" ::/boot/libroket.so
mcopy -i "$UEFI_IMG" "$USER_LD_ROKET_SO" ::/boot/ld-roket.so
mcopy -i "$UEFI_IMG" "$USER_DYN_APP_ELF" ::/boot/dyn_app.elf
mcopy -i "$UEFI_IMG" "$USER_NET_OPTS_ELF" ::/boot/net_opts.elf
mcopy -i "$UEFI_IMG" "$USER_WIN_EXE" ::/boot/hello_win.exe
mcopy -i "$UEFI_IMG" "$USER_WIN32_EXE" ::/boot/win32_app.exe
mcopy -i "$UEFI_IMG" "$USER_ROKET_EXT_DLL" ::/boot/roket_ext.dll
mcopy -i "$UEFI_IMG" "$USER_WIN_GFX_EXE" ::/boot/win_gfx.exe
mcopy -i "$UEFI_IMG" "$USER_WIN_NET_EXE" ::/boot/win_net.exe
mcopy -i "$UEFI_IMG" "$USER_MAC_BIN" ::/boot/hello_mac.macho
mcopy -i "$UEFI_IMG" "$USER_MAC_DYLIB" ::/boot/libroket.dylib
mcopy -i "$UEFI_IMG" "$USER_MAC_C_BIN" ::/boot/mac_app.macho

# 2. Imagen ISO híbrida UEFI+BIOS (si xorriso está disponible o se pidió explícitamente)
if [[ "$BUILD_ISO" != "no" ]]; then
    if command -v xorriso >/dev/null 2>&1; then
        ISO_ROOT="$BUILD_DIR/iso_root"
        ISO_OUT="$BUILD_DIR/roket.iso"
        echo "[BUILD] Generando ISO híbrida en $ISO_OUT..."
        rm -rf "$ISO_ROOT" "$ISO_OUT"
        mkdir -p "$ISO_ROOT/boot/limine" "$ISO_ROOT/EFI/BOOT" \
            "$ISO_ROOT/c/Windows/System32" "$ISO_ROOT/c/Program Files" \
            "$ISO_ROOT/c/Users/roket" "$ISO_ROOT/c/Temp"

        cp "$KERNEL_ELF" "$ISO_ROOT/boot/roket-kernel"
        cp "$SYSTEM_INI" "$ISO_ROOT/c/Windows/system.ini"
        cp "$USER_ROKET_EXT_DLL" "$ISO_ROOT/c/Windows/System32/roket_ext.dll"
        # Mismos binarios de usuario que la imagen UEFI FAT32.
        cp "$USER_HELLO_ELF" "$ISO_ROOT/boot/hello.elf"
        cp "$USER_C_APP_ELF" "$ISO_ROOT/boot/c_app.elf"
        cp "$USER_SH_ELF" "$ISO_ROOT/boot/roket-sh.elf"
        cp "$USER_FB_DEMO_ELF" "$ISO_ROOT/boot/fb_demo.elf"
        cp "$USER_LIBROKET_SO" "$ISO_ROOT/boot/libroket.so"
        cp "$USER_LD_ROKET_SO" "$ISO_ROOT/boot/ld-roket.so"
        cp "$USER_DYN_APP_ELF" "$ISO_ROOT/boot/dyn_app.elf"
        cp "$USER_NET_OPTS_ELF" "$ISO_ROOT/boot/net_opts.elf"
        cp "$USER_WIN_EXE" "$ISO_ROOT/boot/hello_win.exe"
        cp "$USER_WIN32_EXE" "$ISO_ROOT/boot/win32_app.exe"
        cp "$USER_ROKET_EXT_DLL" "$ISO_ROOT/boot/roket_ext.dll"
        cp "$USER_WIN_GFX_EXE" "$ISO_ROOT/boot/win_gfx.exe"
        cp "$USER_WIN_NET_EXE" "$ISO_ROOT/boot/win_net.exe"
        cp "$USER_MAC_BIN" "$ISO_ROOT/boot/hello_mac.macho"
        cp "$USER_MAC_DYLIB" "$ISO_ROOT/boot/libroket.dylib"
        cp "$USER_MAC_C_BIN" "$ISO_ROOT/boot/mac_app.macho"
        cp "$LIMINE_CONF" "$ISO_ROOT/boot/limine/limine.conf"
        cp "$LIMINE_DIR/limine-bios.sys" "$ISO_ROOT/boot/limine/"
        cp "$LIMINE_DIR/limine-bios-cd.bin" "$ISO_ROOT/boot/limine/"
        cp "$LIMINE_DIR/limine-uefi-cd.bin" "$ISO_ROOT/boot/limine/"
        cp "$LIMINE_DIR/BOOTX64.EFI" "$ISO_ROOT/EFI/BOOT/"

        xorriso -as mkisofs -R -r -J \
            -b boot/limine/limine-bios-cd.bin \
            -no-emul-boot -boot-load-size 4 -boot-info-table -hfsplus \
            -apm-block-size 2048 --efi-boot boot/limine/limine-uefi-cd.bin \
            -efi-boot-part --efi-boot-image --protective-msdos-label \
            "$ISO_ROOT" -o "$ISO_OUT" >/dev/null 2>&1

        if [[ ! -x "$LIMINE_DIR/limine" ]]; then
            make -C "$LIMINE_DIR" limine >/dev/null
        fi
        "$LIMINE_DIR/limine" bios-install "$ISO_OUT" >/dev/null 2>&1
    elif [[ "$BUILD_ISO" == "required" ]]; then
        echo "[BUILD] ERROR: falta 'xorriso' (instalá el paquete 'libisoburn')." >&2
        exit 1
    else
        echo "[BUILD] Aviso: 'xorriso' no instalado; se omitió .iso (imagen UEFI lista en $UEFI_IMG)."
    fi
fi

echo "[BUILD] OK: $UEFI_IMG"
