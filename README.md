# ROKET

ROKET es un sistema operativo experimental para `x86_64`, escrito principalmente en Rust. El proyecto explora una arquitectura de núcleo híbrido con un kernel independiente de ABI y capas de personalidad para ejecutar programas con formatos y convenciones de Linux, Windows y macOS.

El objetivo es construir y probar estas interfaces de forma incremental en QEMU. La presencia de una capa o de programas de prueba no implica compatibilidad completa con esos sistemas operativos.

## Arquitectura

- [`kernel/`](kernel/README.md): núcleo `no_std` para `x86_64-unknown-none`. Reúne las primitivas de CPU, memoria, procesos, sincronización, IPC y dispositivos sin depender de tipos de ABI externos.
- [`subsystems/linux/`](subsystems/linux/README.md), `subsystems/windows/` y `subsystems/macos/`: implementaciones de ABI y formatos de ejecutable específicas de cada personalidad.
- [`userland/tests/`](userland/tests/README.md): programas pequeños de prueba en ELF64, PE32+ y Mach-O que se empaquetan en la imagen para ejercitar las capas del sistema.
- [`docs/specs/`](docs/specs/README.md): contratos y referencias técnicas que guían la implementación de syscalls, estructuras y formatos.
- [`scripts/`](scripts/README.md): compilación de artefactos, creación de imágenes y ejecución en QEMU.

## Requisitos para compilar

Se necesita Rust nightly con los componentes y target declarados en [`rust-toolchain.toml`](rust-toolchain.toml); `rustup` puede instalarlos al entrar al proyecto. También hacen falta herramientas nativas para ensamblar y enlazar binarios de prueba: `as`, `ld`, `gcc`, `objcopy`, `python3` y, para las pruebas Windows, `x86_64-w64-mingw32-gcc` y `x86_64-w64-mingw32-dlltool` (o sus equivalentes en `/opt/llvm-mingw`).

Para crear la imagen UEFI se usan Limine, `dosfstools` y `mtools`. El script puede clonar Limine dentro de `build/limine` si todavía no está disponible, así que la primera compilación puede requerir acceso a la red. La ISO requiere además `xorriso`.

En CachyOS/Arch, las dependencias de arranque QEMU/UEFI indicadas por el script se instalan con:

```bash
sudo pacman -Syu --needed qemu-system-x86 edk2-ovmf nasm libisoburn
```

También se necesitan `dosfstools`, `mtools` y un compilador MinGW-w64 para producir todos los binarios de prueba. Los nombres de paquetes varían entre distribuciones.

## Compilar y arrancar

Desde la raíz del repositorio:

```bash
# Compilar kernel, programas de prueba y una imagen UEFI FAT32
./scripts/build-image.sh

# Arrancar la imagen disponible en QEMU con salida serial y chequeo de arranque
./scripts/run-qemu.sh
```

Opciones útiles:

```bash
./scripts/build-image.sh --release    # Compilación optimizada
./scripts/build-image.sh --iso        # Exigir también la ISO
./scripts/build-image.sh --uefi-only  # Omitir la ISO

./scripts/run-qemu.sh --interactive   # Consola interactiva
./scripts/run-qemu.sh --gui           # Ventana gráfica
./scripts/run-qemu.sh --debug         # QEMU detenido para depuración GDB
./scripts/run-qemu.sh --iso           # Arrancar explícitamente la ISO
```

La imagen UEFI resultante queda en `build/roket-uefi.img`; cuando se genera, la ISO queda en `build/roket.iso`. La salida serial del modo headless se guarda por defecto en `/tmp/roket-boot.log`. Para ajustar el tiempo o la ruta del log se pueden definir `QEMU_TIMEOUT` y `QEMU_SERIAL_LOG`.

## Desarrollo

Las personalidades deben mantenerse fuera de `kernel/`. Antes de implementar una syscall o estructura de ABI, documentá su contrato y fuente de referencia en `docs/specs/`. Los programas de `userland/tests/` sirven como casos reproducibles para las funciones implementadas.

Guías relacionadas:

- [Configuración local y repositorios de referencia](docs/setup-local.md)
- [Especificaciones técnicas](docs/specs/README.md)
- [Pruebas de userland](userland/tests/README.md)
- [Automatización de compilación y QEMU](scripts/README.md)

## Licencia

El código original de ROKET se distribuye bajo **GNU General Public License v2.0 solamente** (`GPL-2.0-only`). Consultá [`LICENSE`](LICENSE) para ver el texto completo. Las versiones modificadas que se distribuyan deben cumplir los términos de GPL-2.0, incluido proporcionar el código fuente correspondiente.

ROKET toma como referencias técnicas las interfaces y comportamientos documentados por **Linux**, **Wine**, **ReactOS**, **Darling** y **XNU**. Se mencionan para describir compatibilidad e investigación de ABI; eso no implica afiliación, aprobación ni patrocinio de esos proyectos. Sus nombres y marcas pertenecen a sus respectivos titulares. La licencia de ROKET no reemplaza ni cambia las licencias de código, herramientas, firmware, documentación u otros materiales de terceros que puedan incorporarse o distribuirse junto con el proyecto: esos componentes conservan sus propios avisos y condiciones.
