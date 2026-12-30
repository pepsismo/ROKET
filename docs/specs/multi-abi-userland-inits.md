# Especificación: Gestores de servicios en espacio de usuario por personalidad

Estado: Verificado para implementación en `roket` v0.1.0.

## Principio de arquitectura
El núcleo (`kernel/`) permanece 100% neutro: no conoce `systemd`, `SCM` ni `launchd`. Cada personalidad ejecuta su propio gestor de servicios en espacio de usuario sobre las primitivas neutras del núcleo (`AF_UNIX`, `VFS`, registro Win32 vía `advapi32.dll`, `fork`/`execve`/`wait4`).

## 1. Linux: `roket-systemd` + `systemctl`
- Binarios: `/bin/roket-systemd.elf`, `/bin/systemctl.elf` (`-nostdlib -fPIE -pie`, x86_64 Linux ABI).
- Directorio de unidades: `/etc/systemd/system/*.service` (formato INI mínimo: `Description=`, `ExecStart=`).
- Canal de control: socket `AF_UNIX` `SOCK_STREAM` en `/tmp/systemd.sock`.
- Protocolo de texto línea-por-línea:
  - `LIST` → `<unidad> <estado> <descripción>\n` por cada unidad.
  - `STATUS <unidad>` → `<unidad> <estado> pid=<pid> exec=<exec> desc=<descripción>\n`.
  - `START <unidad>` → ejecuta `ExecStart` vía `fork(57)` + `execve(59)` y responde `<unidad> active pid=<pid>\n`.
  - `STOP <unidad>` → marca estado `stopped` y responde `<unidad> stopped\n`.
  - `SHUTDOWN` → responde `shutting-down\n`, borra `/tmp/systemd.sock` y sale con código 0.
- `systemctl` reintenta `connect("/tmp/systemd.sock")` hasta 20 veces con pausas de 5 ms (`nanosleep(35)`) para eliminar carreras tras `roket-systemd &`.

## 2. Windows: `services.exe` (SCM) + `sc.exe`
- Binarios: `/c/Windows/System32/services.exe`, `/c/Windows/System32/sc.exe` (PE32+, MinGW `-nostdlib -e _start -Wl,--dynamicbase`, enlazados contra `advapi32.dll` y `kernel32.dll`).
- Base de datos de servicios: registro Win32 bajo `HKLM\SYSTEM\CurrentControlSet\Services\<Nombre>`:
  - `DisplayName` (`REG_SZ`)
  - `ImagePath` (`REG_SZ`)
  - `Start` (`REG_DWORD`, `2` = AUTO_START)
  - `State` (`REG_SZ`, `"RUNNING"` / `"STOPPED"`)
- `services --boot` inicializa la entrada `RoketWinSvc` (`C:\Windows\System32\sysinfo.exe`, `State="RUNNING"`).
- `sc` soporta `query <Nombre>`, `create <Nombre> binPath= <Ruta>`, `start <Nombre>`, `stop <Nombre>`.

## 3. macOS: `launchd.macho`
- Binario: `/bin/launchd.macho` (Mach-O 64-bit, `BSD_SYSCALL(nr) = 0x2000000 | nr`: `exit=1`, `read=3`, `write=4`, `open=5`, `close=6`).
- Directorio de daemons: `/Library/LaunchDaemons/com.roket.agent.plist`.
- Parsea las etiquetas XML `<key>Label</key><string>...</string>` y `<key>ProgramArguments</key><array><string>...</string>`.
- Con `--list` imprime el formato estándar:
  ```text
  PID	Status	Label
  -	0	com.roket.agent
  ```
