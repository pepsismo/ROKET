# Especificación: Aislamiento de Fallos en Ring 3 (*Fault Isolation*), Entrega de Señales (`rt_sigreturn`) y `Ctrl+C`

## 1. Fuentes de referencia verificadas
- **Linux (`../refs/linux`)**:
  - `arch/x86/entry/syscalls/syscall_64.tbl`: `13 = rt_sigaction`, `14 = rt_sigprocmask`, `15 = rt_sigreturn`, `62 = kill`, `131 = sigaltstack`.
  - `arch/x86/include/uapi/asm/signal.h` (líneas 93–98):
    - `struct sigaction` (`32` bytes en `x86_64`): `sa_handler: u64` (`0`), `sa_flags: u64` (`8`), `sa_restorer: u64` (`16`), `sa_mask: u64` (`24`).
    - Flags: `SA_NOCLDSTOP = 1`, `SA_SIGINFO = 4`, `SA_RESTORER = 0x0400_0000`, `SA_ONSTACK = 0x0800_0000`, `SA_RESTART = 0x1000_0000`, `SA_NODEFER = 0x4000_0000`, `SA_RESETHAND = 0x8000_0000`.
    - Especiales: `SIG_DFL = 0`, `SIG_IGN = 1`.
  - `arch/x86/include/asm/sigframe.h` y `arch/x86/include/uapi/asm/sigcontext.h` + verificación ABI GCC `x86_64-linux-gnu`:
    - `sizeof(ucontext_t) == 968`: `uc_flags@0` (`8`), `uc_link@8` (`8`), `uc_stack@16` (`24`), `uc_mcontext@40` (`256`, índices `REG_R8=0 .. REG_R15=7, REG_RDI=8, REG_RSI=9, REG_RBP=10, REG_RBX=11, REG_RDX=12, REG_RAX=13, REG_RCX=14, REG_RSP=15, REG_RIP=16, REG_EFL=17, REG_CSGSFS=18, REG_ERR=19, REG_TRAPNO=20, REG_OLDMASK=21, REG_CR2=22`), `uc_sigmask@296` (`8` bytes efectivos).
    - `rt_sigframe` (`1104` bytes): `pretcode@0` (`8` bytes = `sa_restorer`), `uc@8` (`968` bytes), `info@976` (`128` bytes: `si_signo@0: i32`, `si_errno@4: i32`, `si_code@8: i32`, `si_addr@16: u64`).
    - Alineación System V AMD64: `uc_base = ((sp - 128 - 1104) & !0xF)`, `frame_sp = uc_base - 8` (`frame_sp % 16 == 8` al entrar a `sa_handler(sig, &info, &uc)`).
  - `wait4` (`wstatus`):
    - Salida normal: `wstatus = (exit_code & 0xFF) << 8` (`WIFEXITED(s)`, `WEXITSTATUS(s)`).
    - Terminado por señal `sig` (`1..=64`): `wstatus = (sig as i32) & 0x7F` (`WIFSIGNALED(s)`, `WTERMSIG(s) == sig`).
- **Windows / Wine (`../refs/wine`)**:
  - `include/ntstatus.h` & `dlls/kernel32/process.c`:
    - `STATUS_ACCESS_VIOLATION = 0xC000_0005`, `STATUS_ILLEGAL_INSTRUCTION = 0xC000_001D`, `STATUS_FLOAT_INVALID_OPERATION = 0xC000_0090`, `STATUS_INTEGER_DIVIDE_BY_ZERO = 0xC000_0094`, `STILL_ACTIVE = 259`.
    - `BOOL WINAPI GetExitCodeProcess(HANDLE hProcess, LPDWORD lpExitCode)`.

---

## 2. Arquitectura neutra del núcleo (`kernel/`)

### 2.1 Aislamiento estricto CPL3 vs CPL0 (`kernel/src/arch/x86_64/idt.rs`)
- `isr_common_stub` e `irq_common_stub` pasan `&mut InterruptFrame` y `&mut SavedRegisters` a `exception_dispatch` e `irq_dispatch`.
- Si una excepción no recuperable ocurre en **`CPL0` (`(frame.cs & 3) == 0`)**: mantiene el volcado determinístico `[EXCEPTION]` y finaliza con `qemu::exit(Failure)`.
- Si una excepción no recuperable ocurre en **`CPL3` (`(frame.cs & 3) == 3`)**:
  1. Construye `UserFaultInfo { vector, error_code, fault_addr }` (sin tipos ni números de señal de ningún SO).
  2. Invoca el `UserFaultHook` registrado por la personalidad activa del proceso:
     - La personalidad puede redirigir el contexto de usuario (`frame.rip`, `frame.rsp`, `regs.*`) a un manejador Ring 3 (p. ej. `rt_sigaction` en Linux o `UnhandledExceptionFilter` en Windows) y retornar `true` para reanudar con `iretq`.
     - Si no hay manejador o falla la construcción del frame de usuario, el proceso culpable se termina limpiamente con `task::exit_current_process_signaled(term_sig, status_code)`, liberando sus handles y planificando el siguiente hilo listo **sin detener el kernel ni otros procesos**.

### 2.2 Estado neutro de señales y grupo en primer plano (`kernel/src/task/mod.rs`, `object/mod.rs`)
- `Process` almacena de forma opaca:
  - `term_signal: AtomicU8` (`0` salida voluntaria; `> 0` señal/fallo que terminó el proceso).
  - `sig_pending: AtomicU64` (máscara de bits pendientes `0..64`).
  - `sig_actions: SpinLock<[(u64, u64, u64, u64); 65]>` (tuplas opacas `(handler, flags, restorer, mask)`; al hacer `exec`, cualquier `handler > 1` se restablece a `0` conservando `1` = `SIG_IGN`).
  - `alt_stack: SpinLock<(u64, i32, u64)>` (`(ss_sp, ss_flags, ss_size)` para `sigaltstack`).
- `FOREGROUND_PID: AtomicU64`: actualizado mientras un proceso padre espera a un hijo interactivo; en modo consola *cooked* (`!mode.raw`), el carácter `0x03` (`Ctrl+C`) imprime `^C\n`, limpia la cola de entrada y envía la señal `2` (`SIGINT`) al proceso en primer plano sin afectar el modo *raw* (usado por editores TUI como Microsoft Edit).

---

## 3. Traducción en personalidades (`subsystems/`)
- **Linux (`subsystems/linux/`)**:
  - `sys_rt_sigaction (13)` lee/escribe `KernelSigAction` (`32` bytes) real; `sys_sigaltstack (131)` persiste/consulta `StackT64` real.
  - `deliver_signal_to_frame` empuja `rt_sigframe` (`1104` bytes) en el stack de usuario (o `sigaltstack` si `SA_ONSTACK`), actualiza `sig_mask` (`old_mask | sa_mask | bit(sig)` salvo `SA_NODEFER`), aplica `SA_RESETHAND` si corresponde, y apunta `RIP = sa_handler`, `RDI = sig`, `RSI = &info`, `RDX = &uc`.
  - `SYS_RT_SIGRETURN (15)` restaura `uc_mcontext` + `uc_sigmask` y retorna a Ring 3 mediante `iretq` (preservando `RCX` y `R11` intactos).
- **Windows (`subsystems/windows/`)**:
  - Fallos CPL3 mapean `#PF/#GP/#SS` -> `STATUS_ACCESS_VIOLATION (0xC0000005)`, `#UD` -> `STATUS_ILLEGAL_INSTRUCTION (0xC000001D)`, `#DE` -> `STATUS_INTEGER_DIVIDE_BY_ZERO (0xC0000094)`.
  - `kernel32!SetUnhandledExceptionFilter` almacena el filtro en `[peb + 0x1E0]` y `kernel32!GetExitCodeProcess` (`SSN 0x105B @ 0x8F0`) permite consultar el código de salida/excepción de procesos hijos (`ProcessObject`).
- **macOS (`subsystems/macos/`)**:
  - Fallos CPL3 terminan el proceso con señal BSD (`SIGSEGV=11`, `SIGILL=4`, `SIGFPE=8`) reportada en `wait4` (`wstatus = sig`).
