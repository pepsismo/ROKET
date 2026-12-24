# Especificación Fase 5: Pipes Bloqueantes con EOF, `fcntl`, Sincronización Neutra (`futex` / `ulock` / `Event`) y Pipelines Multi-ABI

## 1. Referencias Primarias Verificadas (`../refs/`)

### Linux (`x86_64`)
- `../refs/linux/arch/x86/entry/syscalls/syscall_64.tbl`:
  - `22` (`pipe`), `72` (`fcntl`), `202` (`futex`), `292` (`dup3`), `293` (`pipe2`).
- `../refs/linux/include/uapi/asm-generic/fcntl.h` & `../refs/linux/include/uapi/linux/fcntl.h`:
  - `O_APPEND = 0x400` (`1 << 10`), `O_NONBLOCK = 0x800` (`1 << 11`), `O_CLOEXEC = 0x80000` (`1 << 19`).
  - `F_DUPFD = 0`, `F_GETFD = 1`, `F_SETFD = 2`, `F_GETFL = 3`, `F_SETFL = 4`, `F_DUPFD_CLOEXEC = 1030` (`1024 + 6`).
  - `FD_CLOEXEC = 1`.
- `../refs/linux/include/uapi/linux/futex.h`:
  - `FUTEX_WAIT = 0`, `FUTEX_WAKE = 1`, `FUTEX_PRIVATE_FLAG = 128`, `FUTEX_CLOCK_REALTIME = 256`.
  - Comando efectivo: `cmd = op & ~(FUTEX_PRIVATE_FLAG | FUTEX_CLOCK_REALTIME)`.
- `../refs/linux/include/uapi/asm-generic/errno-base.h` & `errno.h`:
  - `EAGAIN = 11`, `EPIPE = 32`, `ETIMEDOUT = 110`.

### macOS / Darwin (`x86_64`, clase BSD `0x2000000 | nr`)
- `../refs/xnu/bsd/kern/syscalls.master`:
  - `42` (`pipe`), `92` (`fcntl`), `406` (`fcntl_nocancel`), `515` (`ulock_wait`), `516` (`ulock_wake`).
- `../refs/xnu/bsd/kern/sys_pipe.c` (líneas 392-417):
  - `pipe(void)` **no** recibe puntero de usuario en la syscall cruda: devuelve `retval[0] = rfd` en `RAX` y `retval[1] = wfd` en `RDX` con `RFLAGS.CF = 0`.
- `../refs/xnu/bsd/sys/fcntl.h`:
  - `O_NONBLOCK = 0x0004`, `O_APPEND = 0x0008`, `O_CLOEXEC = 0x01000000`.
  - `F_DUPFD = 0`, `F_GETFD = 1`, `F_SETFD = 2`, `F_GETFL = 3`, `F_SETFL = 4`, `F_DUPFD_CLOEXEC = 67`.
  - `FD_CLOEXEC = 1`.
- `../refs/xnu/bsd/sys/ulock.h` & `../refs/xnu/bsd/kern/sys_ulock.c` (líneas 497-679, 881-1002):
  - `UL_COMPARE_AND_WAIT = 1`, `UL_COMPARE_AND_WAIT_SHARED = 3` (4 bytes), `UL_COMPARE_AND_WAIT64 = 5`, `UL_COMPARE_AND_WAIT64_SHARED = 6` (8 bytes).
  - `ULF_WAKE_ALL = 0x00000100`.
  - En `ulock_wait(operation, addr, value, timeout_us)`: si `*addr != value`, retorna **`0` (`CF = 0`)** (a diferencia de Linux `futex`, que retorna `-EAGAIN`); si `timeout_us > 0` expira, retorna `ETIMEDOUT = 60` (`CF = 1`).
  - En `ulock_wake(operation, addr, wake_value)`: si no hay hilos esperando en `addr`, retorna `ENOENT = 2` (`CF = 1`); si despierta `>= 1` hilo, retorna `0` (`CF = 0`).
- `../refs/xnu/bsd/sys/errno.h`:
  - `ENOENT = 2`, `EAGAIN = 35`, `EPIPE = 32`, `ETIMEDOUT = 60`.

### Windows (`x86_64` PE32+ / Win32 `kernel32.dll` + `ntdll.dll`)
- `../refs/wine/include/winbase.h` & `../refs/wine/include/winerror.h` & `../refs/wine/include/ntstatus.h`:
  - `CreatePipe(PHANDLE hReadPipe, PHANDLE hWritePipe, LPSECURITY_ATTRIBUTES lpPipeAttributes, DWORD nSize) -> BOOL`
  - `CreateEventA(LPSECURITY_ATTRIBUTES lpEventAttributes, BOOL bManualReset, BOOL bInitialState, LPCSTR lpName) -> HANDLE`
  - `SetEvent(HANDLE hEvent) -> BOOL`
  - `ResetEvent(HANDLE hEvent) -> BOOL`
  - `WaitForSingleObject(HANDLE hHandle, DWORD dwMilliseconds) -> DWORD`
  - Constantes: `INFINITE = 0xFFFFFFFF`, `WAIT_OBJECT_0 = 0`, `WAIT_TIMEOUT = 258` (`0x102`), `WAIT_FAILED = 0xFFFFFFFF`, `ERROR_ALREADY_EXISTS = 183`, `ERROR_BROKEN_PIPE = 109`, `STATUS_PIPE_BROKEN = 0xC000014B`.
  - `GetStdHandle`: `STD_INPUT_HANDLE = (DWORD)-10`, `STD_OUTPUT_HANDLE = (DWORD)-11`, `STD_ERROR_HANDLE = (DWORD)-12`.
- `../refs/wine/dlls/kernelbase/file.c` (líneas 3624-3675):
  - `ReadFile` sobre archivo en EOF devuelve `TRUE (1)` con `*lpNumberOfBytesRead = 0`; sobre pipe roto devuelve `FALSE (0)` con `LastError = ERROR_BROKEN_PIPE (109)` y `*lpNumberOfBytesRead = 0` (ambos terminan limpiamente bucles `while (ReadFile(h, buf, sz, &n, NULL) && n > 0)`).

---

## 2. Primitivas Neutras en `kernel/` (Cero Tipos de Subsistema)

### 2.1. Endpoints de Pipe con Conteo RAII de Lectores/Escritores (`kernel/src/object/mod.rs`)
- `PipeObject::pair(capacity: usize) -> (Arc<dyn KernelObject>, Arc<dyn KernelObject>)`:
  - `PipeInner` compartido: `capacity`, `buffer: SpinLock<VecDeque<u8>>`, `readers: AtomicUsize` (`1`), `writers: AtomicUsize` (`1`).
  - `PipeReadEnd` (`Drop` ejecuta `readers.fetch_sub(1, Ordering::AcqRel)`):
    - `read_with_mode(buf, nonblock)`:
      - Si `buf.is_empty()` -> `Ok(0)`.
      - Si `!queue.is_empty()` -> extrae hasta `buf.len()` bytes y retorna `Ok(n)`.
      - Si `queue.is_empty()` y `writers == 0` -> retorna **`Ok(0)` (EOF real)**.
      - Si `nonblock` -> retorna `Err(KernelError::WouldBlock)`.
      - Si bloqueante (`!nonblock`) -> cede CPU cooperativamente hasta que haya datos o `writers == 0`.
  - `PipeWriteEnd` (`Drop` ejecuta `writers.fetch_sub(1, Ordering::AcqRel)`):
    - `write_with_mode(buf, nonblock)`:
      - Si `readers == 0` -> retorna **`Err(KernelError::BrokenPipe)`**.
      - Si `buf.is_empty()` -> `Ok(0)`.
      - En modo `nonblock`: escribe hasta `avail` bytes o retorna `Err(KernelError::WouldBlock)` si `avail == 0`.
      - En modo bloqueante: escribe todo `buf` en fragmentos conforme los lectores drenen la cola, abortando con `Err(KernelError::BrokenPipe)` si `readers` cae a `0` antes de completar (o devolviendo los bytes ya escritos si `written > 0`? En bloqueante, si `readers == 0` tras escribir parcial o total sin lectores vivos: si `readers == 0` al inicio -> `Err(BrokenPipe)`; si cae a `0` a mitad -> `Err(BrokenPipe)`).
- **Cierre inmediato de handles al salir del proceso** (`kernel/src/task/mod.rs`):
  - `exit_current_process` y `kill_process` vacían `*proc.objects.lock_irqsave() = ObjectTable::new(0)` inmediatamente al marcar `exited = true`, garantizando que los extremos de pipe heredados tras `fork` liberen su referencia sin esperar a `wait4`/`reap_process`.

### 2.2. Flags Neutros de Descriptor y de Descripción Abierta (`ObjectTable`)
- Cada `HandleEntry` almacena:
  - `cloexec: bool` (por descriptor: `duplicate` / `duplicate_to` / `duplicate_from(..., false)` lo limpian a `false`; `duplicate_from(..., true)` o `set_cloexec` lo fijan; `ObjectTable::close_cloexec()` se invoca en `exec_replace_current`).
  - `status: Arc<AtomicU32>` compartido entre `dup`/`fork` con bits neutros `HandleStatus::NONBLOCK (1 << 0)` y `HandleStatus::APPEND (1 << 1)`.

### 2.3. Sincronización Neutra (`kernel/src/sync/wait.rs` y `EventObject`)
- `EventObject`:
  - Soporta `manual_reset: bool` + `signaled: AtomicBool`.
  - `wait_timeout(timeout_ns: Option<u64>) -> Result<(), KernelError>`: si `manual_reset == false`, consume la señal atómicamente (`compare_exchange(true, false)`); si el timeout expira devuelve `Err(KernelError::TimedOut)`.
  - Registro opcional de eventos con nombre neutro (`sync::wait::open_or_create_named_event(name, manual_reset, initial) -> (Arc<EventObject>, bool)`).
- Tabla de espera por dirección física (`sync::wait::wait_on_user_addr` / `wake_user_addr`):
  - Traduce `(current_pml4, user_vaddr)` a clave física `(page_phys | page_offset)`, soportando memoria privada por proceso y memoria compartida.
  - Valida alineación (`4` o `8` bytes) y lee atómicamente bajo el spinlock de la cola antes de encolar el hilo para evitar *lost wakeups*.

### 2.4. Stdin (`STD_INPUT_HANDLE`) en Windows para Pipelines Multi-ABI
- En Win32 `HANDLE == 0` es inválido (`NULL`), mientras que el descriptor estándar de entrada en `ObjectTable` vive en `HandleId(0)`.
- `GetStdHandle(STD_INPUT_HANDLE = -10)` retorna el pseudo-handle etiquetado `WIN_STD_INPUT_HANDLE = 0x0001_0000`, que `translate_win_handle` traduce directamente a `HandleId(0)`. `STD_OUTPUT_HANDLE (-11)` mantiene `0x4 -> HandleId(1)` y `STD_ERROR_HANDLE (-12)` mantiene `0x8 -> HandleId(2)`.

---

## 3. Números de Syscall, Convenciones y Errores por Personalidad

| Personalidad | Servicio / Syscall | Código / SSN | Retorno éxito | Errores principales |
| :--- | :--- | :--- | :--- | :--- |
| **Linux** | `pipe(pipefd)` | `22` | `0` | `-EFAULT`, `-ENOMEM` |
| **Linux** | `pipe2(pipefd, flags)` | `293` | `0` | `-EINVAL`, `-EFAULT` |
| **Linux** | `dup3(old, new, flags)` | `292` | `new` | `-EBADF`, `-EINVAL` (`old == new`) |
| **Linux** | `fcntl(fd, cmd, arg)` | `72` | `fd` / flags / `0` | `-EBADF`, `-EINVAL` |
| **Linux** | `futex(uaddr, op, val, timeout, ...)` | `202` | `0` / `woken` | `-EAGAIN`, `-ETIMEDOUT (110)`, `-EFAULT`, `-EINVAL` |
| **macOS** | `pipe()` | `0x200002A` (`42`) | `RAX=rfd, RDX=wfd, CF=0` | `ENOMEM` (`CF=1`) |
| **macOS** | `fcntl(fd, cmd, arg)` | `0x200005C` (`92`), `406` | `fd` / flags / `0` (`CF=0`) | `EBADF`, `EINVAL` (`CF=1`) |
| **macOS** | `ulock_wait(op, addr, val, timeout_us)` | `0x2000203` (`515`) | `0` (`CF=0`, incl. mismatch) | `ETIMEDOUT (60)`, `EINVAL`, `EFAULT` (`CF=1`) |
| **macOS** | `ulock_wake(op, addr, wake_val)` | `0x2000204` (`516`) | `0` (`CF=0`) | `ENOENT (2)`, `EINVAL` (`CF=1`) |
| **Windows** | `CreatePipe(&hR, &hW, sa, size)` | `0x1045` | `1` (`TRUE`) | `0` (`FALSE`) |
| **Windows** | `CreateEventA(sa, manual, init, name)` | `0x1046` | `HANDLE` (`!= 0`) | `0` (`NULL`); `LastError=183` si ya existía |
| **Windows** | `SetEvent(hEvent)` / `ResetEvent(hEvent)` | `0x1047` / `0x1048` | `1` (`TRUE`) | `0` (`FALSE`) |
| **Windows** | `WaitForSingleObject(h, ms)` | `0x1043` | `WAIT_OBJECT_0 (0)` | `WAIT_TIMEOUT (258)`, `WAIT_FAILED (0xFFFFFFFF)` |

---

## 4. Plan de Verificación en QEMU (`./scripts/run-qemu.sh --headless`)
1. **Self-test del kernel (`[TEST:objects] PASS`)**: verifica `PipeObject::pair` (lectura tras escritura, `Ok(0)` EOF al cerrar `write_end`, `Err(BrokenPipe)` al cerrar `read_end`) y `EventObject` manual/auto-reset.
2. **Linux (`[TEST:linux-c] PASS`)**: prueba `pipe`/`pipe2`, `fcntl` (`F_GETFD`/`F_SETFD`/`F_DUPFD_CLOEXEC`/`F_GETFL`/`F_SETFL` con `O_NONBLOCK`), pipe bloqueante padre-hijo con `nanosleep` + EOF + `-EPIPE`, y `futex` (`-EAGAIN` en mismatch, `-ETIMEDOUT` con timeout, `FUTEX_WAKE`).
3. **macOS (`[TEST:macos-c] PASS`)**: prueba `BSD_PIPE (42)` con doble registro `RAX/RDX`, `BSD_FCNTL (92)`, pipe bloqueante + EOF + `EPIPE`, y `ulock_wait`/`ulock_wake` (`0` en mismatch, `ETIMEDOUT=60` en timeout, `ENOENT=2` sin waiters).
4. **Windows (`[TEST:win32-k32] PASS`)**: prueba `CreatePipe` + `CloseHandle(hWrite)` + `ReadFile` EOF, `CreateEventA` (auto-reset, manual-reset y con nombre + `ERROR_ALREADY_EXISTS`), `SetEvent`, `ResetEvent` y `WaitForSingleObject` (`WAIT_OBJECT_0` y `WAIT_TIMEOUT`).
5. **Pipeline Multi-ABI en `roket-sh` (`[TEST:cross-abi-pipe] PASS` y `[TEST:roket-sh] PASS`)**:
   - Ejecuta `echo hello-from-linux | win32_app --pipe-tag | mac_app --pipe-verify` conectando en vivo 3 procesos de **Linux ELF64 -> Windows PE32+ -> macOS Mach-O 64-bit** mediante pipes anónimos bloqueantes del kernel con propagación real de EOF.
