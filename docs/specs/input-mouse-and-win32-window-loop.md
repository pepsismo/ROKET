# Especificación: Ratón PS/2 (`IRQ12` IOAPIC), `/dev/input/event0` y Bucle de Ventanas y Mensajes Win32 (`user32.dll`)

## 1. Objetivo
1. Habilitar el puerto auxiliar PS/2 del controlador `i8042` enrutando `ISA IRQ 12` (`GSI 12`) mediante IOAPIC al vector `44` (`MOUSE_VECTOR`), decodificando paquetes PS/2 de 3 bytes sin pérdida de bytes compartidos con `IRQ1` (teclado).
2. Exponer el flujo de puntero mediante `/dev/input/event0` compatible con Linux `evdev` (`poll`/`select`/`epoll`/`read`/`write` de registros de `24` bytes).
3. Implementar en `subsystems/windows/` el subsistema completo de clases, ventanas y cola de mensajes de `user32.dll` (`RegisterClassExA`, `CreateWindowExA`, `ShowWindow`, `UpdateWindow`, `DestroyWindow`, `GetMessageA`, `PeekMessageA`, `TranslateMessage`, `DispatchMessageA`, `PostMessageA`, `PostQuitMessage`, `DefWindowProcA`, `BeginPaint`, `EndPaint`, `InvalidateRect`, `GetClientRect`, `GetCursorPos`) ejecutando el `WndProc` real de la aplicación en Ring 3 bajo convención Win64.

## 2. Layouts y constantes ABI verificados
1. **Controlador `i8042` PS/2 Auxiliar (`0x60`/`0x64`)**:
   - Comando `0xA8`: habilitar puerto auxiliar 2; CCB (`0x20`/`0x60`): activar bit `1` (`IRQ12`) y limpiar bit `5` (reloj auxiliar).
   - Comandos al ratón (`0xD4` prefijo): `0xF6` (*Set Defaults*) + `0xF4` (*Enable Data Reporting*).
   - `STATUS_AUX = 0x20` en puerto `0x64` distingue bytes de ratón (`1`) de scancodes de teclado (`0`) en ambas ISRs (`vector 33` y `vector 44`).
2. **Linux `struct input_event` (`<linux/input.h>`, verificado con GCC `x86_64`)**:
   - Tamaño: **`24` bytes** (`tv_sec: i64 @ 0`, `tv_usec: i64 @ 8`, `type: u16 @ 16`, `code: u16 @ 18`, `value: i32 @ 20`).
   - Tipos y códigos: `EV_SYN = 0` (`SYN_REPORT = 0`), `EV_KEY = 1` (`BTN_LEFT = 0x110`, `BTN_RIGHT = 0x111`, `BTN_MIDDLE = 0x112`), `EV_REL = 2` (`REL_X = 0`, `REL_Y = 1`).
3. **Win64 `user32.dll` (`<windows.h>`, verificado con `_Static_assert` en `x86_64-w64-mingw32-gcc`)**:
   - `WNDCLASSEXA`: **`80` bytes** (`cbSize@0`, `style@4`, `lpfnWndProc@8`, `hbrBackground@48`, `lpszClassName@64`).
   - `MSG`: **`48` bytes** (`hwnd@0`, `message@8`, `wParam@16`, `lParam@24`, `time@32`, `pt.x@36`, `pt.y@40`).
   - `PAINTSTRUCT`: **`72` bytes** (`hdc@0`, `fErase@8`, `rcPaint@12..28`, reservado `28..72`).
   - Mensajes: `WM_CREATE = 0x0001`, `WM_DESTROY = 0x0002`, `WM_SIZE = 0x0005`, `WM_PAINT = 0x000F`, `WM_CLOSE = 0x0010`, `WM_QUIT = 0x0012`, `WM_SHOWWINDOW = 0x0018`, `WM_KEYDOWN = 0x0100`, `WM_CHAR = 0x0102`, `WM_MOUSEMOVE = 0x0200`, `WM_LBUTTONDOWN = 0x0201`, `WM_LBUTTONUP = 0x0202`.

## 3. Mapa de stubs `user32.dll` (`ntdll_stub_vaddr`)
| Símbolo | SSN | Offset stub | Notas |
| :--- | :--- | :--- | :--- |
| `GetDC` | `0x1091` | `0x300` | `NULL` -> `0x00010001` pantalla; `hwnd` -> `0x00030000 \| slot` cliente |
| `RegisterClassExA` | `0x1080` | `0xAB0` | Registra clase y `lpfnWndProc` |
| `CreateWindowExA` | `0x1081` | `0xAC0` | Crea ventana, dibuja marco si `WS_VISIBLE`, encola `WM_CREATE`+`WM_SIZE` |
| `ShowWindow` | `0x1082` | `0xAD0` | Muestra/oculta ventana, marca área cliente sucia (`WM_PAINT`) |
| `UpdateWindow` | `0x1083` | `0xAE0` | Asegura `WM_PAINT` pendiente si la ventana está sucia |
| `DestroyWindow` | `0x1084` | `0xAF0` | Destruye ventana y encola `WM_DESTROY` |
| `GetMessageA` | `0x1085` | `0xB00` | Bloquea/cede CPU hasta mensaje; retorna `0` en `WM_QUIT` |
| `PeekMessageA` | `0x1086` | `0xB10` | Consulta no bloqueante (`PM_NOREMOVE=0`, `PM_REMOVE=1`) |
| `TranslateMessage` | `0x1087` | `0xB20` | Sintetiza `WM_CHAR` desde `WM_KEYDOWN` ASCII |
| `PostMessageA` | `0x1088` | `0xB30` | Encola mensaje asíncrono en la cola del proceso |
| *(interno)* | `0x1089` | — | Consulta `lpfnWndProc` de `hwnd` desde `DispatchMessageA` |
| `PostQuitMessage` | `0x108A` | `0xB40` | Encola `WM_QUIT` con `wParam = nExitCode` |
| `DefWindowProcA` | `0x108B` | `0xB50` | Manejo por defecto (`WM_CLOSE` -> `DestroyWindow`) |
| `BeginPaint` | `0x108C` | `0xB60` | Limpia flag sucio, borra fondo si aplica y rellena `PAINTSTRUCT` |
| `EndPaint` | `0x108D` | `0xB70` | Finaliza ciclo de repintado (`TRUE`) |
| `InvalidateRect` | `0x108E` | `0xB80` | Marca ventana para `WM_PAINT` |
| `GetClientRect` | `0x108F` | `0xB90` | Devuelve `{0, 0, client_w, client_h}` |
| `GetCursorPos` | `0x1090` | `0xBA0` | Devuelve posición actual `(x, y)` del cursor PS/2 |
| `DispatchMessageA` | — | `0xBB0` | Trampolín Ring 3 Win64 (`32` B shadow space) -> `call lpfnWndProc` |
