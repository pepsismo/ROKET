# Windows Console API Phase 4 Specification (`docs/specs/windows-console-phase4.md`)

Status: **Implemented / Verified** (Phase 4 of Windows personality roadmap).

## 1. New `kernel32.dll` Console Exports, SSNs & Stub Offsets

| Export | SSN | Stub Offset |
| --- | --- | --- |
| `SetConsoleCursorPosition` | `0x10BB` | `0xE90` |
| `SetConsoleTextAttribute` | `0x10BC` | `0xEA0` |
| `ReadConsoleInputA` | `0x10BD` | `0xEB0` |
| `ReadConsoleInputW` | `0x10BE` | `0xEC0` |
| `PeekConsoleInputA` | `0x10BF` | `0xED0` |
| `PeekConsoleInputW` | `0x10C0` | `0xEE0` |
| `GetNumberOfConsoleInputEvents` | `0x10C1` | `0xEF0` |
| `WriteConsoleOutputCharacterA` | `0x10C2` | `0xF00` |
| `FillConsoleOutputCharacterA` | `0x10C3` | `0xF10` |
| `FillConsoleOutputAttribute` | `0x10C4` | `0xF20` |
| `SetConsoleTitleA` | `0x10C5` | `0xF30` |
| `SetConsoleTitleW` | `0x10C6` | `0xF40` |
| `GetConsoleCP` | `0x10C7` | `0xF50` |
| `GetConsoleOutputCP` | `0x10C8` | `0xF60` |
| `SetConsoleCtrlHandler` | `0x10C9` | `0xF70` |
| `FlushConsoleInputBuffer` | `0x10CA` | `0xF80` |
| `GetConsoleCursorInfo` | `0x10CB` | `0xF90` |
| `SetConsoleCursorInfo` | `0x10CC` | `0xFA0` |

## 2. Verified ABI Struct Layouts (x86_64)

- **`INPUT_RECORD`** (20 bytes):
  - `EventType: u16` @ `0` (`KEY_EVENT = 1`)
  - `KeyEvent.bKeyDown: i32` @ `4`
  - `KeyEvent.wRepeatCount: u16` @ `8`
  - `KeyEvent.wVirtualKeyCode: u16` @ `10`
  - `KeyEvent.wVirtualScanCode: u16` @ `12`
  - `KeyEvent.uChar: u16` @ `14`
  - `KeyEvent.dwControlKeyState: u32` @ `16`
- **`CONSOLE_CURSOR_INFO`** (8 bytes):
  - `dwSize: u32` @ `0`
  - `bVisible: i32` @ `4`

## 3. VT100 / ANSI Translation

- `SetConsoleCursorPosition(h, coord)` stores `(x, y)` and emits `ESC[<y+1>;<x+1>H`.
- `SetConsoleTextAttribute(h, attr)` stores `attr` and emits ANSI SGR color escape `ESC[0;<fg>;<bg>m`.
- `GetConsoleCP` / `GetConsoleOutputCP` return `65001` (UTF-8).
