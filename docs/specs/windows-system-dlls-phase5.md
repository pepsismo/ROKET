# Windows System DLLs Phase 5 Specification (`docs/specs/windows-system-dlls-phase5.md`)

Status: **Implemented / Verified** (Phase 5 of Windows personality roadmap).

## 1. Installed PE32+ System DLLs (`/c/Windows/System32/`)

Compiled with `x86_64-w64-mingw32-gcc -shared -O2 -nostdlib -Wl,--entry=DllMain` against `libkernel32.a`:

| DLL | Exported Functions |
| --- | --- |
| `shlwapi.dll` | `PathFileExistsA/W`, `PathIsDirectoryA/W`, `PathFindFileNameA/W`, `PathFindExtensionA/W`, `PathRemoveFileSpecA/W`, `PathCombineA/W`, `PathAppendA/W`, `StrStrIA`, `StrCmpICA` |
| `shell32.dll` | `CommandLineToArgvW`, `SHGetFolderPathA/W`, `SHGetKnownFolderPath`, `ShellExecuteA/W` |
| `ole32.dll` | `CoInitialize`, `CoInitializeEx`, `CoUninitialize`, `CoTaskMemAlloc`, `CoTaskMemRealloc`, `CoTaskMemFree`, `CoCreateInstance`, `StringFromGUID2` |
| `dwmapi.dll` | `DwmIsCompositionEnabled`, `DwmSetWindowAttribute`, `DwmGetWindowAttribute`, `DwmExtendFrameIntoClientArea`, `DwmFlush` |
| `comctl32.dll` | `InitCommonControls`, `InitCommonControlsEx` |

## 2. Recursive DLL Slot Allocation Invariant

`win_runtime_load_library` in `kernel/src/main.rs` assigns each dynamically loaded DLL a monotonically increasing slot (`NEXT_WIN_DLL_SLOT.fetch_add(1, Ordering::Relaxed) % 1024`) into the `0x0000_0003_0000_0000 + slot * 0x1000_0000` range so recursive dependency loads (`A.dll` → `B.dll`) never collide on base address.

## 3. WinRust Readiness (`/home/pep/Projects/refs/WinRust`)

`WinRust` uses `windows-sys` `0.61.2` (`ReShell`, `rs-shell`, `plugin-launcher`) targeting `x86_64-pc-windows-gnu`/`msvc`. Currently only Linux targets (`x86_64-unknown-linux-gnu`, `x86_64-unknown-linux-musl`, `x86_64-unknown-none`) are installed in `rustup`. Installing `x86_64-pc-windows-gnu` is the next prerequisite to cross-compile `WinRust`/`ReShell` directly.
