# Especificación: Shell POSIX Real `/bin/sh` (`userland/utils/sh_posix.rs`)

## 1. Objetivo
Proveer un intérprete POSIX real y scriptable en **`/bin/sh`** (ELF64 static-PIE compilado con `rustc --target x86_64-unknown-linux-musl`) capaz de ejecutar scripts `.sh`, comandos `-c` y sesiones interactivas invocando de forma transparente binarios **Linux ELF64**, **Windows PE32+** y **macOS Mach-O**.

## 2. Modos de invocación
- `/bin/sh -c "<script>" [arg0 [args...]]`
- `/bin/sh <script.sh> [args...]`
- `/bin/sh` (REPL interactivo con prompt `sh:<cwd>$ `)

## 3. Gramática y características soportadas
- **Comillas y expansión**: `'...'` (literal), `"..."` (con expansión), escape `\`, comentarios `# ...`, variables `$VAR`, `${VAR}`, `$?`, `$#`, `$0..$9`, `$@` y sustitución de comandos `$(...)`.
- **Listas y operadores**: `;`, `\n`, `&&`, `||`, pipelines `|` (builtins y binarios externos en cualquier etapa).
- **Redirecciones**: `< file`, `> file`, `>> file`, `2>&1`.
- **Control de flujo**:
  - `if <cond>; then <body> [elif <cond>; then <body>]... [else <body>] fi`
  - `for <var> in <items...>; do <body> done`
  - `while <cond>; do <body> done`
- **Builtins**: `cd`, `pwd`, `echo` (`-n`), `printf`, `export`, `unset`, `env`, `test`/`[` (`-f`, `-d`, `-e`, `-z`, `-n`, `=`, `!=`, `-eq`, `-ne`, `-lt`, `-le`, `-gt`, `-ge`, `!`), `true`, `false`, `exit`, `shift`, `.`/`source`, `which`, `type`.
- **Resolución híbrida de `$PATH`**: busca en `$PATH` (por defecto `/bin:/c/Windows/System32:/boot`) con sufijos opcionales `.elf`, `.exe` y `.macho`.

## 4. Verificación en `roket-sh --test`
- `/bin/sh -c 'X=roket; if [ "$X" = "roket" ]; then echo sh-if-ok; fi' | grep sh-if-ok`
- `/bin/sh -c 'for i in a b c; do echo item-$i; done' | grep item-b`
- `/bin/sh -c 'N=$(wc -l < /etc/os-release); echo lines=$N' | grep lines=`
- `/bin/sh /home/roket/demo.sh | grep demo-sh-ok`
