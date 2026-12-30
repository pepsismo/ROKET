# Especificación: Subsistema PTY Neutro (`/dev/ptmx`, `/dev/pts`) y `roket-sh` Interactivo

## 1. Objetivo
Implementar un subsistema de **pseudo-terminales (PTY)** estrictamente neutro en el núcleo (`kernel/src/object/pty.rs`), exponerlo vía DevFS (`/dev/ptmx` y `/dev/pts/<n>`) en la personalidad Linux con sus `ioctl` estándar, y evolucionar `roket-sh` a una shell interactiva completa con variables de entorno, redirecciones completas, jobs en segundo plano, historial y autocompletado.

## 2. Constantes `ioctl` de Linux verificadas
Verificadas contra `refs/linux/include/uapi/asm-generic/ioctls.h`:

| Constante | Fórmula | Valor | Descripción |
| :--- | :--- | :--- | :--- |
| `TIOCGPTN` | `_IOR('T', 0x30, unsigned int)` | `0x80045430` | Devuelve el índice `n` del PTY slave (`/dev/pts/n`). |
| `TIOCSPTLCK` | `_IOW('T', 0x31, int)` | `0x40045431` | Bloquea (`!= 0`) o desbloquea (`0`) la apertura del slave. |
| `TIOCGWINSZ` | — | `0x5413` | Lee `struct winsize` (8 bytes: `ws_row`, `ws_col`, `ws_xpixel`, `ws_ypixel`). |
| `TIOCSWINSZ` | — | `0x5414` | Establece `struct winsize` dinámico en el PTY. |

## 3. Modelo neutro en el núcleo (`kernel/src/object/pty.rs`)
- Tabla estática de hasta `16` pares activos (`MAX_PTYS = 16`).
- Cada par comparte un `Arc<SpinLock<PtyInner>>` con:
  - Dos colas circulares independientes de `4096` bytes: `m2s` (master → slave) y `s2m` (slave → master).
  - Buffer de línea canónica `line_buf` para modo cooked (`!mode.raw`), con soporte de borrado (`0x7f`/`0x08`) y eco opcional hacia `s2m`.
  - Geometría `(cols, rows)` inicializada a `(80, 25)` y modificable vía `set_console_size`.
  - Estado `locked` (inicia en `true` al abrir `/dev/ptmx`; se desbloquea con `TIOCSPTLCK(0)` antes de permitir abrir `/dev/pts/<n>`).
  - Contadores `master_open` y `slave_open` para EOF (`Ok(0)`) y `BrokenPipe` al cerrar el extremo opuesto, y liberación automática de la ranura cuando ambos llegan a `0`.
- Integración con `poll_status()` para compatibilidad directa con `poll`/`epoll`/`select`.

## 4. Contrato de `roket-sh` (`userland/tests/linux/sh.c`)
- **Variables de entorno**: `export KEY=VAL`, `unset KEY`, `env`, expansión `$VAR` y `$?` (fuera de comillas simples `'...'`), y herencia de `envp` hacia `execve`.
- **Redirecciones**: `< file` (stdin), `> file` (stdout truncado), `>> file` (stdout append `0x441`) y `2>&1` (`dup2(1, 2)`), tanto en builtins como en binarios externos.
- **Jobs**: sufijo `&` para ejecución en segundo plano, `jobs` (polling con `wait4(..., WNOHANG)`) y `fg [id]`.
- **Edición interactiva** (solo modo REPL, nunca `--test`): modo raw durante la lectura de línea, historial de 16 comandos con `↑`/`↓` (`ESC [ A`/`B`), autocompletado con `Tab` (builtins, directorio actual y `/bin`), borrado visual con Backspace y limpieza con `Ctrl+C`.
