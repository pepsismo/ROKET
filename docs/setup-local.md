# Configuración Local: MCP Servers y Repositorios de Referencia

Esta guía documenta la configuración local complementaria para **roket** en Linux (CachyOS / Arch). **No modifica** tu configuración global de Antigravity automáticamente; fusioná manualmente el bloque MCP cuando tengas los servidores instalados.

---

## 1. Plantilla JSON para `mcp_config.json`

Fusioná las entradas deseadas dentro del objeto `"mcpServers"` de tu archivo global (`~/.gemini/config/mcp_config.json`).

- Se usan **rutas absolutas de Linux** (`/usr/bin/...`, `/home/pep/...`) para evitar problemas de `PATH` al ser lanzados por Antigravity.
- Se deja preparado `"disabledTools"` en cada servidor para deshabilitar herramientas ruidosas o de escritura innecesaria y ahorrar ventana de contexto.

```json
{
  "mcpServers": {
    "ghidra-mcp": {
      "command": "/usr/bin/python3",
      "args": [
        "/home/pep/tools/ghidra-mcp/bridge_mcp_ghidra.py",
        "--ghidra-server",
        "http://127.0.0.1:8080/"
      ],
      "env": {
        "PYTHONUNBUFFERED": "1"
      },
      "disabledTools": [
        "rename_function",
        "rename_data",
        "rename_variable",
        "set_function_prototype",
        "set_local_variable_type",
        "set_decompiler_comment",
        "set_disassembly_comment"
      ]
    },
    "gdb-qemu-mcp": {
      "command": "/usr/bin/uv",
      "args": [
        "--directory",
        "/home/pep/tools/gdb-mcp",
        "run",
        "gdb-mcp",
        "--gdb-path",
        "/usr/bin/gdb"
      ],
      "env": {
        "GDB_PATH": "/usr/bin/gdb",
        "QEMU_GDB_TARGET": "localhost:1234"
      },
      "disabledTools": [
        "gdb_write_memory",
        "gdb_set_register",
        "gdb_attach_process"
      ]
    },
    "context7": {
      "command": "/usr/bin/npx",
      "args": [
        "-y",
        "@upstash/context7-mcp@latest"
      ],
      "env": {},
      "disabledTools": []
    }
  }
}
```

### Notas sobre los servidores MCP
- **Ghidra MCP**: requiere tener Ghidra abierto con el plugin GhidraMCP escuchando en `127.0.0.1:8080` y el script puente `bridge_mcp_ghidra.py` clonado en `/home/pep/tools/ghidra-mcp/` (ajustá la ruta si lo ubicás en otro directorio). El listado en `disabledTools` lo deja en modo solo-lectura (decompilación, listados de símbolos, referencias cruzadas y strings).
- **GDB/QEMU MCP**: en CachyOS/Arch, `/usr/bin/gdb` ya viene compilado con `--enable-targets=all` (equivale a `gdb-multiarch`). Para usarlo, levantá QEMU en modo `-s -S` (`localhost:1234`) y conectá desde el servidor MCP; ajustá los nombres de `disabledTools` a las tools exactas del servidor GDB MCP que elijas (p. ej. `gdb-mcp` / `mcp-gdb`).
- **Context7**: requiere `nodejs` y `npm` (`/usr/bin/npx`). Como alternativa sin Node local, también podés instalar el plugin oficial de Context7 desde el Antigravity Marketplace o usar su endpoint Streamable HTTP (`"url": "https://mcp.context7.com/mcp"`).

---

## 2. Repositorios de Referencia Locales (`../refs/`)

Cloná copias superficiales (`--depth 1`) **fuera** del repositorio `roket` (en `/home/pep/Projects/refs/`) para que el flujo `re-to-spec-workflow` pueda auditar firmas, offsets y números de syscall offline sin contaminar este repo ni su historial Git:

```bash
mkdir -p /home/pep/Projects/refs && cd /home/pep/Projects/refs

# Windows ABI / ntdll / Win32 (referencia principal PE/NT)
git clone --depth 1 https://gitlab.winehq.org/wine/wine.git
git clone --depth 1 https://github.com/reactos/reactos.git

# Linux ABI (syscall_64.tbl, uapi, ELF, VFS/MM)
git clone --depth 1 https://github.com/torvalds/linux.git

# macOS / Darwin ABI (Mach-O, syscalls BSD y Mach traps)
git clone --depth 1 https://github.com/darlinghq/darling.git
git clone --depth 1 https://github.com/apple-oss-distributions/xnu.git
```

### Archivos de consulta frecuente en `../refs/`
- **Linux**: `../refs/linux/arch/x86/entry/syscalls/syscall_64.tbl` y `../refs/linux/include/uapi/linux/`
- **Wine**: `../refs/wine/include/winternl.h`, `../refs/wine/include/ntstatus.h`, `../refs/wine/dlls/ntdll/`
- **ReactOS**: `../refs/reactos/sdk/include/ndk/pstypes.h`, `../refs/reactos/ntoskrnl/`
- **XNU / Darling**: `../refs/xnu/bsd/kern/syscalls.master`, `../refs/xnu/osfmk/mach/`, `../refs/darling/src/external/lkm/`
