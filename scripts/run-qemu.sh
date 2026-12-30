#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BUILD_DIR="$ROOT_DIR/build"

MODE="headless"
IMAGE_MODE="auto"
TIMEOUT_SECS="${QEMU_TIMEOUT:-120}"
EXPECTED_MARKER="${EXPECTED_MARKER:-[BOOT] OK}"
LOG_FILE="${QEMU_SERIAL_LOG:-/tmp/roket-boot.log}"

for arg in "$@"; do
    case "$arg" in
        --headless) MODE="headless" ;;
        --interactive) MODE="interactive" ;;
        --gui) MODE="gui" ;;
        --debug) MODE="debug" ;;
        --crash-log) MODE="crash-log" ;;
        --uefi-img) IMAGE_MODE="uefi-img" ;;
        --iso) IMAGE_MODE="iso" ;;
        *)
            echo "Uso: $0 [--headless|--gui|--interactive|--debug|--crash-log] [--uefi-img|--iso]" >&2
            exit 2
            ;;
    esac
done

if ! command -v qemu-system-x86_64 >/dev/null 2>&1; then
    echo "[QEMU] ERROR: 'qemu-system-x86_64' no está instalado." >&2
    echo "[QEMU] En CachyOS/Arch: sudo pacman -Syu --needed qemu-system-x86 edk2-ovmf nasm libisoburn" >&2
    exit 1
fi

find_first_file() {
    for path in "$@"; do
        if [[ -f "$path" ]]; then
            echo "$path"
            return 0
        fi
    done
    return 1
}

OVMF_CODE="$(find_first_file \
    "/usr/share/edk2/x64/OVMF_CODE.4m.fd" \
    "/usr/share/edk2-ovmf/x64/OVMF_CODE.4m.fd" \
    "/usr/share/edk2/x64/OVMF_CODE.fd" \
    "/usr/share/edk2-ovmf/x64/OVMF_CODE.fd" \
    "/usr/share/OVMF/OVMF_CODE_4M.fd" \
    "/usr/share/OVMF/OVMF_CODE.fd" \
    "/usr/share/ovmf/OVMF.fd" || true)"

if [[ -z "$OVMF_CODE" ]]; then
    echo "[QEMU] ERROR: no se encontró firmware OVMF (instalá 'edk2-ovmf')." >&2
    exit 1
fi

OVMF_VARS_TEMPLATE="$(find_first_file \
    "/usr/share/edk2/x64/OVMF_VARS.4m.fd" \
    "/usr/share/edk2-ovmf/x64/OVMF_VARS.4m.fd" \
    "/usr/share/edk2/x64/OVMF_VARS.fd" \
    "/usr/share/edk2-ovmf/x64/OVMF_VARS.fd" \
    "/usr/share/OVMF/OVMF_VARS_4M.fd" \
    "/usr/share/OVMF/OVMF_VARS.fd" || true)"

PFLASH_ARGS=(
    -drive "if=pflash,format=raw,readonly=on,file=$OVMF_CODE"
)
OVMF_VARS_TMP=""
cleanup() {
    if [[ -n "$OVMF_VARS_TMP" && -f "$OVMF_VARS_TMP" ]]; then
        rm -f "$OVMF_VARS_TMP"
    fi
}
trap cleanup EXIT

if [[ -n "$OVMF_VARS_TEMPLATE" ]]; then
    OVMF_VARS_TMP="$(mktemp /tmp/roket-ovmf-vars.XXXXXX.fd)"
    cp "$OVMF_VARS_TEMPLATE" "$OVMF_VARS_TMP"
    PFLASH_ARGS+=(-drive "if=pflash,format=raw,file=$OVMF_VARS_TMP")
fi

DRIVE_ARGS=()
if [[ "$IMAGE_MODE" == "iso" ]] || [[ "$IMAGE_MODE" == "auto" && ! -f "$BUILD_DIR/roket-uefi.img" && -f "$BUILD_DIR/roket.iso" ]]; then
    if [[ ! -f "$BUILD_DIR/roket.iso" ]]; then
        echo "[QEMU] ERROR: no existe $BUILD_DIR/roket.iso. Ejecutá ./scripts/build-image.sh primero." >&2
        exit 1
    fi
    DRIVE_ARGS=(-cdrom "$BUILD_DIR/roket.iso")
elif [[ -f "$BUILD_DIR/roket-uefi.img" ]]; then
    DRIVE_ARGS=(
        -drive "if=none,id=bootdisk,format=raw,file=$BUILD_DIR/roket-uefi.img"
        -device "virtio-blk-pci,drive=bootdisk"
    )
    if [[ -f "$BUILD_DIR/roket-ext4.img" ]]; then
        DRIVE_ARGS+=(
            -drive "if=none,id=ext4disk,format=raw,file=$BUILD_DIR/roket-ext4.img"
            -device "virtio-blk-pci,drive=ext4disk"
        )
    fi
else
    echo "[QEMU] ERROR: no existe imagen en $BUILD_DIR/. Ejecutá ./scripts/build-image.sh primero." >&2
    exit 1
fi

KVM_ARGS=()
if [[ -r /dev/kvm && -w /dev/kvm && "$MODE" != "crash-log" ]]; then
    KVM_ARGS=(-enable-kvm -cpu host)
else
    KVM_ARGS=(-cpu qemu64)
fi

GPU_ARGS=()
NET_ARGS=()
DEVICE_HELP="$(qemu-system-x86_64 -device help 2>/dev/null || true)"
if grep -Fq '"virtio-gpu-pci"' <<<"$DEVICE_HELP" && grep -Fq '"virtio-gpu-device"' <<<"$DEVICE_HELP"; then
    GPU_ARGS=(-vga none -device virtio-gpu-pci,xres=640,yres=360)
fi
if grep -Fq '"virtio-net-pci"' <<<"$DEVICE_HELP"; then
    GUEST_HTTP_CMD="sh -c 'head -n 1 >/dev/null; printf \"HTTP/1.0 200 OK\\r\\nContent-Length: 18\\r\\n\\r\\nroket-tcp-http-ok\\n\"'"
    NET_ARGS=(-netdev "user,id=net0,guestfwd=tcp:10.0.2.100:80-cmd:$GUEST_HTTP_CMD" -device virtio-net-pci,netdev=net0)
fi

INPUT_ARGS=()
if grep -Fq '"virtio-keyboard-pci"' <<<"$DEVICE_HELP"; then
    INPUT_ARGS+=(-device virtio-keyboard-pci)
fi
if grep -Fq '"virtio-tablet-pci"' <<<"$DEVICE_HELP"; then
    INPUT_ARGS+=(-device virtio-tablet-pci)
elif grep -Fq '"virtio-mouse-pci"' <<<"$DEVICE_HELP"; then
    INPUT_ARGS+=(-device virtio-mouse-pci)
fi

BASE_ARGS=(
    -machine q35
    -smp 4
    -m 1024M
    -no-reboot
    -monitor none
    -serial stdio
    "${GPU_ARGS[@]}"
    "${INPUT_ARGS[@]}"
    "${NET_ARGS[@]}"
    "${PFLASH_ARGS[@]}"
    "${KVM_ARGS[@]}"
    "${DRIVE_ARGS[@]}"
)

DEBUG_EXIT_ARGS=(
    -device "isa-debug-exit,iobase=0xf4,iosize=0x04"
)

case "$MODE" in
    gui)
        if [[ ${#GPU_ARGS[@]} -eq 0 ]]; then
            echo "[QEMU] ERROR: falta soporte de virtio-gpu-pci en QEMU." >&2
            echo "[QEMU] Instalá: sudo pacman -S --needed qemu-hw-display-virtio-gpu qemu-hw-display-virtio-gpu-pci qemu-ui-gtk" >&2
            exit 1
        fi
        DISPLAY_DRV="gtk"
        if ! qemu-system-x86_64 -display help 2>/dev/null | grep -Eq '^gtk$'; then
            if qemu-system-x86_64 -display help 2>/dev/null | grep -Eq '^sdl$'; then
                DISPLAY_DRV="sdl"
            else
                echo "[QEMU] ERROR: no hay backend gráfico (gtk/sdl). Instalá 'qemu-ui-gtk' o 'qemu-ui-sdl'." >&2
                exit 1
            fi
        fi
        echo "[QEMU] Modo gráfico ($DISPLAY_DRV) con virtio-gpu-pci (cerrá la ventana para salir)..."
        exec qemu-system-x86_64 "${BASE_ARGS[@]}" -display "$DISPLAY_DRV"
        ;;
    interactive)
        echo "[QEMU] Modo interactivo serial (Ctrl-A X para salir)..."
        exec qemu-system-x86_64 "${BASE_ARGS[@]}" -display none
        ;;
    debug)
        echo "[QEMU] Esperando GDB en localhost:1234..."
        exec qemu-system-x86_64 "${BASE_ARGS[@]}" -display none "${DEBUG_EXIT_ARGS[@]}" -no-shutdown -s -S </dev/null
        ;;
    crash-log)
        CRASH_LOG="/tmp/qemu-crash.log"
        echo "[QEMU] Modo triage de crash -> $CRASH_LOG"
        set +e
        timeout "${TIMEOUT_SECS}s" qemu-system-x86_64 "${BASE_ARGS[@]}" -display none "${DEBUG_EXIT_ARGS[@]}" \
            -no-shutdown -d int,cpu_reset,guest_errors -D "$CRASH_LOG" </dev/null
        STATUS=$?
        set -e
        echo "[QEMU] Finalizado (exit=$STATUS). Revisá $CRASH_LOG."
        exit "$STATUS"
        ;;
    headless)
        set +e
        timeout "${TIMEOUT_SECS}s" qemu-system-x86_64 "${BASE_ARGS[@]}" -display none "${DEBUG_EXIT_ARGS[@]}" </dev/null | tee "$LOG_FILE"
        QEMU_STATUS=${PIPESTATUS[0]}
        set -e

        if grep -Fq "[PANIC]" "$LOG_FILE"; then
            echo "[BOOT-CHECK] FAIL: se detectó [PANIC] en la salida serial." >&2
            exit 1
        fi

        if ! grep -Fq "$EXPECTED_MARKER" "$LOG_FILE"; then
            echo "[BOOT-CHECK] FAIL: no se encontró el marcador '$EXPECTED_MARKER' (qemu exit=$QEMU_STATUS)." >&2
            exit 1
        fi

        # 33 = isa-debug-exit éxito (0x10 << 1 | 1), 0 = salida limpia
        if [[ "$QEMU_STATUS" -ne 33 && "$QEMU_STATUS" -ne 0 ]]; then
            echo "[BOOT-CHECK] FAIL: código de salida inesperado de QEMU ($QEMU_STATUS)." >&2
            exit 1
        fi

        echo "[BOOT-CHECK] PASS: marcador '$EXPECTED_MARKER' verificado (qemu exit=$QEMU_STATUS)."
        ;;
esac
