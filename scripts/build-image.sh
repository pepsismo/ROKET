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
USER_STD_APP_ELF="$USER_LINUX_DIR/std_app.elf"
USER_GREP_ELF="$USER_LINUX_DIR/grep.elf"
USER_WC_ELF="$USER_LINUX_DIR/wc.elf"
USER_HEAD_ELF="$USER_LINUX_DIR/head.elf"
USER_HEXDUMP_ELF="$USER_LINUX_DIR/hexdump.elf"
USER_CURL_ELF="$USER_LINUX_DIR/curl.elf"
USER_ROKET_BOX_ELF="$USER_LINUX_DIR/roket-box.elf"
USER_POSIX_SH_ELF="$USER_LINUX_DIR/sh"
USER_PTY_TEST_ELF="$USER_LINUX_DIR/pty_test.elf"
USER_IPC_TEST_ELF="$USER_LINUX_DIR/ipc_test.elf"
USER_SYSTEMD_ELF="$USER_LINUX_DIR/roket-systemd.elf"
USER_SYSTEMCTL_ELF="$USER_LINUX_DIR/systemctl.elf"
USER_WAYLAND_ELF="$USER_LINUX_DIR/roket-wayland.elf"
USER_WL_CLIENT_ELF="$USER_LINUX_DIR/wl_client.elf"
USER_GUI_IPC_TEST_ELF="$USER_LINUX_DIR/gui_ipc_test.elf"
USER_DRM_INPUT_TEST_ELF="$USER_LINUX_DIR/drm_input_test.elf"
USER_SEATD_ELF="$USER_LINUX_DIR/seatd.elf"
USER_DBUS_ELF="$USER_LINUX_DIR/dbus-daemon.elf"
USER_SERVICES_TEST_ELF="$USER_LINUX_DIR/services_test.elf"
USER_LIBMUSL_DEMO_SO="$USER_LINUX_DIR/libmusl_demo.so"
USER_MUSL_DYN_TEST_ELF="$USER_LINUX_DIR/musl_dyn_test.elf"
USER_SEATD_UPSTREAM_ELF="$USER_LINUX_DIR/seatd-upstream.elf"
USER_LIBSEAT_TEST_ELF="$USER_LINUX_DIR/libseat_test.elf"
USER_GLIB_TEST_ELF="$USER_LINUX_DIR/glib_test.elf"
USER_XFCE_CORE_TEST_ELF="$USER_LINUX_DIR/xfce_core_test.elf"
USER_GFX_STACK_TEST_ELF="$USER_LINUX_DIR/gfx_stack_test.elf"
USER_TEXT_STACK_TEST_ELF="$USER_LINUX_DIR/text_stack_test.elf"
USER_PANGO_TEST_ELF="$USER_LINUX_DIR/pango_test.elf"
USER_GTK_PREREQS_TEST_ELF="$USER_LINUX_DIR/gtk_prereqs_test.elf"
USER_GTK3_TEST_ELF="$USER_LINUX_DIR/gtk3_test.elf"
USER_ROKET_COMPOSITOR_ELF="$USER_LINUX_DIR/roket-compositor.elf"
USER_ROKET_PANEL_ELF="$USER_LINUX_DIR/roket-panel.elf"
USER_ROKET_SESSION_ELF="$USER_LINUX_DIR/roket-session.elf"
USER_XFCONFD_ELF="$USER_LINUX_DIR/xfconfd.elf"
USER_GTK_WINDOW_DEMO_ELF="$USER_LINUX_DIR/gtk_window_demo.elf"
USER_XFCE4UI_TEST_ELF="$USER_LINUX_DIR/xfce4ui_test.elf"
USER_XFCE4_ABOUT_ELF="$USER_LINUX_DIR/xfce4-about.elf"
USER_THUNAR_ELF="$USER_LINUX_DIR/thunar.elf"
SYSROOT_MUSL="$BUILD_DIR/sysroot-musl"
MUSL_SRC_DIR="/home/pep/Projects/refs/musl"
MUSL_BUILD_DIR="$BUILD_DIR/musl-build"
USER_EDIT_ELF="$USER_LINUX_DIR/edit.elf"
EDIT_SRC="${EDIT_SRC:-$HOME/Projects/refs/edit/target/x86_64-unknown-linux-musl/release/edit}"
USER_WIN_EXE="$USER_LINUX_DIR/hello_win.exe"
USER_WIN32_EXE="$USER_LINUX_DIR/win32_app.exe"
USER_ROKET_EXT_DLL="$USER_LINUX_DIR/roket_ext.dll"
USER_MSVCRT_DLL="$USER_LINUX_DIR/msvcrt.dll"
USER_WIN_STD_EXE="$USER_LINUX_DIR/win_std_app.exe"
USER_WIN_GFX_EXE="$USER_LINUX_DIR/win_gfx.exe"
USER_TOPBAR_EXE="$USER_LINUX_DIR/topbar.exe"
USER_WIN_NET_EXE="$USER_LINUX_DIR/win_net.exe"
USER_WIN_SYSINFO_EXE="$USER_LINUX_DIR/sysinfo.exe"
USER_WIN_REG_EXE="$USER_LINUX_DIR/reg.exe"
USER_WIN_FINDSTR_EXE="$USER_LINUX_DIR/findstr.exe"
USER_WIN_SERVICES_EXE="$USER_LINUX_DIR/services.exe"
USER_WIN_SC_EXE="$USER_LINUX_DIR/sc.exe"
USER_MAC_BIN="$USER_LINUX_DIR/hello_mac.macho"
USER_MAC_DYLIB="$USER_LINUX_DIR/libroket.dylib"
USER_MAC_C_BIN="$USER_LINUX_DIR/mac_app.macho"
USER_MAC_LAUNCHD_BIN="$USER_LINUX_DIR/launchd.macho"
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
    -Wl,--build-id=none -Wl,--dynamic-linker=/lib/ld-roket.so -Wl,-z,norelro -Wl,-z,separate-code -Wl,-z,max-page-size=0x1000 \
    "$ROOT_DIR/userland/tests/linux/dyn_app.c" -L"$USER_LINUX_DIR" -lroket -o "$USER_DYN_APP_ELF"
# Microsoft Edit 2.0 (static-pie musl) is an external reference binary: copy it
# only when already built locally so the build stays reproducible offline.
if [[ -f "$EDIT_SRC" ]]; then
    cp "$EDIT_SRC" "$USER_EDIT_ELF"
    echo "[BUILD] edit.elf (Microsoft Edit, musl static-pie) copiado desde $EDIT_SRC"
else
    echo "[BUILD] Aviso: no se encontró Edit en $EDIT_SRC; se omite /bin/edit.elf (definir EDIT_SRC)."
fi
gcc -O2 -nostdlib -fno-builtin -fPIE -pie -fno-stack-protector \
    -Wl,--build-id=none -Wl,--no-dynamic-linker -Wl,-z,separate-code -Wl,-z,max-page-size=0x1000 \
    "$ROOT_DIR/userland/tests/linux/net_opts.c" -o "$USER_NET_OPTS_ELF"
rustc --edition 2024 --target x86_64-unknown-linux-musl -C opt-level=2 -C strip=symbols \
    "$ROOT_DIR/userland/tests/linux/std_app.rs" -o "$USER_STD_APP_ELF"

echo "[BUILD] Compilando utilidades CLI POSIX (/bin: grep, wc, head, hexdump, roket-box)..."
for util in grep wc head hexdump curl; do
    gcc -O2 -nostdlib -fno-builtin -fPIE -pie -fno-stack-protector \
        -Wl,--build-id=none -Wl,--no-dynamic-linker -Wl,-z,separate-code -Wl,-z,max-page-size=0x1000 \
        "$ROOT_DIR/userland/utils/posix/${util}.c" -o "$USER_LINUX_DIR/${util}.elf"
done
rustc --edition 2024 --target x86_64-unknown-linux-musl -C opt-level=2 -C strip=symbols \
    "$ROOT_DIR/userland/utils/roket_box.rs" -o "$USER_ROKET_BOX_ELF"
rustc --edition 2024 --target x86_64-unknown-linux-musl -C opt-level=2 -C strip=symbols \
    "$ROOT_DIR/userland/utils/sh_posix.rs" -o "$USER_POSIX_SH_ELF"
gcc -O2 -nostdlib -fno-builtin -fPIE -pie -fno-stack-protector \
    -Wl,--build-id=none -Wl,--no-dynamic-linker -Wl,-z,separate-code -Wl,-z,max-page-size=0x1000 \
    "$ROOT_DIR/userland/tests/linux/pty_test.c" -o "$USER_PTY_TEST_ELF"
gcc -O2 -nostdlib -fno-builtin -fPIE -pie -fno-stack-protector \
    -Wl,--build-id=none -Wl,--no-dynamic-linker -Wl,-z,separate-code -Wl,-z,max-page-size=0x1000 \
    "$ROOT_DIR/userland/tests/linux/ipc_test.c" -o "$USER_IPC_TEST_ELF"
gcc -O2 -nostdlib -fno-builtin -fPIE -pie -fno-stack-protector \
    -Wl,--build-id=none -Wl,--no-dynamic-linker -Wl,-z,separate-code -Wl,-z,max-page-size=0x1000 \
    "$ROOT_DIR/userland/init/roket_systemd.c" -o "$USER_SYSTEMD_ELF"
gcc -O2 -nostdlib -fno-builtin -fPIE -pie -fno-stack-protector \
    -Wl,--build-id=none -Wl,--no-dynamic-linker -Wl,-z,separate-code -Wl,-z,max-page-size=0x1000 \
    "$ROOT_DIR/userland/init/systemctl.c" -o "$USER_SYSTEMCTL_ELF"
gcc -O2 -nostdlib -fno-builtin -fPIE -pie -fno-stack-protector \
    -Wl,--build-id=none -Wl,--no-dynamic-linker -Wl,-z,separate-code -Wl,-z,max-page-size=0x1000 \
    "$ROOT_DIR/userland/desktop/roket_wayland.c" -o "$USER_WAYLAND_ELF"
gcc -O2 -nostdlib -fno-builtin -fPIE -pie -fno-stack-protector \
    -Wl,--build-id=none -Wl,--no-dynamic-linker -Wl,-z,separate-code -Wl,-z,max-page-size=0x1000 \
    "$ROOT_DIR/userland/desktop/wl_client.c" -o "$USER_WL_CLIENT_ELF"
gcc -O2 -nostdlib -fno-builtin -fPIE -pie -fno-stack-protector \
    -Wl,--build-id=none -Wl,--no-dynamic-linker -Wl,-z,separate-code -Wl,-z,max-page-size=0x1000 \
    "$ROOT_DIR/userland/tests/linux/gui_ipc_test.c" -o "$USER_GUI_IPC_TEST_ELF"
gcc -O2 -nostdlib -fno-builtin -fPIE -pie -fno-stack-protector \
    -Wl,--build-id=none -Wl,--no-dynamic-linker -Wl,-z,separate-code -Wl,-z,max-page-size=0x1000 \
    "$ROOT_DIR/userland/tests/linux/drm_input_test.c" -o "$USER_DRM_INPUT_TEST_ELF"
gcc -O2 -nostdlib -fno-builtin -fPIE -pie -fno-stack-protector \
    -Wl,--build-id=none -Wl,--no-dynamic-linker -Wl,-z,separate-code -Wl,-z,max-page-size=0x1000 \
    "$ROOT_DIR/userland/services/seatd.c" -o "$USER_SEATD_ELF"
gcc -O2 -nostdlib -fno-builtin -fPIE -pie -fno-stack-protector \
    -Wl,--build-id=none -Wl,--no-dynamic-linker -Wl,-z,separate-code -Wl,-z,max-page-size=0x1000 \
    "$ROOT_DIR/userland/services/dbus_daemon.c" -o "$USER_DBUS_ELF"
gcc -O2 -nostdlib -fno-builtin -fPIE -pie -fno-stack-protector \
    -Wl,--build-id=none -Wl,--no-dynamic-linker -Wl,-z,separate-code -Wl,-z,max-page-size=0x1000 \
    "$ROOT_DIR/userland/tests/linux/services_test.c" -o "$USER_SERVICES_TEST_ELF"

if [[ -d "$MUSL_SRC_DIR" ]]; then
    if [[ ! -f "$MUSL_BUILD_DIR/lib/libc.so" ]]; then
        echo "[BUILD] Compilando ld-musl-x86_64.so.1 desde $MUSL_SRC_DIR..."
        mkdir -p "$MUSL_BUILD_DIR"
        (cd "$MUSL_BUILD_DIR" && "$MUSL_SRC_DIR/configure" --prefix=/usr --syslibdir=/lib --disable-static >/dev/null && make -j"$(nproc)" lib/libc.so lib/Scrt1.o lib/crti.o lib/crtn.o >/dev/null)
    fi
    gcc -O2 -shared -fPIC -nostdlib -fno-builtin -fno-stack-protector \
        -Wl,--build-id=none -Wl,-soname,libmusl_demo.so \
        "$ROOT_DIR/userland/tests/linux/libmusl_demo.c" -o "$USER_LIBMUSL_DEMO_SO"
    gcc -O2 -fPIE -pie -nostdinc -nostdlib -fno-stack-protector \
        -I"$MUSL_BUILD_DIR/obj/include" -I"$MUSL_SRC_DIR/include" \
        -I"$MUSL_SRC_DIR/arch/x86_64" -I"$MUSL_SRC_DIR/arch/generic" \
        -Wl,--dynamic-linker=/lib/ld-musl-x86_64.so.1 -Wl,-z,separate-code -Wl,-z,max-page-size=0x1000 \
        "$MUSL_BUILD_DIR/lib/Scrt1.o" "$MUSL_BUILD_DIR/lib/crti.o" \
        "$ROOT_DIR/userland/tests/linux/musl_dyn_test.c" \
        "$MUSL_BUILD_DIR/lib/crtn.o" \
        -L"$USER_LINUX_DIR" -lmusl_demo \
        -L"$MUSL_BUILD_DIR/lib" -lc \
        -o "$USER_MUSL_DYN_TEST_ELF"
fi
"$ROOT_DIR/scripts/build-musl-sysroot.sh"

MINGW_CC="$(command -v x86_64-w64-mingw32-gcc || echo /opt/llvm-mingw/bin/x86_64-w64-mingw32-gcc)"
MINGW_DLLTOOL="$(command -v x86_64-w64-mingw32-dlltool || echo /opt/llvm-mingw/bin/x86_64-w64-mingw32-dlltool)"
echo "[BUILD] Compilando binarios de prueba Windows PE32+ (hello_win.exe, win32_app.exe, win_gfx.exe)..."
"$MINGW_DLLTOOL" -d "$ROOT_DIR/userland/tests/windows/ntdll.def" -l "$USER_LINUX_DIR/libntdll.a"
"$MINGW_DLLTOOL" -d "$ROOT_DIR/userland/tests/windows/kernel32.def" -l "$USER_LINUX_DIR/libkernel32.a"
"$MINGW_DLLTOOL" -d "$ROOT_DIR/userland/tests/windows/user32.def" -l "$USER_LINUX_DIR/libuser32.a"
"$MINGW_DLLTOOL" -d "$ROOT_DIR/userland/tests/windows/gdi32.def" -l "$USER_LINUX_DIR/libgdi32.a"
"$MINGW_DLLTOOL" -d "$ROOT_DIR/userland/tests/windows/ws2_32.def" -l "$USER_LINUX_DIR/libws2_32.a"
"$MINGW_DLLTOOL" -d "$ROOT_DIR/userland/tests/windows/advapi32.def" -l "$USER_LINUX_DIR/libadvapi32.a"
"$MINGW_DLLTOOL" -d "$ROOT_DIR/userland/tests/windows/roket_ext.def" -l "$USER_LINUX_DIR/libroket_ext.a"
"$MINGW_CC" -O2 -shared -nostdlib -fno-builtin -fno-stack-protector -e DllMain \
    -Wl,--dynamicbase \
    -o "$USER_MSVCRT_DLL" "$ROOT_DIR/userland/tests/windows/msvcrt.c" \
    "$USER_LINUX_DIR/libkernel32.a"
for sysdll in shlwapi shell32 ole32 dwmapi comctl32 gdiplus userenv wtsapi32 bcryptprimitives; do
    "$MINGW_CC" -O2 -shared -nostdlib -fno-builtin -fno-stack-protector -e DllMain \
        -Wl,--dynamicbase \
        -o "$USER_LINUX_DIR/${sysdll}.dll" \
        "$ROOT_DIR/userland/windows/dlls/${sysdll}.c" \
        "$USER_LINUX_DIR/libkernel32.a"
done
"$MINGW_CC" -O2 -s -Wl,--dynamicbase \
    -o "$USER_WIN_STD_EXE" "$ROOT_DIR/userland/tests/windows/win_std_app.c" \
    -ladvapi32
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
"$MINGW_CC" -O2 -nostdlib -fno-builtin -fno-stack-protector -e _start \
    -Wl,--dynamicbase \
    -o "$USER_TOPBAR_EXE" "$ROOT_DIR/userland/windows/topbar.c" \
    "$USER_LINUX_DIR/libuser32.a" "$USER_LINUX_DIR/libgdi32.a" "$USER_LINUX_DIR/libkernel32.a"
"$MINGW_CC" -O2 -nostdlib -fno-stack-protector -e _start \
    -Wl,--dynamicbase \
    -o "$USER_WIN_NET_EXE" "$ROOT_DIR/userland/tests/windows/win_net.c" \
    "$USER_LINUX_DIR/libws2_32.a" "$USER_LINUX_DIR/libkernel32.a"

echo "[BUILD] Compilando utilidades CLI Win32 (sysinfo.exe, reg.exe, findstr.exe)..."
"$MINGW_CC" -O2 -nostdlib -fno-builtin -fno-stack-protector -e _start \
    -Wl,--dynamicbase \
    -o "$USER_WIN_SYSINFO_EXE" "$ROOT_DIR/userland/utils/win32/sysinfo.c" \
    "$USER_LINUX_DIR/libadvapi32.a" "$USER_LINUX_DIR/libkernel32.a"
"$MINGW_CC" -O2 -nostdlib -fno-builtin -fno-stack-protector -e _start \
    -Wl,--dynamicbase \
    -o "$USER_WIN_REG_EXE" "$ROOT_DIR/userland/utils/win32/reg.c" \
    "$USER_LINUX_DIR/libadvapi32.a" "$USER_LINUX_DIR/libkernel32.a"
"$MINGW_CC" -O2 -nostdlib -fno-builtin -fno-stack-protector -e _start \
    -Wl,--dynamicbase \
    -o "$USER_WIN_FINDSTR_EXE" "$ROOT_DIR/userland/utils/win32/findstr.c" \
    "$USER_LINUX_DIR/libkernel32.a"
"$MINGW_CC" -O2 -nostdlib -fno-builtin -fno-stack-protector -e _start \
    -Wl,--dynamicbase \
    -o "$USER_WIN_SERVICES_EXE" "$ROOT_DIR/userland/init/services.c" \
    "$USER_LINUX_DIR/libadvapi32.a" "$USER_LINUX_DIR/libkernel32.a"
"$MINGW_CC" -O2 -nostdlib -fno-builtin -fno-stack-protector -e _start \
    -Wl,--dynamicbase \
    -o "$USER_WIN_SC_EXE" "$ROOT_DIR/userland/init/sc.c" \
    "$USER_LINUX_DIR/libadvapi32.a" "$USER_LINUX_DIR/libkernel32.a"

echo "[BUILD] Compilando binarios de prueba macOS Mach-O 64-bit (hello_mac.macho, libroket.dylib, mac_app.macho)..."
as --64 "$ROOT_DIR/userland/tests/macos/hello_mac.S" -o "$USER_LINUX_DIR/hello_mac.o"
objcopy -O binary -j .text "$USER_LINUX_DIR/hello_mac.o" "$USER_LINUX_DIR/hello_mac.bin"
python3 "$ROOT_DIR/userland/tests/macos/pack_macho.py" "$USER_LINUX_DIR/hello_mac.bin" "$USER_MAC_BIN"
gcc -O2 -nostdlib -fno-builtin -fPIC -fno-plt -fno-stack-protector \
    -Wl,--build-id=none -Wl,-z,separate-code -Wl,-T,"$ROOT_DIR/userland/tests/macos/dylib.ld" -Wl,-z,max-page-size=0x1000 \
    "$ROOT_DIR/userland/tests/macos/libroket_mac.c" -o "$USER_LINUX_DIR/libroket_mac.elf"
python3 "$ROOT_DIR/userland/tests/macos/elf_to_macho.py" --dylib /usr/lib/libroket.dylib \
    "$USER_LINUX_DIR/libroket_mac.elf" "$USER_MAC_DYLIB"
gcc -O2 -nostdlib -fno-builtin -fPIC -fno-plt -fno-stack-protector \
    -Wl,--build-id=none -Wl,-z,separate-code -Wl,-T,"$ROOT_DIR/userland/tests/macos/mac_app.ld" -Wl,-z,max-page-size=0x1000 \
    "$ROOT_DIR/userland/tests/macos/mac_app.c" -o "$USER_LINUX_DIR/mac_app.elf"
python3 "$ROOT_DIR/userland/tests/macos/elf_to_macho.py" --load-dylib /usr/lib/libroket.dylib \
    "$USER_LINUX_DIR/mac_app.elf" "$USER_MAC_C_BIN"
gcc -O2 -nostdlib -fno-builtin -fPIC -fno-plt -fno-stack-protector \
    -Wl,--build-id=none -Wl,-z,separate-code -Wl,-T,"$ROOT_DIR/userland/tests/macos/mac_app.ld" -Wl,-z,max-page-size=0x1000 \
    "$ROOT_DIR/userland/init/launchd_mac.c" -o "$USER_LINUX_DIR/launchd_mac.elf"
python3 "$ROOT_DIR/userland/tests/macos/elf_to_macho.py" \
    "$USER_LINUX_DIR/launchd_mac.elf" "$USER_MAC_LAUNCHD_BIN"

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

OS_RELEASE="$BUILD_DIR/os-release"
cat > "$OS_RELEASE" <<'EOF'
NAME="roket OS"
ID=roket
VERSION_ID="0.1.0"
PRETTY_NAME="roket Hybrid OS 0.1.0 (Linux ELF64 + Windows PE32+ + macOS Mach-O)"
EOF

ETC_HOSTNAME="$BUILD_DIR/hostname"
echo "roket" > "$ETC_HOSTNAME"

ETC_RESOLV="$BUILD_DIR/resolv.conf"
echo "nameserver 10.0.2.3" > "$ETC_RESOLV"

ETC_PASSWD="$BUILD_DIR/passwd"
cat > "$ETC_PASSWD" <<'EOF'
root:x:0:0:root:/root:/bin/roket-sh.elf
roket:x:1000:1000:roket:/home/roket:/bin/roket-sh.elf
EOF

HOME_README="$BUILD_DIR/README.txt"
cat > "$HOME_README" <<'EOF'
Welcome to roket Hybrid OS!
- Unix root: /bin, /lib, /usr/lib, /etc, /dev, /tmp, /home/roket
- Windows C: volume mounted at /c (C:\Windows\System32, C:\Program Files, C:\Temp)
EOF

# 1. Imagen UEFI FAT32 (usa dosfstools + mtools; no requiere root ni xorriso)
UEFI_IMG="$BUILD_DIR/roket-uefi.img"
echo "[BUILD] Generando imagen UEFI FAT32 en $UEFI_IMG..."
rm -f "$UEFI_IMG"
dd if=/dev/zero of="$UEFI_IMG" bs=1M count=64 status=none
mkfs.fat -F 32 -n ROKET "$UEFI_IMG" >/dev/null
mmd -i "$UEFI_IMG" ::/EFI ::/EFI/BOOT ::/boot ::/boot/limine \
    ::/bin ::/lib ::/usr ::/usr/lib ::/usr/lib/xfce4 ::/usr/lib/xfce4/xfconf \
    ::/usr/share ::/usr/share/fonts \
    ::/usr/share/icons ::/usr/share/icons/default ::/usr/share/icons/default/cursors \
    ::/usr/share/icons/Adwaita ::/usr/share/icons/Adwaita/cursors \
    ::/usr/share/icons/Adwaita/16x16 ::/usr/share/icons/Adwaita/16x16/places ::/usr/share/icons/Adwaita/16x16/mimetypes ::/usr/share/icons/Adwaita/16x16/status \
    ::/usr/share/icons/hicolor ::/usr/share/icons/hicolor/16x16 ::/usr/share/icons/hicolor/16x16/places ::/usr/share/icons/hicolor/16x16/mimetypes \
    ::/usr/share/X11 ::/usr/share/X11/xkb \
    ::/usr/share/X11/xkb/rules ::/usr/share/X11/xkb/keycodes \
    ::/usr/share/X11/xkb/types ::/usr/share/X11/xkb/compat ::/usr/share/X11/xkb/symbols \
    ::/etc ::/etc/dbus-1 ::/etc/fonts ::/etc/systemd ::/etc/systemd/system \
    ::/var ::/var/lib ::/var/lib/dbus \
    ::/run ::/run/dbus \
    ::/Library ::/Library/LaunchDaemons ::/home ::/home/roket \
    ::/c ::/c/Windows ::/c/Windows/System32 ::/c/Windows/System32/config "::/c/Program Files" "::/c/Program Files/topbar" ::/c/Users ::/c/Users/roket ::/c/Temp

# /boot: exclusivamente bootloader y kernel
mcopy -i "$UEFI_IMG" "$LIMINE_DIR/BOOTX64.EFI" ::/EFI/BOOT/BOOTX64.EFI
mcopy -i "$UEFI_IMG" "$LIMINE_CONF" ::/boot/limine/limine.conf
mcopy -i "$UEFI_IMG" "$KERNEL_ELF" ::/boot/roket-kernel

# /etc y /home/roket
mcopy -i "$UEFI_IMG" "$OS_RELEASE" ::/etc/os-release
mcopy -i "$UEFI_IMG" "$ETC_HOSTNAME" ::/etc/hostname
mcopy -i "$UEFI_IMG" "$ETC_RESOLV" ::/etc/resolv.conf
mcopy -i "$UEFI_IMG" "$ETC_PASSWD" ::/etc/passwd
mcopy -i "$UEFI_IMG" "$HOME_README" ::/home/roket/README.txt

# /bin, /lib y /usr/lib (Unix: Linux ELF64 + macOS Mach-O)
mcopy -i "$UEFI_IMG" "$USER_HELLO_ELF" ::/bin/hello.elf
mcopy -i "$UEFI_IMG" "$USER_C_APP_ELF" ::/bin/c_app.elf
mcopy -i "$UEFI_IMG" "$USER_SH_ELF" ::/bin/roket-sh.elf
mcopy -i "$UEFI_IMG" "$USER_FB_DEMO_ELF" ::/bin/fb_demo.elf
mcopy -i "$UEFI_IMG" "$USER_DYN_APP_ELF" ::/bin/dyn_app.elf
mcopy -i "$UEFI_IMG" "$USER_NET_OPTS_ELF" ::/bin/net_opts.elf
mcopy -i "$UEFI_IMG" "$USER_STD_APP_ELF" ::/bin/std_app.elf
mcopy -i "$UEFI_IMG" "$USER_GREP_ELF" ::/bin/grep.elf
mcopy -i "$UEFI_IMG" "$USER_WC_ELF" ::/bin/wc.elf
mcopy -i "$UEFI_IMG" "$USER_HEAD_ELF" ::/bin/head.elf
mcopy -i "$UEFI_IMG" "$USER_HEXDUMP_ELF" ::/bin/hexdump.elf
mcopy -i "$UEFI_IMG" "$USER_CURL_ELF" ::/bin/curl.elf
mcopy -i "$UEFI_IMG" "$USER_ROKET_BOX_ELF" ::/bin/roket-box.elf
mcopy -i "$UEFI_IMG" "$USER_POSIX_SH_ELF" ::/bin/sh
mcopy -i "$UEFI_IMG" "$USER_PTY_TEST_ELF" ::/bin/pty_test.elf
mcopy -i "$UEFI_IMG" "$USER_IPC_TEST_ELF" ::/bin/ipc_test.elf
mcopy -i "$UEFI_IMG" "$USER_SYSTEMD_ELF" ::/bin/roket-systemd.elf
mcopy -i "$UEFI_IMG" "$USER_SYSTEMCTL_ELF" ::/bin/systemctl.elf
mcopy -i "$UEFI_IMG" "$USER_WAYLAND_ELF" ::/bin/roket-wayland.elf
mcopy -i "$UEFI_IMG" "$USER_WL_CLIENT_ELF" ::/bin/wl_client.elf
mcopy -i "$UEFI_IMG" "$USER_GUI_IPC_TEST_ELF" ::/bin/gui_ipc_test.elf
mcopy -i "$UEFI_IMG" "$USER_DRM_INPUT_TEST_ELF" ::/bin/drm_input_test.elf
mcopy -i "$UEFI_IMG" "$USER_SEATD_ELF" ::/bin/seatd.elf
mcopy -i "$UEFI_IMG" "$USER_DBUS_ELF" ::/bin/dbus-daemon.elf
mcopy -i "$UEFI_IMG" "$USER_SERVICES_TEST_ELF" ::/bin/services_test.elf
if [[ -f "$MUSL_BUILD_DIR/lib/libc.so" ]]; then
    echo "/lib:/usr/lib" > "$BUILD_DIR/ld-musl-x86_64.path"
    mcopy -i "$UEFI_IMG" "$MUSL_BUILD_DIR/lib/libc.so" ::/lib/ld-musl-x86_64.so.1
    mcopy -i "$UEFI_IMG" "$MUSL_BUILD_DIR/lib/libc.so" ::/lib/libc.musl-x86_64.so.1
    mcopy -i "$UEFI_IMG" "$BUILD_DIR/ld-musl-x86_64.path" ::/etc/ld-musl-x86_64.path
    mcopy -i "$UEFI_IMG" "$USER_LIBMUSL_DEMO_SO" ::/usr/lib/libmusl_demo.so
    mcopy -i "$UEFI_IMG" "$USER_MUSL_DYN_TEST_ELF" ::/bin/musl_dyn_test.elf
fi
if [[ -f "$SYSROOT_MUSL/usr/lib/libseat.so.1" ]]; then
    mcopy -i "$UEFI_IMG" "$SYSROOT_MUSL/usr/lib/libseat.so.1" ::/usr/lib/libseat.so.1
    mcopy -i "$UEFI_IMG" "$USER_SEATD_UPSTREAM_ELF" ::/bin/seatd-upstream.elf
    mcopy -i "$UEFI_IMG" "$USER_LIBSEAT_TEST_ELF" ::/bin/libseat_test.elf
fi
if [[ -f "$USER_GLIB_TEST_ELF" ]]; then
    for libname in libglib-2.0.so.0 libgobject-2.0.so.0 libgmodule-2.0.so.0 libgthread-2.0.so.0 libgio-2.0.so.0 libffi.so.8 libz.so.1 libdbus-1.so.3 libxfce4util.so.7 libxfconf-0.so.3; do
        if [[ -f "$USER_LINUX_DIR/libs/$libname" ]]; then
            mcopy -i "$UEFI_IMG" "$USER_LINUX_DIR/libs/$libname" "::/usr/lib/$libname"
        fi
    done
    mcopy -i "$UEFI_IMG" "$USER_GLIB_TEST_ELF" ::/bin/glib_test.elf
    if [[ -f "$USER_XFCE_CORE_TEST_ELF" ]]; then
        mcopy -i "$UEFI_IMG" "$USER_XFCE_CORE_TEST_ELF" ::/bin/xfce_core_test.elf
    fi
    if [[ -f "$USER_LINUX_DIR/dbus-daemon-upstream.elf" ]]; then
        mcopy -i "$UEFI_IMG" "$USER_LINUX_DIR/dbus-daemon-upstream.elf" ::/bin/dbus-daemon-upstream.elf
    fi
    if [[ -f "$USER_LINUX_DIR/xfconf-query.elf" ]]; then
        mcopy -i "$UEFI_IMG" "$USER_LINUX_DIR/xfconf-query.elf" ::/bin/xfconf-query.elf
    fi
    if [[ -f "$USER_XFCONFD_ELF" ]]; then
        mcopy -i "$UEFI_IMG" "$USER_XFCONFD_ELF" ::/usr/lib/xfce4/xfconf/xfconfd
        mcopy -i "$UEFI_IMG" "$USER_XFCONFD_ELF" ::/bin/xfconfd.elf
    fi
    for libname in libwayland-client.so.0 libwayland-server.so.0 libpixman-1.so.0 libcairo.so.2 libcairo-gobject.so.2; do
        if [[ -f "$USER_LINUX_DIR/libs/$libname" ]]; then
            mcopy -i "$UEFI_IMG" "$USER_LINUX_DIR/libs/$libname" "::/usr/lib/$libname"
        fi
    done
    if [[ -f "$USER_GFX_STACK_TEST_ELF" ]]; then
        mcopy -i "$UEFI_IMG" "$USER_GFX_STACK_TEST_ELF" ::/bin/gfx_stack_test.elf
    fi
    for libname in libpng16.so.16 libfreetype.so.6 libfribidi.so.0 libharfbuzz.so.0; do
        if [[ -f "$USER_LINUX_DIR/libs/$libname" ]]; then
            mcopy -i "$UEFI_IMG" "$USER_LINUX_DIR/libs/$libname" "::/usr/lib/$libname"
        fi
    done
    if [[ -f "$USER_TEXT_STACK_TEST_ELF" ]]; then
        mcopy -i "$UEFI_IMG" "$USER_TEXT_STACK_TEST_ELF" ::/bin/text_stack_test.elf
    fi
    for libname in libfontconfig.so.1 libexpat.so.1 libpango-1.0.so.0 libpangoft2-1.0.so.0 libpangocairo-1.0.so.0; do
        if [[ -f "$USER_LINUX_DIR/libs/$libname" ]]; then
            mcopy -i "$UEFI_IMG" "$USER_LINUX_DIR/libs/$libname" "::/usr/lib/$libname"
        fi
    done
    if [[ -f "$USER_PANGO_TEST_ELF" ]]; then
        mcopy -i "$UEFI_IMG" "$USER_PANGO_TEST_ELF" ::/bin/pango_test.elf
    fi
    for libname in libwayland-cursor.so.0 libwayland-egl.so.1 libgdk_pixbuf-2.0.so.0 libatk-1.0.so.0 libxkbcommon.so.0 libepoxy.so.0; do
        if [[ -f "$USER_LINUX_DIR/libs/$libname" ]]; then
            mcopy -i "$UEFI_IMG" "$USER_LINUX_DIR/libs/$libname" "::/usr/lib/$libname"
        fi
    done
    if [[ -f "$USER_GTK_PREREQS_TEST_ELF" ]]; then
        mcopy -i "$UEFI_IMG" "$USER_GTK_PREREQS_TEST_ELF" ::/bin/gtk_prereqs_test.elf
    fi
    for libname in libgdk-3.so.0 libgtk-3.so.0; do
        if [[ -f "$USER_LINUX_DIR/libs/$libname" ]]; then
            mcopy -i "$UEFI_IMG" "$USER_LINUX_DIR/libs/$libname" "::/usr/lib/$libname"
        fi
    done
    if [[ -f "$USER_GTK3_TEST_ELF" ]]; then
        mcopy -i "$UEFI_IMG" "$USER_GTK3_TEST_ELF" ::/bin/gtk3_test.elf
    fi
    if [[ -f "$USER_ROKET_COMPOSITOR_ELF" ]]; then
        mcopy -i "$UEFI_IMG" "$USER_ROKET_COMPOSITOR_ELF" ::/bin/roket-compositor.elf
    fi
    if [[ -f "$USER_ROKET_PANEL_ELF" ]]; then
        mcopy -i "$UEFI_IMG" "$USER_ROKET_PANEL_ELF" ::/bin/roket-panel.elf
    fi
    if [[ -f "$USER_ROKET_SESSION_ELF" ]]; then
        mcopy -i "$UEFI_IMG" "$USER_ROKET_SESSION_ELF" ::/bin/roket-session.elf
    fi
    if [[ -f "$USER_GTK_WINDOW_DEMO_ELF" ]]; then
        mcopy -i "$UEFI_IMG" "$USER_GTK_WINDOW_DEMO_ELF" ::/bin/gtk_window_demo.elf
    fi
    for libname in libxfce4ui-2.so.0 libxfce4kbd-private-3.so.0; do
        if [[ -f "$USER_LINUX_DIR/libs/$libname" ]]; then
            mcopy -i "$UEFI_IMG" "$USER_LINUX_DIR/libs/$libname" "::/usr/lib/$libname"
        fi
    done
    if [[ -f "$USER_XFCE4UI_TEST_ELF" ]]; then
        mcopy -i "$UEFI_IMG" "$USER_XFCE4UI_TEST_ELF" ::/bin/xfce4ui_test.elf
    fi
    if [[ -f "$USER_XFCE4_ABOUT_ELF" ]]; then
        mcopy -i "$UEFI_IMG" "$USER_XFCE4_ABOUT_ELF" ::/bin/xfce4-about.elf
    fi
    if [[ -f "$USER_LINUX_DIR/libs/libthunarx-3.so.0" ]]; then
        mcopy -i "$UEFI_IMG" "$USER_LINUX_DIR/libs/libthunarx-3.so.0" ::/usr/lib/libthunarx-3.so.0
    fi
    if [[ -f "$USER_THUNAR_ELF" ]]; then
        mcopy -i "$UEFI_IMG" "$USER_THUNAR_ELF" ::/bin/thunar.elf
    fi
fi
if [[ -f /usr/share/fonts/liberation/LiberationSans-Regular.ttf ]]; then
    mcopy -i "$UEFI_IMG" /usr/share/fonts/liberation/LiberationSans-Regular.ttf ::/usr/share/fonts/LiberationSans-Regular.ttf
fi
if [[ -f /usr/share/icons/Adwaita/cursors/default ]]; then
    cat > "$BUILD_DIR/icons-default.theme" << 'EOF'
[Icon Theme]
Name=Default
Inherits=Adwaita
EOF
    cat > "$BUILD_DIR/icons-adwaita.theme" << 'EOF'
[Icon Theme]
Name=Adwaita
Directories=cursors,16x16/places,16x16/mimetypes,16x16/status

[cursors]
Size=24
Context=Cursors

[16x16/places]
Size=16
Context=Places
Type=Fixed

[16x16/mimetypes]
Size=16
Context=MimeTypes
Type=Fixed

[16x16/status]
Size=16
Context=Status
Type=Fixed
EOF
    cat > "$BUILD_DIR/icons-hicolor.theme" << 'EOF'
[Icon Theme]
Name=Hicolor
Inherits=Adwaita
Directories=16x16/places,16x16/mimetypes

[16x16/places]
Size=16
Context=Places
Type=Fixed

[16x16/mimetypes]
Size=16
Context=MimeTypes
Type=Fixed
EOF
    printf '524f4b45544f53303030303030303031\n' > "$BUILD_DIR/machine-id"
    mcopy -i "$UEFI_IMG" "$BUILD_DIR/machine-id" ::/etc/machine-id
    mcopy -i "$UEFI_IMG" "$BUILD_DIR/machine-id" ::/var/lib/dbus/machine-id
    mcopy -i "$UEFI_IMG" "$BUILD_DIR/icons-default.theme" ::/usr/share/icons/default/index.theme
    mcopy -i "$UEFI_IMG" "$BUILD_DIR/icons-adwaita.theme" ::/usr/share/icons/Adwaita/index.theme
    mcopy -i "$UEFI_IMG" "$BUILD_DIR/icons-hicolor.theme" ::/usr/share/icons/hicolor/index.theme
    mcopy -i "$UEFI_IMG" /usr/share/icons/Adwaita/cursors/default ::/usr/share/icons/default/cursors/default
    mcopy -i "$UEFI_IMG" /usr/share/icons/Adwaita/cursors/default ::/usr/share/icons/default/cursors/left_ptr
    for cname in default left_ptr text pointer hand2 nw-resize n-resize ne-resize w-resize e-resize sw-resize s-resize se-resize; do
        if [[ -e "/usr/share/icons/Adwaita/cursors/$cname" ]]; then
            mcopy -i "$UEFI_IMG" "/usr/share/icons/Adwaita/cursors/$cname" "::/usr/share/icons/Adwaita/cursors/$cname"
        fi
    done
    for iname in folder.png user-home.png folder-documents.png folder-download.png; do
        if [[ -f "/usr/share/icons/Adwaita/16x16/places/$iname" ]]; then
            mcopy -i "$UEFI_IMG" "/usr/share/icons/Adwaita/16x16/places/$iname" "::/usr/share/icons/Adwaita/16x16/places/$iname"
        fi
    done
    for iname in inode-directory.png inode-symlink.png text-x-generic.png text-x-script.png application-x-executable.png application-x-sharedlib.png application-x-generic.png image-x-generic.png; do
        if [[ -f "/usr/share/icons/Adwaita/16x16/mimetypes/$iname" ]]; then
            mcopy -i "$UEFI_IMG" "/usr/share/icons/Adwaita/16x16/mimetypes/$iname" "::/usr/share/icons/Adwaita/16x16/mimetypes/$iname"
        fi
    done
    if [[ -f "/usr/share/icons/Adwaita/16x16/mimetypes/image-x-generic.png" ]]; then
        mcopy -i "$UEFI_IMG" "/usr/share/icons/Adwaita/16x16/mimetypes/image-x-generic.png" "::/usr/share/icons/Adwaita/16x16/status/image-missing.png"
    fi
fi
XKB_ROOT="/usr/share/X11/xkb"
if [[ -d "$XKB_ROOT/rules" ]]; then
    for rel in \
        rules/evdev \
        keycodes/evdev keycodes/aliases \
        types/complete types/basic types/mousekeys types/pc types/iso9995 types/level5 types/numpad types/extra types/cancel \
        compat/complete compat/basic compat/iso9995 compat/mousekeys compat/accessx compat/misc compat/xfree86 compat/caps compat/ledcaps compat/lednum compat/ledscroll compat/level5 compat/ledcompose compat/mod_led compat/xtest compat/grab compat/japan compat/olpc compat/pc compat/pc98 compat/grp_led \
        symbols/pc symbols/us symbols/inet symbols/srvr_ctrl symbols/ctrl symbols/altwin symbols/capslock symbols/compose symbols/nbsp symbols/keypad symbols/level3 symbols/group symbols/kpdl symbols/eurosign symbols/latin symbols/shift symbols/terminate symbols/scrolllock symbols/numpad symbols/fkeys; do
        if [[ -f "$XKB_ROOT/$rel" ]]; then
            mcopy -i "$UEFI_IMG" "$XKB_ROOT/$rel" "::/usr/share/X11/xkb/$rel"
        fi
    done
fi
cat > "$BUILD_DIR/fonts.conf" << 'EOF'
<?xml version="1.0"?><!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd"><fontconfig><dir>/usr/share/fonts</dir><cachedir>/tmp/fc-cache</cachedir></fontconfig>
EOF
mcopy -i "$UEFI_IMG" "$BUILD_DIR/fonts.conf" ::/etc/fonts/fonts.conf
cat > "$BUILD_DIR/roket-session.conf" << 'EOF'
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:path=/tmp/roket-dbus-session</listen>
  <auth>EXTERNAL</auth>
  <auth>ANONYMOUS</auth>
  <allow_anonymous/>
  <policy context="default">
    <allow send_destination="*"/>
    <allow receive_sender="*"/>
    <allow own="*"/>
  </policy>
</busconfig>
EOF
mcopy -i "$UEFI_IMG" "$BUILD_DIR/roket-session.conf" ::/etc/dbus-1/roket-session.conf
cat > "$BUILD_DIR/roket-session.service" << 'EOF'
[Unit]
Description=Roket XFCE/Wayland Graphical Session
[Service]
ExecStart=/bin/roket-session.elf
EOF
mcopy -i "$UEFI_IMG" "$BUILD_DIR/roket-session.service" ::/etc/systemd/system/roket-session.service
cat > "$BUILD_DIR/seatd.service" << 'EOF'
[Unit]
Description=Roket Seat Management Daemon
[Service]
ExecStart=/bin/seatd.elf
EOF
cat > "$BUILD_DIR/dbus.service" << 'EOF'
[Unit]
Description=Roket D-Bus System Message Bus
[Service]
ExecStart=/bin/dbus-daemon.elf
EOF
mcopy -i "$UEFI_IMG" "$BUILD_DIR/seatd.service" ::/etc/systemd/system/seatd.service
mcopy -i "$UEFI_IMG" "$BUILD_DIR/dbus.service" ::/etc/systemd/system/dbus.service
cat > "$BUILD_DIR/roket-motd.service" << 'EOF'
[Unit]
Description=Roket MOTD Banner Service
[Service]
ExecStart=/bin/hello.elf
EOF
cat > "$BUILD_DIR/roket-wayland.service" << 'EOF'
[Unit]
Description=Roket Wayland Compositor
[Service]
ExecStart=/bin/roket-wayland.elf
EOF
cat > "$BUILD_DIR/com.roket.agent.plist" << 'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
  <key>Label</key><string>com.roket.agent</string>
  <key>ProgramArguments</key><array><string>/bin/hello_mac.macho</string></array>
</dict>
</plist>
EOF
mcopy -i "$UEFI_IMG" "$BUILD_DIR/roket-motd.service" ::/etc/systemd/system/roket-motd.service
mcopy -i "$UEFI_IMG" "$BUILD_DIR/roket-wayland.service" ::/etc/systemd/system/roket-wayland.service
mcopy -i "$UEFI_IMG" "$BUILD_DIR/com.roket.agent.plist" ::/Library/LaunchDaemons/com.roket.agent.plist
cat > "$BUILD_DIR/demo.sh" << 'EOF'
#!/bin/sh
# Roket hybrid POSIX script demo
GREET="demo-sh-ok"
if [ -f /etc/os-release ]; then
    LINES=$(wc -l < /etc/os-release)
    echo "os-release lines=$LINES"
fi
for kind in linux windows macos; do
    echo "abi=$kind"
done
echo "$GREET"
EOF
mcopy -i "$UEFI_IMG" "$BUILD_DIR/demo.sh" ::/home/roket/demo.sh
if [[ -f "$USER_EDIT_ELF" ]]; then
    printf 'roket-edit-test\nsegunda linea\n' > "$BUILD_DIR/edit-test.txt"
    mcopy -i "$UEFI_IMG" "$USER_EDIT_ELF" ::/bin/edit.elf
    mcopy -i "$UEFI_IMG" "$BUILD_DIR/edit-test.txt" ::/home/roket/edit-test.txt
fi
mcopy -i "$UEFI_IMG" "$USER_MAC_BIN" ::/bin/hello_mac.macho
mcopy -i "$UEFI_IMG" "$USER_MAC_C_BIN" ::/bin/mac_app.macho
mcopy -i "$UEFI_IMG" "$USER_MAC_LAUNCHD_BIN" ::/bin/launchd.macho
mcopy -i "$UEFI_IMG" "$USER_LD_ROKET_SO" ::/lib/ld-roket.so
mcopy -i "$UEFI_IMG" "$USER_LIBROKET_SO" ::/lib/libroket.so
mcopy -i "$UEFI_IMG" "$USER_MAC_DYLIB" ::/usr/lib/libroket.dylib

# /c (Volumen C:\ de Windows PE32+)
mcopy -i "$UEFI_IMG" "$SYSTEM_INI" ::/c/Windows/system.ini
mcopy -i "$UEFI_IMG" "$USER_ROKET_EXT_DLL" ::/c/Windows/System32/roket_ext.dll
mcopy -i "$UEFI_IMG" "$USER_MSVCRT_DLL" ::/c/Windows/System32/msvcrt.dll
mcopy -i "$UEFI_IMG" "$USER_MSVCRT_DLL" ::/c/Windows/System32/ucrtbase.dll
for sysdll in shlwapi shell32 ole32 dwmapi comctl32 gdiplus userenv wtsapi32 bcryptprimitives; do
    mcopy -i "$UEFI_IMG" "$USER_LINUX_DIR/${sysdll}.dll" "::/c/Windows/System32/${sysdll}.dll"
done
RESHELL_EXE="/home/pep/Projects/refs/WinRust/target/x86_64-pc-windows-gnu/release/reshell.exe"
if [ -f "$RESHELL_EXE" ]; then
    mcopy -i "$UEFI_IMG" "$RESHELL_EXE" ::/c/Windows/System32/reshell.exe
fi
RS_SHELL_EXE="/home/pep/Projects/refs/WinRust/target/x86_64-pc-windows-gnu/release/rs-shell.exe"
if [ -f "$RS_SHELL_EXE" ]; then
    mcopy -i "$UEFI_IMG" "$RS_SHELL_EXE" ::/c/Windows/System32/rs-shell.exe
fi
mcopy -i "$UEFI_IMG" "$USER_WIN_EXE" ::/c/Windows/System32/hello_win.exe
mcopy -i "$UEFI_IMG" "$USER_WIN32_EXE" ::/c/Windows/System32/win32_app.exe
mcopy -i "$UEFI_IMG" "$USER_WIN_STD_EXE" ::/c/Windows/System32/win_std_app.exe
mcopy -i "$UEFI_IMG" "$USER_WIN_GFX_EXE" ::/c/Windows/System32/win_gfx.exe
mcopy -i "$UEFI_IMG" "$USER_TOPBAR_EXE" "::/c/Program Files/topbar/topbar.exe"
mcopy -i "$UEFI_IMG" "$USER_TOPBAR_EXE" ::/c/Windows/System32/topbar.exe
mcopy -i "$UEFI_IMG" "$USER_WIN_NET_EXE" ::/c/Windows/System32/win_net.exe
mcopy -i "$UEFI_IMG" "$USER_WIN_SYSINFO_EXE" ::/c/Windows/System32/sysinfo.exe
mcopy -i "$UEFI_IMG" "$USER_WIN_REG_EXE" ::/c/Windows/System32/reg.exe
mcopy -i "$UEFI_IMG" "$USER_WIN_FINDSTR_EXE" ::/c/Windows/System32/findstr.exe
mcopy -i "$UEFI_IMG" "$USER_WIN_SERVICES_EXE" ::/c/Windows/System32/services.exe
mcopy -i "$UEFI_IMG" "$USER_WIN_SC_EXE" ::/c/Windows/System32/sc.exe

# 2. Disco secundario ext4 (16 MiB) montado en /mnt/ext4
if command -v mkfs.ext4 >/dev/null 2>&1; then
    EXT4_IMG="$BUILD_DIR/roket-ext4.img"
    EXT4_STAGE="$BUILD_DIR/ext4_root"
    echo "[BUILD] Generando imagen secundaria ext4 en $EXT4_IMG..."
    rm -rf "$EXT4_STAGE" "$EXT4_IMG"
    mkdir -p "$EXT4_STAGE/docs"
    printf 'hello-from-ext4\n' > "$EXT4_STAGE/hello.txt"
    printf 'roket ext4 extent filesystem\n' > "$EXT4_STAGE/docs/info.txt"
    ln -s hello.txt "$EXT4_STAGE/latest.txt"
    truncate -s 16M "$EXT4_IMG"
    mkfs.ext4 -q -F -b 4096 -O extent,^metadata_csum,^64bit -L ROKET_EXT4 -d "$EXT4_STAGE" "$EXT4_IMG"
fi

# 3. Imagen ISO híbrida UEFI+BIOS (si xorriso está disponible o se pidió explícitamente)
if [[ "$BUILD_ISO" != "no" ]]; then
    if command -v xorriso >/dev/null 2>&1; then
        ISO_ROOT="$BUILD_DIR/iso_root"
        ISO_OUT="$BUILD_DIR/roket.iso"
        echo "[BUILD] Generando ISO híbrida en $ISO_OUT..."
        rm -rf "$ISO_ROOT" "$ISO_OUT"
        mkdir -p "$ISO_ROOT/boot/limine" "$ISO_ROOT/EFI/BOOT" \
            "$ISO_ROOT/bin" "$ISO_ROOT/lib" "$ISO_ROOT/usr/lib" "$ISO_ROOT/usr/lib/xfce4/xfconf" "$ISO_ROOT/usr/share/fonts" "$ISO_ROOT/usr/share/X11/xkb" \
            "$ISO_ROOT/etc" "$ISO_ROOT/etc/dbus-1" "$ISO_ROOT/etc/fonts" "$ISO_ROOT/etc/systemd/system" \
            "$ISO_ROOT/run" "$ISO_ROOT/run/dbus" \
            "$ISO_ROOT/Library/LaunchDaemons" "$ISO_ROOT/home/roket" \
            "$ISO_ROOT/c/Windows/System32/config" "$ISO_ROOT/c/Program Files/topbar" \
            "$ISO_ROOT/c/Users/roket" "$ISO_ROOT/c/Temp"

        cp "$KERNEL_ELF" "$ISO_ROOT/boot/roket-kernel"
        cp "$LIMINE_CONF" "$ISO_ROOT/boot/limine/limine.conf"
        cp "$LIMINE_DIR/limine-bios.sys" "$ISO_ROOT/boot/limine/"
        cp "$LIMINE_DIR/limine-bios-cd.bin" "$ISO_ROOT/boot/limine/"
        cp "$LIMINE_DIR/limine-uefi-cd.bin" "$ISO_ROOT/boot/limine/"
        cp "$LIMINE_DIR/BOOTX64.EFI" "$ISO_ROOT/EFI/BOOT/"

        cp "$OS_RELEASE" "$ISO_ROOT/etc/os-release"
        cp "$ETC_HOSTNAME" "$ISO_ROOT/etc/hostname"
        cp "$ETC_RESOLV" "$ISO_ROOT/etc/resolv.conf"
        cp "$ETC_PASSWD" "$ISO_ROOT/etc/passwd"
        cp "$HOME_README" "$ISO_ROOT/home/roket/README.txt"

        cp "$USER_HELLO_ELF" "$ISO_ROOT/bin/hello.elf"
        cp "$USER_C_APP_ELF" "$ISO_ROOT/bin/c_app.elf"
        cp "$USER_SH_ELF" "$ISO_ROOT/bin/roket-sh.elf"
        cp "$USER_FB_DEMO_ELF" "$ISO_ROOT/bin/fb_demo.elf"
        cp "$USER_DYN_APP_ELF" "$ISO_ROOT/bin/dyn_app.elf"
        cp "$USER_NET_OPTS_ELF" "$ISO_ROOT/bin/net_opts.elf"
        cp "$USER_STD_APP_ELF" "$ISO_ROOT/bin/std_app.elf"
        cp "$USER_GREP_ELF" "$ISO_ROOT/bin/grep.elf"
        cp "$USER_WC_ELF" "$ISO_ROOT/bin/wc.elf"
        cp "$USER_HEAD_ELF" "$ISO_ROOT/bin/head.elf"
        cp "$USER_HEXDUMP_ELF" "$ISO_ROOT/bin/hexdump.elf"
        cp "$USER_CURL_ELF" "$ISO_ROOT/bin/curl.elf"
        cp "$USER_ROKET_BOX_ELF" "$ISO_ROOT/bin/roket-box.elf"
        cp "$USER_POSIX_SH_ELF" "$ISO_ROOT/bin/sh"
        cp "$USER_PTY_TEST_ELF" "$ISO_ROOT/bin/pty_test.elf"
        cp "$USER_IPC_TEST_ELF" "$ISO_ROOT/bin/ipc_test.elf"
        cp "$USER_SYSTEMD_ELF" "$ISO_ROOT/bin/roket-systemd.elf"
        cp "$USER_SYSTEMCTL_ELF" "$ISO_ROOT/bin/systemctl.elf"
        cp "$USER_WAYLAND_ELF" "$ISO_ROOT/bin/roket-wayland.elf"
        cp "$USER_WL_CLIENT_ELF" "$ISO_ROOT/bin/wl_client.elf"
        cp "$USER_GUI_IPC_TEST_ELF" "$ISO_ROOT/bin/gui_ipc_test.elf"
        cp "$USER_DRM_INPUT_TEST_ELF" "$ISO_ROOT/bin/drm_input_test.elf"
        cp "$USER_SEATD_ELF" "$ISO_ROOT/bin/seatd.elf"
        cp "$USER_DBUS_ELF" "$ISO_ROOT/bin/dbus-daemon.elf"
        cp "$USER_SERVICES_TEST_ELF" "$ISO_ROOT/bin/services_test.elf"
        cp "$BUILD_DIR/seatd.service" "$ISO_ROOT/etc/systemd/system/seatd.service"
        cp "$BUILD_DIR/dbus.service" "$ISO_ROOT/etc/systemd/system/dbus.service"
        cp "$BUILD_DIR/roket-session.service" "$ISO_ROOT/etc/systemd/system/roket-session.service"
        cp "$BUILD_DIR/roket-session.conf" "$ISO_ROOT/etc/dbus-1/roket-session.conf"
        if [[ -f "$MUSL_BUILD_DIR/lib/libc.so" ]]; then
            cp "$MUSL_BUILD_DIR/lib/libc.so" "$ISO_ROOT/lib/ld-musl-x86_64.so.1"
            cp "$MUSL_BUILD_DIR/lib/libc.so" "$ISO_ROOT/lib/libc.musl-x86_64.so.1"
            cp "$BUILD_DIR/ld-musl-x86_64.path" "$ISO_ROOT/etc/ld-musl-x86_64.path"
            cp "$USER_LIBMUSL_DEMO_SO" "$ISO_ROOT/usr/lib/libmusl_demo.so"
            cp "$USER_MUSL_DYN_TEST_ELF" "$ISO_ROOT/bin/musl_dyn_test.elf"
        fi
        if [[ -f "$SYSROOT_MUSL/usr/lib/libseat.so.1" ]]; then
            cp "$SYSROOT_MUSL/usr/lib/libseat.so.1" "$ISO_ROOT/usr/lib/libseat.so.1"
            cp "$USER_SEATD_UPSTREAM_ELF" "$ISO_ROOT/bin/seatd-upstream.elf"
            cp "$USER_LIBSEAT_TEST_ELF" "$ISO_ROOT/bin/libseat_test.elf"
        fi
        if [[ -f "$USER_GLIB_TEST_ELF" ]]; then
            for libname in libglib-2.0.so.0 libgobject-2.0.so.0 libgmodule-2.0.so.0 libgthread-2.0.so.0 libgio-2.0.so.0 libffi.so.8 libz.so.1 libdbus-1.so.3 libxfce4util.so.7 libxfconf-0.so.3; do
                if [[ -f "$USER_LINUX_DIR/libs/$libname" ]]; then
                    cp "$USER_LINUX_DIR/libs/$libname" "$ISO_ROOT/usr/lib/$libname"
                fi
            done
            cp "$USER_GLIB_TEST_ELF" "$ISO_ROOT/bin/glib_test.elf"
            if [[ -f "$USER_XFCE_CORE_TEST_ELF" ]]; then
                cp "$USER_XFCE_CORE_TEST_ELF" "$ISO_ROOT/bin/xfce_core_test.elf"
            fi
            if [[ -f "$USER_LINUX_DIR/dbus-daemon-upstream.elf" ]]; then
                cp "$USER_LINUX_DIR/dbus-daemon-upstream.elf" "$ISO_ROOT/bin/dbus-daemon-upstream.elf"
            fi
            if [[ -f "$USER_LINUX_DIR/xfconf-query.elf" ]]; then
                cp "$USER_LINUX_DIR/xfconf-query.elf" "$ISO_ROOT/bin/xfconf-query.elf"
            fi
            if [[ -f "$USER_XFCONFD_ELF" ]]; then
                cp "$USER_XFCONFD_ELF" "$ISO_ROOT/usr/lib/xfce4/xfconf/xfconfd"
                cp "$USER_XFCONFD_ELF" "$ISO_ROOT/bin/xfconfd.elf"
            fi
            for libname in libwayland-client.so.0 libwayland-server.so.0 libpixman-1.so.0 libcairo.so.2 libcairo-gobject.so.2; do
                if [[ -f "$USER_LINUX_DIR/libs/$libname" ]]; then
                    cp "$USER_LINUX_DIR/libs/$libname" "$ISO_ROOT/usr/lib/$libname"
                fi
            done
            if [[ -f "$USER_GFX_STACK_TEST_ELF" ]]; then
                cp "$USER_GFX_STACK_TEST_ELF" "$ISO_ROOT/bin/gfx_stack_test.elf"
            fi
            for libname in libpng16.so.16 libfreetype.so.6 libfribidi.so.0 libharfbuzz.so.0; do
                if [[ -f "$USER_LINUX_DIR/libs/$libname" ]]; then
                    cp "$USER_LINUX_DIR/libs/$libname" "$ISO_ROOT/usr/lib/$libname"
                fi
            done
            if [[ -f "$USER_TEXT_STACK_TEST_ELF" ]]; then
                cp "$USER_TEXT_STACK_TEST_ELF" "$ISO_ROOT/bin/text_stack_test.elf"
            fi
            for libname in libfontconfig.so.1 libexpat.so.1 libpango-1.0.so.0 libpangoft2-1.0.so.0 libpangocairo-1.0.so.0; do
                if [[ -f "$USER_LINUX_DIR/libs/$libname" ]]; then
                    cp "$USER_LINUX_DIR/libs/$libname" "$ISO_ROOT/usr/lib/$libname"
                fi
            done
            if [[ -f "$USER_PANGO_TEST_ELF" ]]; then
                cp "$USER_PANGO_TEST_ELF" "$ISO_ROOT/bin/pango_test.elf"
            fi
            for libname in libwayland-cursor.so.0 libwayland-egl.so.1 libgdk_pixbuf-2.0.so.0 libatk-1.0.so.0 libxkbcommon.so.0 libepoxy.so.0; do
                if [[ -f "$USER_LINUX_DIR/libs/$libname" ]]; then
                    cp "$USER_LINUX_DIR/libs/$libname" "$ISO_ROOT/usr/lib/$libname"
                fi
            done
            if [[ -f "$USER_GTK_PREREQS_TEST_ELF" ]]; then
                cp "$USER_GTK_PREREQS_TEST_ELF" "$ISO_ROOT/bin/gtk_prereqs_test.elf"
            fi
            for libname in libgdk-3.so.0 libgtk-3.so.0; do
                if [[ -f "$USER_LINUX_DIR/libs/$libname" ]]; then
                    cp "$USER_LINUX_DIR/libs/$libname" "$ISO_ROOT/usr/lib/$libname"
                fi
            done
            if [[ -f "$USER_GTK3_TEST_ELF" ]]; then
                cp "$USER_GTK3_TEST_ELF" "$ISO_ROOT/bin/gtk3_test.elf"
            fi
            if [[ -f "$USER_ROKET_COMPOSITOR_ELF" ]]; then
                cp "$USER_ROKET_COMPOSITOR_ELF" "$ISO_ROOT/bin/roket-compositor.elf"
            fi
            if [[ -f "$USER_ROKET_PANEL_ELF" ]]; then
                cp "$USER_ROKET_PANEL_ELF" "$ISO_ROOT/bin/roket-panel.elf"
            fi
            if [[ -f "$USER_ROKET_SESSION_ELF" ]]; then
                cp "$USER_ROKET_SESSION_ELF" "$ISO_ROOT/bin/roket-session.elf"
            fi
            if [[ -f "$USER_GTK_WINDOW_DEMO_ELF" ]]; then
                cp "$USER_GTK_WINDOW_DEMO_ELF" "$ISO_ROOT/bin/gtk_window_demo.elf"
            fi
            for libname in libxfce4ui-2.so.0 libxfce4kbd-private-3.so.0; do
                if [[ -f "$USER_LINUX_DIR/libs/$libname" ]]; then
                    cp "$USER_LINUX_DIR/libs/$libname" "$ISO_ROOT/usr/lib/$libname"
                fi
            done
            if [[ -f "$USER_XFCE4UI_TEST_ELF" ]]; then
                cp "$USER_XFCE4UI_TEST_ELF" "$ISO_ROOT/bin/xfce4ui_test.elf"
            fi
            if [[ -f "$USER_XFCE4_ABOUT_ELF" ]]; then
                cp "$USER_XFCE4_ABOUT_ELF" "$ISO_ROOT/bin/xfce4-about.elf"
            fi
            if [[ -f "$USER_LINUX_DIR/libs/libthunarx-3.so.0" ]]; then
                cp "$USER_LINUX_DIR/libs/libthunarx-3.so.0" "$ISO_ROOT/usr/lib/libthunarx-3.so.0"
            fi
            if [[ -f "$USER_THUNAR_ELF" ]]; then
                cp "$USER_THUNAR_ELF" "$ISO_ROOT/bin/thunar.elf"
            fi
        fi
        if [[ -f /usr/share/fonts/liberation/LiberationSans-Regular.ttf ]]; then
            cp /usr/share/fonts/liberation/LiberationSans-Regular.ttf "$ISO_ROOT/usr/share/fonts/LiberationSans-Regular.ttf"
        fi
        if [[ -f /usr/share/icons/Adwaita/cursors/default ]]; then
            mkdir -p "$ISO_ROOT/usr/share/icons/default/cursors" \
                "$ISO_ROOT/usr/share/icons/Adwaita/cursors" \
                "$ISO_ROOT/usr/share/icons/Adwaita/16x16/places" \
                "$ISO_ROOT/usr/share/icons/Adwaita/16x16/mimetypes" \
                "$ISO_ROOT/usr/share/icons/Adwaita/16x16/status" \
                "$ISO_ROOT/usr/share/icons/hicolor/16x16/places" \
                "$ISO_ROOT/usr/share/icons/hicolor/16x16/mimetypes" \
                "$ISO_ROOT/var/lib/dbus"
            cp "$BUILD_DIR/machine-id" "$ISO_ROOT/etc/machine-id"
            cp "$BUILD_DIR/machine-id" "$ISO_ROOT/var/lib/dbus/machine-id"
            cp "$BUILD_DIR/icons-default.theme" "$ISO_ROOT/usr/share/icons/default/index.theme"
            cp "$BUILD_DIR/icons-adwaita.theme" "$ISO_ROOT/usr/share/icons/Adwaita/index.theme"
            cp "$BUILD_DIR/icons-hicolor.theme" "$ISO_ROOT/usr/share/icons/hicolor/index.theme"
            cp -L /usr/share/icons/Adwaita/cursors/default "$ISO_ROOT/usr/share/icons/default/cursors/default"
            cp -L /usr/share/icons/Adwaita/cursors/default "$ISO_ROOT/usr/share/icons/default/cursors/left_ptr"
            for cname in default left_ptr text pointer hand2 nw-resize n-resize ne-resize w-resize e-resize sw-resize s-resize se-resize; do
                if [[ -e "/usr/share/icons/Adwaita/cursors/$cname" ]]; then
                    cp -L "/usr/share/icons/Adwaita/cursors/$cname" "$ISO_ROOT/usr/share/icons/Adwaita/cursors/$cname"
                fi
            done
            for iname in folder.png user-home.png folder-documents.png folder-download.png; do
                if [[ -f "/usr/share/icons/Adwaita/16x16/places/$iname" ]]; then
                    cp -L "/usr/share/icons/Adwaita/16x16/places/$iname" "$ISO_ROOT/usr/share/icons/Adwaita/16x16/places/$iname"
                fi
            done
            for iname in inode-directory.png inode-symlink.png text-x-generic.png text-x-script.png application-x-executable.png application-x-sharedlib.png application-x-generic.png image-x-generic.png; do
                if [[ -f "/usr/share/icons/Adwaita/16x16/mimetypes/$iname" ]]; then
                    cp -L "/usr/share/icons/Adwaita/16x16/mimetypes/$iname" "$ISO_ROOT/usr/share/icons/Adwaita/16x16/mimetypes/$iname"
                fi
            done
            if [[ -f "/usr/share/icons/Adwaita/16x16/mimetypes/image-x-generic.png" ]]; then
                cp -L "/usr/share/icons/Adwaita/16x16/mimetypes/image-x-generic.png" "$ISO_ROOT/usr/share/icons/Adwaita/16x16/status/image-missing.png"
            fi
        fi
        if [[ -d "$XKB_ROOT/rules" ]]; then
            for sub in rules keycodes types compat symbols; do
                mkdir -p "$ISO_ROOT/usr/share/X11/xkb/$sub"
            done
            for rel in \
                rules/evdev \
                keycodes/evdev keycodes/aliases \
                types/complete types/basic types/mousekeys types/pc types/iso9995 types/level5 types/numpad types/extra types/cancel \
                compat/complete compat/basic compat/iso9995 compat/mousekeys compat/accessx compat/misc compat/xfree86 compat/caps compat/ledcaps compat/lednum compat/ledscroll compat/level5 compat/ledcompose compat/mod_led compat/xtest compat/grab compat/japan compat/olpc compat/pc compat/pc98 compat/grp_led \
                symbols/pc symbols/us symbols/inet symbols/srvr_ctrl symbols/ctrl symbols/altwin symbols/capslock symbols/compose symbols/nbsp symbols/keypad symbols/level3 symbols/group symbols/kpdl symbols/eurosign symbols/latin symbols/shift symbols/terminate symbols/scrolllock symbols/numpad symbols/fkeys; do
                if [[ -f "$XKB_ROOT/$rel" ]]; then
                    cp "$XKB_ROOT/$rel" "$ISO_ROOT/usr/share/X11/xkb/$rel"
                fi
            done
        fi
        cp "$BUILD_DIR/fonts.conf" "$ISO_ROOT/etc/fonts/fonts.conf"
        cp "$BUILD_DIR/roket-motd.service" "$ISO_ROOT/etc/systemd/system/roket-motd.service"
        cp "$BUILD_DIR/roket-wayland.service" "$ISO_ROOT/etc/systemd/system/roket-wayland.service"
        cp "$BUILD_DIR/com.roket.agent.plist" "$ISO_ROOT/Library/LaunchDaemons/com.roket.agent.plist"
        cp "$BUILD_DIR/demo.sh" "$ISO_ROOT/home/roket/demo.sh"
        if [[ -f "$USER_EDIT_ELF" ]]; then
            cp "$USER_EDIT_ELF" "$ISO_ROOT/bin/edit.elf"
            printf 'roket-edit-test\nsegunda linea\n' > "$ISO_ROOT/home/roket/edit-test.txt"
        fi
        cp "$USER_MAC_BIN" "$ISO_ROOT/bin/hello_mac.macho"
        cp "$USER_MAC_C_BIN" "$ISO_ROOT/bin/mac_app.macho"
        cp "$USER_MAC_LAUNCHD_BIN" "$ISO_ROOT/bin/launchd.macho"
        cp "$USER_LD_ROKET_SO" "$ISO_ROOT/lib/ld-roket.so"
        cp "$USER_LIBROKET_SO" "$ISO_ROOT/lib/libroket.so"
        cp "$USER_MAC_DYLIB" "$ISO_ROOT/usr/lib/libroket.dylib"

        cp "$SYSTEM_INI" "$ISO_ROOT/c/Windows/system.ini"
        cp "$USER_ROKET_EXT_DLL" "$ISO_ROOT/c/Windows/System32/roket_ext.dll"
        cp "$USER_MSVCRT_DLL" "$ISO_ROOT/c/Windows/System32/msvcrt.dll"
        cp "$USER_MSVCRT_DLL" "$ISO_ROOT/c/Windows/System32/ucrtbase.dll"
        for sysdll in shlwapi shell32 ole32 dwmapi comctl32 gdiplus userenv wtsapi32 bcryptprimitives; do
            cp "$USER_LINUX_DIR/${sysdll}.dll" "$ISO_ROOT/c/Windows/System32/${sysdll}.dll"
        done
        if [ -f "$RESHELL_EXE" ]; then
            cp "$RESHELL_EXE" "$ISO_ROOT/c/Windows/System32/reshell.exe"
        fi
        if [ -f "$RS_SHELL_EXE" ]; then
            cp "$RS_SHELL_EXE" "$ISO_ROOT/c/Windows/System32/rs-shell.exe"
        fi
        cp "$USER_WIN_EXE" "$ISO_ROOT/c/Windows/System32/hello_win.exe"
        cp "$USER_WIN32_EXE" "$ISO_ROOT/c/Windows/System32/win32_app.exe"
        cp "$USER_WIN_STD_EXE" "$ISO_ROOT/c/Windows/System32/win_std_app.exe"
        cp "$USER_WIN_GFX_EXE" "$ISO_ROOT/c/Windows/System32/win_gfx.exe"
        cp "$USER_TOPBAR_EXE" "$ISO_ROOT/c/Program Files/topbar/topbar.exe"
        cp "$USER_TOPBAR_EXE" "$ISO_ROOT/c/Windows/System32/topbar.exe"
        cp "$USER_WIN_NET_EXE" "$ISO_ROOT/c/Windows/System32/win_net.exe"
        cp "$USER_WIN_SYSINFO_EXE" "$ISO_ROOT/c/Windows/System32/sysinfo.exe"
        cp "$USER_WIN_REG_EXE" "$ISO_ROOT/c/Windows/System32/reg.exe"
        cp "$USER_WIN_FINDSTR_EXE" "$ISO_ROOT/c/Windows/System32/findstr.exe"
        cp "$USER_WIN_SERVICES_EXE" "$ISO_ROOT/c/Windows/System32/services.exe"
        cp "$USER_WIN_SC_EXE" "$ISO_ROOT/c/Windows/System32/sc.exe"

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
