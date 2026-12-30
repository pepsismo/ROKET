use core::mem::{offset_of, size_of};

use crate::ntstatus::{
    STATUS_ACCESS_VIOLATION, STATUS_END_OF_FILE, STATUS_INVALID_HANDLE, STATUS_INVALID_PARAMETER,
    STATUS_NOT_IMPLEMENTED, STATUS_SUCCESS, from_host_error,
};
use crate::{HostError, MapPerms, SeekWhence, SocketKind, SyscallHost};

const SSN_NT_READ_FILE: u64 = 0x0006;
const SSN_NT_WRITE_FILE: u64 = 0x0008;
const SSN_NT_CLOSE: u64 = 0x000F;
const SSN_NT_ALLOCATE_VIRTUAL_MEMORY: u64 = 0x0018;
const SSN_NT_TERMINATE_PROCESS: u64 = 0x002C;
const SSN_NT_OPEN_FILE: u64 = 0x0033;
const SSN_NT_CREATE_FILE: u64 = 0x0055;
const SSN_WIN32K_FILL_RECT: u64 = 0x1001;
const SSN_WIN32K_SET_TEXT_COLOR: u64 = 0x1002;
const SSN_WIN32K_SET_BK_COLOR: u64 = 0x1003;
const SSN_WIN32K_SET_BK_MODE: u64 = 0x1004;
const SSN_WIN32K_TEXT_OUT_A: u64 = 0x1005;

// Winsock (`ws2_32.dll`) internal syscalls (see docs/specs/macos-windows-sockets.md).
const SSN_WS_SOCKET: u64 = 0x1010;
const SSN_WS_BIND: u64 = 0x1011;
const SSN_WS_SENDTO: u64 = 0x1012;
const SSN_WS_RECVFROM: u64 = 0x1013;
const SSN_WS_CLOSESOCKET: u64 = 0x1014;
const SSN_WS_CONNECT: u64 = 0x1015;
const SSN_WS_SEND: u64 = 0x1016;
const SSN_WS_RECV: u64 = 0x1017;
const SSN_WS_LISTEN: u64 = 0x1018;
const SSN_WS_ACCEPT: u64 = 0x1019;
const SSN_WS_SELECT: u64 = 0x101A;
const SSN_WS_STARTUP: u64 = 0x1020;
const SSN_WS_CLEANUP: u64 = 0x1021;

// Kernel32 extended services (see docs/specs/windows-kernel32-heap-file-time.md).
const SSN_K32_HEAP_ALLOC: u64 = 0x1030;
const SSN_K32_HEAP_FREE: u64 = 0x1031;
const SSN_K32_SLEEP: u64 = 0x1032;
const SSN_K32_GET_TICK_COUNT64: u64 = 0x1033;
const SSN_K32_CREATE_FILE_A: u64 = 0x1034;
const SSN_K32_READ_FILE: u64 = 0x1035;
const SSN_K32_GET_CURRENT_DIRECTORY_A: u64 = 0x1036;
const SSN_K32_SET_CURRENT_DIRECTORY_A: u64 = 0x1037;
const SSN_K32_CREATE_DIRECTORY_A: u64 = 0x1038;
const SSN_K32_MOVE_FILE_A: u64 = 0x1039;
const SSN_K32_SET_FILE_POINTER: u64 = 0x103A;
const SSN_K32_SET_END_OF_FILE: u64 = 0x103B;
const SSN_K32_DELETE_FILE_A: u64 = 0x103C;
const SSN_K32_GET_ENV_VAR_A: u64 = 0x103D;
const SSN_K32_GET_FILE_ATTR_A: u64 = 0x103E;
const SSN_K32_REMOVE_DIR_A: u64 = 0x103F;
const SSN_K32_FIND_FIRST_FILE_A: u64 = 0x1040;
const SSN_K32_FIND_NEXT_FILE_A: u64 = 0x1041;
const SSN_K32_FIND_CLOSE: u64 = 0x1042;
const SSN_K32_WAIT_FOR_SINGLE_OBJECT: u64 = 0x1043;
const SSN_K32_CREATE_PROCESS_A: u64 = 0x1044;
const SSN_K32_CREATE_PIPE: u64 = 0x1045;
const SSN_K32_CREATE_EVENT_A: u64 = 0x1046;
const SSN_K32_SET_EVENT: u64 = 0x1047;
const SSN_K32_RESET_EVENT: u64 = 0x1048;
const SSN_K32_CREATE_THREAD: u64 = 0x1049;
const SSN_K32_EXIT_THREAD: u64 = 0x104A;
const SSN_K32_CREATE_FILE_MAPPING_A: u64 = 0x104B;
const SSN_K32_MAP_VIEW_OF_FILE: u64 = 0x104C;
const SSN_K32_FLUSH_VIEW_OF_FILE: u64 = 0x104D;
const SSN_K32_UNMAP_VIEW_OF_FILE: u64 = 0x104E;

// Advapi32 Registry + Kernel32 CRT runtime services (see docs/specs/procfs-msvcrt-and-registry.md).
const SSN_ADV_REG_CREATE_KEY_EX_A: u64 = 0x1050;
const SSN_ADV_REG_OPEN_KEY_EX_A: u64 = 0x1051;
const SSN_ADV_REG_SET_VALUE_EX_A: u64 = 0x1052;
const SSN_ADV_REG_QUERY_VALUE_EX_A: u64 = 0x1053;
const SSN_ADV_REG_DELETE_VALUE_A: u64 = 0x1054;
const SSN_ADV_REG_CLOSE_KEY: u64 = 0x1055;
const SSN_K32_VIRTUAL_PROTECT: u64 = 0x1056;
const SSN_K32_VIRTUAL_QUERY: u64 = 0x1057;
const SSN_K32_GET_MODULE_HANDLE_A: u64 = 0x1058;
const SSN_K32_LOAD_LIBRARY_A: u64 = 0x1059;
const SSN_K32_GET_PROC_ADDRESS: u64 = 0x105A;
const SSN_K32_GET_EXIT_CODE_PROCESS: u64 = 0x105B;
const SSN_K32_MULTI_BYTE_TO_WIDE_CHAR: u64 = 0x105C;
const SSN_K32_WIDE_CHAR_TO_MULTI_BYTE: u64 = 0x105D;
const SSN_K32_CREATE_FILE_W: u64 = 0x105E;
const SSN_K32_DELETE_FILE_W: u64 = 0x105F;
const SSN_K32_CREATE_DIRECTORY_W: u64 = 0x1060;
const SSN_K32_REMOVE_DIR_W: u64 = 0x1061;
const SSN_K32_GET_FILE_ATTR_W: u64 = 0x1062;
const SSN_K32_GET_CURRENT_DIRECTORY_W: u64 = 0x1063;
const SSN_K32_SET_CURRENT_DIRECTORY_W: u64 = 0x1064;
const SSN_K32_GET_ENV_VAR_W: u64 = 0x1065;
const SSN_K32_GET_MODULE_HANDLE_W: u64 = 0x1066;
const SSN_K32_LOAD_LIBRARY_W: u64 = 0x1067;
const SSN_K32_GET_MODULE_FILE_NAME_A: u64 = 0x1068;
const SSN_K32_GET_MODULE_FILE_NAME_W: u64 = 0x1069;
const SSN_K32_GET_CONSOLE_MODE: u64 = 0x106A;
const SSN_K32_SET_CONSOLE_MODE: u64 = 0x106B;
const SSN_K32_WRITE_CONSOLE_A: u64 = 0x106C;
const SSN_K32_WRITE_CONSOLE_W: u64 = 0x106D;
const SSN_K32_READ_CONSOLE_A: u64 = 0x106E;
const SSN_K32_READ_CONSOLE_W: u64 = 0x106F;
const SSN_K32_GET_CONSOLE_SCREEN_BUFFER_INFO: u64 = 0x1070;
const SSN_ADV_REG_CREATE_KEY_EX_W: u64 = 0x1071;
const SSN_ADV_REG_OPEN_KEY_EX_W: u64 = 0x1072;
const SSN_ADV_REG_SET_VALUE_EX_W: u64 = 0x1073;
const SSN_ADV_REG_QUERY_VALUE_EX_W: u64 = 0x1074;
const SSN_ADV_REG_DELETE_VALUE_W: u64 = 0x1075;

const SSN_U32_REGISTER_CLASS_EX_A: u64 = 0x1080;
const SSN_U32_CREATE_WINDOW_EX_A: u64 = 0x1081;
const SSN_U32_SHOW_WINDOW: u64 = 0x1082;
const SSN_U32_UPDATE_WINDOW: u64 = 0x1083;
const SSN_U32_DESTROY_WINDOW: u64 = 0x1084;
const SSN_U32_GET_MESSAGE_A: u64 = 0x1085;
const SSN_U32_PEEK_MESSAGE_A: u64 = 0x1086;
const SSN_U32_TRANSLATE_MESSAGE: u64 = 0x1087;
const SSN_U32_POST_MESSAGE_A: u64 = 0x1088;
const SSN_U32_GET_WNDPROC: u64 = 0x1089;
const SSN_U32_POST_QUIT_MESSAGE: u64 = 0x108A;
const SSN_U32_DEF_WINDOW_PROC_A: u64 = 0x108B;
const SSN_U32_BEGIN_PAINT: u64 = 0x108C;
const SSN_U32_END_PAINT: u64 = 0x108D;
const SSN_U32_INVALIDATE_RECT: u64 = 0x108E;
const SSN_U32_GET_CLIENT_RECT: u64 = 0x108F;
const SSN_U32_GET_CURSOR_POS: u64 = 0x1090;
const SSN_U32_GET_DC: u64 = 0x1091;
const SSN_GDI_CREATE_PEN: u64 = 0x1092;
const SSN_GDI_SELECT_OBJECT: u64 = 0x1093;
const SSN_GDI_GET_STOCK_OBJECT: u64 = 0x1094;
const SSN_GDI_MOVE_TO_EX: u64 = 0x1095;
const SSN_GDI_LINE_TO: u64 = 0x1096;
const SSN_GDI_RECTANGLE: u64 = 0x1097;
const SSN_GDI_SET_PIXEL: u64 = 0x1098;
const SSN_GDI_CREATE_COMPATIBLE_DC: u64 = 0x1099;
const SSN_GDI_DELETE_DC: u64 = 0x109A;
const SSN_GDI_CREATE_DIB_SECTION: u64 = 0x109B;
const SSN_GDI_BIT_BLT: u64 = 0x109C;
const SSN_U32_DRAW_TEXT_A: u64 = 0x109D;
const SSN_K32_INIT_SRW_LOCK: u64 = 0x109E;
const SSN_K32_ACQUIRE_SRW_EXCL: u64 = 0x109F;
const SSN_K32_RELEASE_SRW_EXCL: u64 = 0x10A0;
const SSN_K32_ACQUIRE_SRW_SHARED: u64 = 0x10A1;
const SSN_K32_RELEASE_SRW_SHARED: u64 = 0x10A2;
const SSN_K32_TRY_ACQUIRE_SRW_EXCL: u64 = 0x10A3;
const SSN_K32_INIT_CV: u64 = 0x10A4;
const SSN_K32_SLEEP_CV_SRW: u64 = 0x10A5;
const SSN_K32_WAKE_CV: u64 = 0x10A6;
const SSN_K32_WAKE_ALL_CV: u64 = 0x10A7;
const SSN_K32_WAIT_FOR_MULTIPLE_OBJECTS: u64 = 0x10A8;
const SSN_K32_TERMINATE_PROCESS: u64 = 0x10A9;
const SSN_K32_CREATE_PROCESS_W: u64 = 0x10AA;
const SSN_K32_GET_COMMAND_LINE_A: u64 = 0x10AB;
const SSN_K32_SET_FILE_POINTER_EX: u64 = 0x10AC;
const SSN_K32_GET_FILE_SIZE_EX: u64 = 0x10AD;
const SSN_K32_GET_FULL_PATH_NAME_A: u64 = 0x10AE;
const SSN_K32_GET_FULL_PATH_NAME_W: u64 = 0x10AF;
const SSN_K32_GET_FILE_ATTRIBUTES_EX_A: u64 = 0x10B0;
const SSN_K32_GET_FILE_ATTRIBUTES_EX_W: u64 = 0x10B1;
const SSN_K32_FIND_FIRST_FILE_W: u64 = 0x10B2;
const SSN_K32_FIND_NEXT_FILE_W: u64 = 0x10B3;
const SSN_K32_MOVE_FILE_EX_A: u64 = 0x10B4;
const SSN_K32_MOVE_FILE_EX_W: u64 = 0x10B5;
const SSN_K32_QUERY_PERF_COUNTER: u64 = 0x10B6;
const SSN_K32_QUERY_PERF_FREQ: u64 = 0x10B7;
const SSN_K32_GET_SYSTEM_INFO: u64 = 0x10B8;
const SSN_K32_DUPLICATE_HANDLE: u64 = 0x10B9;
const SSN_K32_HEAP_REALLOC: u64 = 0x10BA;
const SSN_K32_SET_CONSOLE_CURSOR_POS: u64 = 0x10BB;
const SSN_K32_SET_CONSOLE_TEXT_ATTR: u64 = 0x10BC;
const SSN_K32_READ_CONSOLE_INPUT_A: u64 = 0x10BD;
const SSN_K32_READ_CONSOLE_INPUT_W: u64 = 0x10BE;
const SSN_K32_PEEK_CONSOLE_INPUT_A: u64 = 0x10BF;
const SSN_K32_PEEK_CONSOLE_INPUT_W: u64 = 0x10C0;
const SSN_K32_GET_NUM_CONSOLE_INPUT_EVENTS: u64 = 0x10C1;
const SSN_K32_WRITE_CONSOLE_OUTPUT_CHAR_A: u64 = 0x10C2;
const SSN_K32_FILL_CONSOLE_OUTPUT_CHAR_A: u64 = 0x10C3;
const SSN_K32_FILL_CONSOLE_OUTPUT_ATTR: u64 = 0x10C4;
const SSN_K32_SET_CONSOLE_TITLE_A: u64 = 0x10C5;
const SSN_K32_SET_CONSOLE_TITLE_W: u64 = 0x10C6;
const SSN_K32_GET_CONSOLE_CP: u64 = 0x10C7;
const SSN_K32_GET_CONSOLE_OUTPUT_CP: u64 = 0x10C8;
const SSN_K32_SET_CONSOLE_CTRL_HANDLER: u64 = 0x10C9;
const SSN_K32_FLUSH_CONSOLE_INPUT_BUF: u64 = 0x10CA;
const SSN_K32_GET_CONSOLE_CURSOR_INFO: u64 = 0x10CB;
const SSN_K32_SET_CONSOLE_CURSOR_INFO: u64 = 0x10CC;
const SSN_NT_RTL_STATUS_TO_DOS: u64 = 0x10CD;
const SSN_NT_CREATE_NAMED_PIPE_FILE: u64 = 0x10CE;
const SSN_NT_QUERY_VOL_INFO_FILE: u64 = 0x10CF;
const SSN_U32_FIND_WINDOW_W: u64 = 0x10D0;
const SSN_U32_FIND_WINDOW_EX_W: u64 = 0x10D1;
const SSN_U32_GET_SHELL_WINDOW: u64 = 0x10D2;
const SSN_U32_GET_WIN_THREAD_PID: u64 = 0x10D3;
const SSN_U32_IS_WIN_VISIBLE: u64 = 0x10D4;
const SSN_U32_CHANGE_DISP_W: u64 = 0x10D5;
const SSN_U32_ENUM_DISP_W: u64 = 0x10D6;
const SSN_K32_WAIT_ON_ADDR: u64 = 0x10D7;
const SSN_K32_WAKE_ADDR_SINGLE: u64 = 0x10D8;
const SSN_K32_WAKE_ADDR_ALL: u64 = 0x10D9;
const SSN_K32_ADD_VEH: u64 = 0x10DA;
const SSN_K32_CANCEL_IO: u64 = 0x10DB;
const SSN_K32_COMPARE_STR_ORD: u64 = 0x10DC;
const SSN_K32_CREATE_EVENT_W: u64 = 0x10DD;
const SSN_K32_CREATE_MUTEX_W: u64 = 0x10DE;
const SSN_K32_CREATE_TH32_SNAP: u64 = 0x10DF;
const SSN_K32_CREATE_WAIT_TIMER_EX_W: u64 = 0x10E0;
const SSN_K32_FIND_FIRST_FILE_EX_W: u64 = 0x10E1;
const SSN_K32_FLS_ALLOC: u64 = 0x10E2;
const SSN_K32_FLS_FREE: u64 = 0x10E3;
const SSN_K32_FLS_SET_VALUE: u64 = 0x10E4;
const SSN_K32_FORMAT_MSG_W: u64 = 0x10E5;
const SSN_K32_FREE_CONSOLE: u64 = 0x10E6;
const SSN_K32_GET_ENV_STRINGS_W: u64 = 0x10E7;
const SSN_K32_FREE_ENV_STRINGS_W: u64 = 0x10E8;
const SSN_K32_GET_CUR_PROC: u64 = 0x10E9;
const SSN_K32_GET_CUR_THREAD: u64 = 0x10EA;
const SSN_K32_GET_FILE_INFO_HANDLE: u64 = 0x10EB;
const SSN_K32_GET_FILE_INFO_HANDLE_EX: u64 = 0x10EC;
const SSN_K32_GET_LOCAL_TIME: u64 = 0x10ED;
const SSN_K32_GET_MOD_HANDLE_EX_W: u64 = 0x10EE;
const SSN_K32_GET_OVERLAPPED: u64 = 0x10EF;
const SSN_K32_GET_SYS_DIR_W: u64 = 0x10F0;
const SSN_K32_GET_SYS_TIME_PRECISE: u64 = 0x10F1;
const SSN_K32_GET_USER_UI_LANG: u64 = 0x10F2;
const SSN_K32_GET_WIN_DIR_W: u64 = 0x10F3;
const SSN_K32_IS_THREAD_FIBER: u64 = 0x10F4;
const SSN_K32_MOD32_FIRST_W: u64 = 0x10F5;
const SSN_K32_MOD32_NEXT_W: u64 = 0x10F6;
const SSN_K32_OPEN_PROC: u64 = 0x10F7;
const SSN_K32_QUERY_FULL_PROC_IMG_W: u64 = 0x10F8;
const SSN_K32_RAISE_EXCEPTION: u64 = 0x10F9;
const SSN_K32_READ_FILE_EX: u64 = 0x10FA;
const SSN_K32_RTL_CAPTURE_CTX: u64 = 0x10FB;
const SSN_K32_RTL_LOOKUP_FN: u64 = 0x10FC;
const SSN_K32_RTL_UNWIND_EX: u64 = 0x10FD;
const SSN_K32_RTL_VIRT_UNWIND: u64 = 0x10FE;
const SSN_K32_SET_FILE_INFO_HANDLE: u64 = 0x10FF;
const SSN_K32_SET_FILE_TIME: u64 = 0x1100;
const SSN_K32_SET_STD_HANDLE: u64 = 0x1101;
const SSN_K32_SET_THREAD_STACK_GUAR: u64 = 0x1102;
const SSN_K32_SET_WAIT_TIMER: u64 = 0x1103;
const SSN_K32_SLEEP_EX: u64 = 0x1104;
const SSN_K32_WRITE_FILE_EX: u64 = 0x1105;
const SSN_K32_C_SPECIFIC_HANDLER: u64 = 0x1106;

// WinRust `rs-shell.exe` compatibility imports (SSNs 0x1107..0x1150)
const SSN_NT_QUERY_INFO_PROCESS: u64 = 0x1107;
const SSN_NT_RTL_GET_VERSION: u64 = 0x1108;
const SSN_ADV_ADJUST_TOKEN_PRIV: u64 = 0x1109;
const SSN_ADV_CREATE_PROC_AS_USER_W: u64 = 0x110A;
const SSN_ADV_CREATE_PROC_TOKEN_W: u64 = 0x110B;
const SSN_ADV_DUP_TOKEN_EX: u64 = 0x110C;
const SSN_ADV_GET_KERNEL_OBJ_SEC: u64 = 0x110D;
const SSN_ADV_GET_TOKEN_INFO: u64 = 0x110E;
const SSN_ADV_IMPERSONATE_LOGGED: u64 = 0x110F;
const SSN_ADV_LOOKUP_PRIV_VAL_W: u64 = 0x1110;
const SSN_ADV_OPEN_PROC_TOKEN: u64 = 0x1111;
const SSN_ADV_REG_DEL_KEY_VAL_W: u64 = 0x1112;
const SSN_ADV_REG_ENUM_KEY_EX_W: u64 = 0x1113;
const SSN_ADV_REG_ENUM_VALUE_W: u64 = 0x1114;
const SSN_ADV_REG_GET_VALUE_W: u64 = 0x1115;
const SSN_ADV_REG_NOTIFY_CHANGE: u64 = 0x1116;
const SSN_ADV_REG_SET_KEY_VAL_W: u64 = 0x1117;
const SSN_ADV_REVERT_TO_SELF: u64 = 0x1118;
const SSN_ADV_SET_KERNEL_OBJ_SEC: u64 = 0x1119;
const SSN_K32_COPY_FILE_EX_W: u64 = 0x111A;
const SSN_K32_GET_FINAL_PATH_BY_H: u64 = 0x111B;
const SSN_K32_GET_LOGICAL_DRIVES: u64 = 0x111C;
const SSN_K32_GET_TEMP_PATH_W: u64 = 0x111D;
const SSN_K32_QUERY_DOS_DEVICE_W: u64 = 0x111E;
const SSN_K32_DEL_PROC_ATTR_LIST: u64 = 0x111F;
const SSN_K32_FIND_RESOURCE_W: u64 = 0x1120;
const SSN_K32_GET_APP_USER_MODEL_ID: u64 = 0x1121;
const SSN_K32_INIT_PROC_ATTR_LIST: u64 = 0x1122;
const SSN_K32_IS_PROC_IN_JOB: u64 = 0x1123;
const SSN_K32_LOAD_LIBRARY_EX_W: u64 = 0x1124;
const SSN_K32_LOAD_RESOURCE: u64 = 0x1125;
const SSN_K32_LOCK_RESOURCE: u64 = 0x1126;
const SSN_K32_OPEN_EVENT_W: u64 = 0x1127;
const SSN_K32_OPEN_MUTEX_W: u64 = 0x1128;
const SSN_K32_PROC32_FIRST_W: u64 = 0x1129;
const SSN_K32_PROC32_NEXT_W: u64 = 0x112A;
const SSN_K32_PROC_ID_TO_SESS_ID: u64 = 0x112B;
const SSN_K32_QUERY_INFO_JOB_OBJ: u64 = 0x112C;
const SSN_K32_READ_PROC_MEM: u64 = 0x112D;
const SSN_K32_RELEASE_MUTEX: u64 = 0x112E;
const SSN_K32_RESUME_THREAD: u64 = 0x112F;
const SSN_K32_SIZEOF_RESOURCE: u64 = 0x1130;
const SSN_K32_UPDATE_PROC_ATTR: u64 = 0x1131;
const SSN_K32_WTS_ACTIVE_CONSOLE: u64 = 0x1132;
const SSN_U32_CHG_WIN_MSG_FILTER_EX: u64 = 0x1133;
const SSN_U32_CREATE_WINDOW_EX_W: u64 = 0x1134;
const SSN_U32_DEF_WINDOW_PROC_W: u64 = 0x1135;
const SSN_U32_DISPATCH_MSG_W: u64 = 0x1136;
const SSN_U32_ENUM_WINDOWS: u64 = 0x1137;
const SSN_U32_GET_ANCESTOR: u64 = 0x1138;
const SSN_U32_GET_CLASS_NAME_W: u64 = 0x1139;
const SSN_U32_GET_MESSAGE_W: u64 = 0x113A;
const SSN_U32_GET_MONITOR_INFO_W: u64 = 0x113B;
const SSN_U32_GET_SYS_METRICS: u64 = 0x113C;
const SSN_U32_GET_WINDOW: u64 = 0x113D;
const SSN_U32_GET_WINDOW_LONG_W: u64 = 0x113E;
const SSN_U32_GET_WINDOW_RECT: u64 = 0x113F;
const SSN_U32_GET_WIN_TEXT_LEN_W: u64 = 0x1140;
const SSN_U32_IS_HUNG_APP_WIN: u64 = 0x1141;
const SSN_U32_IS_ICONIC: u64 = 0x1142;
const SSN_U32_IS_WINDOW: u64 = 0x1143;
const SSN_U32_IS_ZOOMED: u64 = 0x1144;
const SSN_U32_MONITOR_FROM_WIN: u64 = 0x1145;
const SSN_U32_REGISTER_CLASS_W: u64 = 0x1146;
const SSN_U32_REGISTER_HOTKEY: u64 = 0x1147;
const SSN_U32_REGISTER_WIN_MSG_W: u64 = 0x1148;
const SSN_U32_SEND_MSG_TIMEOUT_W: u64 = 0x1149;
const SSN_U32_SET_TIMER: u64 = 0x114A;
const SSN_U32_SET_WIN_EVENT_HOOK: u64 = 0x114B;
const SSN_U32_SET_WINDOW_POS: u64 = 0x114C;
const SSN_U32_SHOW_WINDOW_ASYNC: u64 = 0x114D;
const SSN_U32_SYS_PARAMS_INFO_W: u64 = 0x114E;
const SSN_U32_UNHOOK_WIN_EVENT: u64 = 0x114F;
const SSN_U32_UNREGISTER_HOTKEY: u64 = 0x1150;

const INVALID_SET_FILE_POINTER: u64 = 0xFFFF_FFFF;
const INVALID_FILE_ATTRIBUTES: u64 = 0xFFFF_FFFF;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x0000_0010;
const FILE_ATTRIBUTE_ARCHIVE: u32 = 0x0000_0020;
const PEB_USER_VADDR: u64 = 0x0000_7FFF_E000_0000;
const TEB_USER_VADDR: u64 = 0x0000_7FFF_E000_1000;
const WIN_STD_INPUT_HANDLE: u64 = 0x0001_0000;
const ERROR_NOT_SUPPORTED: u32 = 50;
const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_BROKEN_PIPE: u32 = 109;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
const ERROR_MOD_NOT_FOUND: u32 = 126;
const ERROR_PROC_NOT_FOUND: u32 = 127;
const ERROR_ALREADY_EXISTS: u32 = 183;
const ERROR_NO_UNICODE_TRANSLATION: u32 = 1113;

const ENABLE_PROCESSED_INPUT: u32 = 0x0001;
const ENABLE_LINE_INPUT: u32 = 0x0002;
const ENABLE_ECHO_INPUT: u32 = 0x0004;
const ENABLE_PROCESSED_OUTPUT: u32 = 0x0001;
const ENABLE_WRAP_AT_EOL_OUTPUT: u32 = 0x0002;
const STACK_SIZE_PARAM_IS_A_RESERVATION: u32 = 0x0001_0000;

const PAGE_WRITECOPY: u32 = 0x08;
const SEC_FLAGS_MASK: u32 = 0x1D00_0000; // SEC_IMAGE | SEC_RESERVE | SEC_COMMIT | SEC_NOCACHE

const FILE_MAP_COPY: u32 = 0x0000_0001;
const FILE_MAP_WRITE: u32 = 0x0000_0002;
const FILE_MAP_READ: u32 = 0x0000_0004;
const WAIT_OBJECT_0: u64 = 0;
const WAIT_TIMEOUT: u64 = 258;
const WAIT_FAILED: u64 = 0xFFFF_FFFF;
const WIN_INFINITE: u32 = 0xFFFF_FFFF;

#[repr(C)]
#[derive(Clone, Copy)]
struct Win32FindDataA {
    dw_file_attributes: u32,
    ft_times: [u32; 6],
    n_file_size_high: u32,
    n_file_size_low: u32,
    dw_reserved0: u32,
    dw_reserved1: u32,
    c_file_name: [u8; 260],
    c_alternate_file_name: [u8; 14],
    _pad: [u8; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ProcessInformation64 {
    h_process: u64,
    h_thread: u64,
    dw_process_id: u32,
    dw_thread_id: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MemoryBasicInformation64 {
    base_address: u64,
    allocation_base: u64,
    allocation_protect: u32,
    partition_id: u16,
    _pad0: u16,
    region_size: u64,
    state: u32,
    protect: u32,
    region_type: u32,
    _pad1: u32,
}

const _: () = assert!(size_of::<MemoryBasicInformation64>() == 48);
const _: () = assert!(offset_of!(MemoryBasicInformation64, region_size) == 0x18);
const _: () = assert!(offset_of!(MemoryBasicInformation64, protect) == 0x24);

#[repr(C)]
#[derive(Clone, Copy)]
struct WinCoord {
    x: i16,
    y: i16,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct WinSmallRect {
    left: i16,
    top: i16,
    right: i16,
    bottom: i16,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ConsoleScreenBufferInfo {
    dw_size: WinCoord,
    dw_cursor_position: WinCoord,
    w_attributes: u16,
    sr_window: WinSmallRect,
    dw_maximum_window_size: WinCoord,
}

const _: () = assert!(size_of::<WinCoord>() == 4);
const _: () = assert!(size_of::<WinSmallRect>() == 8);
const _: () = assert!(size_of::<ConsoleScreenBufferInfo>() == 22);
const _: () = assert!(offset_of!(ConsoleScreenBufferInfo, w_attributes) == 8);
const _: () = assert!(offset_of!(ConsoleScreenBufferInfo, sr_window) == 10);
const _: () = assert!(offset_of!(ConsoleScreenBufferInfo, dw_maximum_window_size) == 18);

const _: () = assert!(size_of::<Win32FindDataA>() == 320);
const _: () = assert!(offset_of!(Win32FindDataA, n_file_size_low) == 32);
const _: () = assert!(offset_of!(Win32FindDataA, c_file_name) == 44);
const _: () = assert!(offset_of!(Win32FindDataA, c_alternate_file_name) == 304);
const _: () = assert!(size_of::<ProcessInformation64>() == 24);
const _: () = assert!(offset_of!(ProcessInformation64, dw_process_id) == 16);

const HEAP_BLOCK_MAGIC: u64 = 0x524F_4B45_5448_5031; // "ROKETHP1"
const INVALID_HANDLE_VALUE: u64 = u64::MAX;

const AF_INET: u32 = 2;
const SOCK_STREAM: u32 = 1;
const SOCK_DGRAM: u32 = 2;
const IPPROTO_ICMP: u32 = 1;
const IPPROTO_TCP: u32 = 6;
const IPPROTO_UDP: u32 = 17;
const SOCKADDR_IN_LEN: usize = 16;
const MAX_DGRAM: usize = 1500;
const INVALID_SOCKET: u64 = u64::MAX;
const SOCKET_ERROR: u64 = u64::MAX; // (int)-1 sign-extended

#[repr(C)]
#[derive(Clone, Copy)]
struct UnicodeString64 {
    length: u16,
    maximum_length: u16,
    _pad: u32,
    buffer: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ObjectAttributes64 {
    length: u32,
    _pad0: u32,
    root_directory: u64,
    object_name: u64,
    attributes: u32,
    _pad1: u32,
    security_descriptor: u64,
    security_qos: u64,
}

const _: () = assert!(size_of::<UnicodeString64>() == 16);
const _: () = assert!(offset_of!(UnicodeString64, buffer) == 8);
const _: () = assert!(size_of::<ObjectAttributes64>() == 48);
const _: () = assert!(offset_of!(ObjectAttributes64, object_name) == 16);

const NT_CURRENT_PROCESS: u64 = u64::MAX; // (HANDLE)-1
const NT_CURRENT_THREAD: u64 = u64::MAX - 1; // (HANDLE)-2

const MEM_COMMIT: u32 = 0x1000;
const MEM_RESERVE: u32 = 0x2000;

const PAGE_READONLY: u32 = 0x02;
const PAGE_READWRITE: u32 = 0x04;
const PAGE_EXECUTE_READ: u32 = 0x20;
const PAGE_SIZE: usize = 4096;

const IO_CHUNK_SIZE: usize = 256;

fn read_user_u64(ops: &dyn SyscallHost, addr: u64) -> Result<u64, u32> {
    let mut raw = [0u8; 8];
    ops.copy_from_user(&mut raw, addr).map_err(from_host_error)?;
    Ok(u64::from_le_bytes(raw))
}

fn write_user_u64(ops: &dyn SyscallHost, addr: u64, val: u64) -> Result<(), u32> {
    ops.copy_to_user(addr, &val.to_le_bytes())
        .map_err(from_host_error)
}

fn set_teb_last_error(ops: &dyn SyscallHost, code: u32) {
    let teb_base = ops.current_teb_base();
    let target = if teb_base != 0 { teb_base } else { TEB_USER_VADDR };
    let _ = ops.copy_to_user(target + 0x68, &code.to_le_bytes());
}

/// Translates a Windows `HANDLE` (multiples of 4: `0x4` -> `HandleId(1)`, plus
/// `WIN_STD_INPUT_HANDLE` -> `HandleId(0)`) into a neutral kernel handle index.
fn translate_win_handle(handle: u64) -> Result<u32, u32> {
    if handle == WIN_STD_INPUT_HANDLE {
        return Ok(0);
    }
    if handle == 0 || handle == NT_CURRENT_PROCESS || handle == NT_CURRENT_THREAD {
        return Err(STATUS_INVALID_HANDLE);
    }
    if (handle & 0x3) != 0 {
        return Err(STATUS_INVALID_HANDLE);
    }
    u32::try_from(handle >> 2).map_err(|_| STATUS_INVALID_HANDLE)
}

fn nt_write_file(ops: &dyn SyscallHost, file_handle: u64, user_rsp: u64) -> u32 {
    let kernel_handle = match translate_win_handle(file_handle) {
        Ok(h) => h,
        Err(st) => return st,
    };

    // Win64 syscall stack arguments: [RSP+0x28]=IoStatusBlock, [RSP+0x30]=Buffer, [RSP+0x38]=Length
    let io_status_ptr = match read_user_u64(ops, user_rsp.wrapping_add(0x28)) {
        Ok(v) => v,
        Err(st) => return st,
    };
    let buf_ptr = match read_user_u64(ops, user_rsp.wrapping_add(0x30)) {
        Ok(v) => v,
        Err(st) => return st,
    };
    let len_raw = match read_user_u64(ops, user_rsp.wrapping_add(0x38)) {
        Ok(v) => v as u32 as usize,
        Err(st) => return st,
    };

    let mut total_written: usize = 0;
    let mut chunk = [0u8; IO_CHUNK_SIZE];

    while total_written < len_raw {
        let step = (len_raw - total_written).min(IO_CHUNK_SIZE);
        let Some(src_addr) = buf_ptr.checked_add(total_written as u64) else {
            return STATUS_ACCESS_VIOLATION;
        };
        if let Err(err) = ops.copy_from_user(&mut chunk[..step], src_addr) {
            return from_host_error(err);
        }
        match ops.write_handle(kernel_handle, &chunk[..step]) {
            Ok(0) => break,
            Ok(n) => {
                total_written = total_written.saturating_add(n);
                if n < step {
                    break;
                }
            }
            Err(err) => return from_host_error(err),
        }
    }

    // Write IO_STATUS_BLOCK { Status: u64, Information: u64 } if provided.
    if io_status_ptr != 0 {
        let mut iosb = [0u8; 16];
        iosb[0..4].copy_from_slice(&STATUS_SUCCESS.to_le_bytes());
        iosb[8..16].copy_from_slice(&(total_written as u64).to_le_bytes());
        if let Err(err) = ops.copy_to_user(io_status_ptr, &iosb) {
            return from_host_error(err);
        }
    }

    STATUS_SUCCESS
}

fn nt_close(ops: &dyn SyscallHost, handle: u64) -> u32 {
    let kernel_handle = match translate_win_handle(handle) {
        Ok(h) => h,
        Err(st) => return st,
    };
    match ops.close_handle(kernel_handle) {
        Ok(()) => STATUS_SUCCESS,
        Err(err) => from_host_error(err),
    }
}

fn nt_allocate_virtual_memory(
    ops: &dyn SyscallHost,
    process_handle: u64,
    base_addr_ptr: u64,
    region_size_ptr: u64,
    user_rsp: u64,
) -> u32 {
    if process_handle != NT_CURRENT_PROCESS {
        return STATUS_INVALID_HANDLE;
    }
    if base_addr_ptr == 0 || region_size_ptr == 0 {
        return STATUS_INVALID_PARAMETER;
    }

    let req_base = match read_user_u64(ops, base_addr_ptr) {
        Ok(v) => v,
        Err(st) => return st,
    };
    let req_size = match read_user_u64(ops, region_size_ptr) {
        Ok(v) => v,
        Err(st) => return st,
    };
    let alloc_type = match read_user_u64(ops, user_rsp.wrapping_add(0x28)) {
        Ok(v) => v as u32,
        Err(st) => return st,
    };
    let protect = match read_user_u64(ops, user_rsp.wrapping_add(0x30)) {
        Ok(v) => v as u32,
        Err(st) => return st,
    };

    if req_size == 0 {
        return STATUS_INVALID_PARAMETER;
    }
    let Some(aligned_size_u64) = req_size
        .checked_add((PAGE_SIZE - 1) as u64)
        .map(|v| v & !((PAGE_SIZE - 1) as u64))
    else {
        return STATUS_INVALID_PARAMETER;
    };
    let Ok(aligned_size) = usize::try_from(aligned_size_u64) else {
        return STATUS_INVALID_PARAMETER;
    };

    let perms = match protect {
        PAGE_READONLY => MapPerms {
            read: true,
            write: false,
            exec: false,
        },
        PAGE_READWRITE => MapPerms {
            read: true,
            write: true,
            exec: false,
        },
        PAGE_EXECUTE_READ => MapPerms {
            read: true,
            write: false,
            exec: true,
        },
        _ => return STATUS_INVALID_PARAMETER,
    };

    let want_reserve = (alloc_type & MEM_RESERVE) != 0;
    let want_commit = (alloc_type & MEM_COMMIT) != 0;
    if !want_reserve && !want_commit {
        return STATUS_INVALID_PARAMETER;
    }

    let result_base = if want_reserve {
        let hint = if req_base == 0 { None } else { Some(req_base) };
        match ops.reserve_memory(hint, aligned_size, perms) {
            Ok(addr) => addr,
            Err(err) => return from_host_error(err),
        }
    } else {
        req_base
    };

    if want_commit {
        if let Err(err) = ops.commit_memory(result_base, aligned_size) {
            return from_host_error(err);
        }
    }

    if let Err(st) = write_user_u64(ops, base_addr_ptr, result_base) {
        return st;
    }
    if let Err(st) = write_user_u64(ops, region_size_ptr, aligned_size as u64) {
        return st;
    }

    STATUS_SUCCESS
}

fn nt_read_file(ops: &dyn SyscallHost, file_handle: u64, user_rsp: u64) -> u32 {
    let kernel_handle = match translate_win_handle(file_handle) {
        Ok(h) => h,
        Err(st) => return st,
    };

    let io_status_ptr = match read_user_u64(ops, user_rsp.wrapping_add(0x28)) {
        Ok(v) => v,
        Err(st) => return st,
    };
    let buf_ptr = match read_user_u64(ops, user_rsp.wrapping_add(0x30)) {
        Ok(v) => v,
        Err(st) => return st,
    };
    let len_raw = match read_user_u64(ops, user_rsp.wrapping_add(0x38)) {
        Ok(v) => v as u32 as usize,
        Err(st) => return st,
    };

    let mut total_read: usize = 0;
    let mut chunk = [0u8; IO_CHUNK_SIZE];

    while total_read < len_raw {
        let step = (len_raw - total_read).min(IO_CHUNK_SIZE);
        match ops.read_handle(kernel_handle, &mut chunk[..step]) {
            Ok(0) => break,
            Ok(n) => {
                let Some(dst_addr) = buf_ptr.checked_add(total_read as u64) else {
                    return STATUS_ACCESS_VIOLATION;
                };
                if let Err(err) = ops.copy_to_user(dst_addr, &chunk[..n]) {
                    return from_host_error(err);
                }
                total_read = total_read.saturating_add(n);
                if n < step {
                    break;
                }
            }
            Err(err) => return from_host_error(err),
        }
    }

    let status = if len_raw > 0 && total_read == 0 {
        STATUS_END_OF_FILE
    } else {
        STATUS_SUCCESS
    };

    if io_status_ptr != 0 {
        let mut iosb = [0u8; 16];
        iosb[0..4].copy_from_slice(&status.to_le_bytes());
        iosb[8..16].copy_from_slice(&(total_read as u64).to_le_bytes());
        if let Err(err) = ops.copy_to_user(io_status_ptr, &iosb) {
            return from_host_error(err);
        }
    }

    status
}

fn nt_open_or_create_file(
    ops: &dyn SyscallHost,
    file_handle_out: u64,
    desired_access: u64,
    obj_attr_ptr: u64,
    io_status_ptr: u64,
    create: bool,
) -> u32 {
    if file_handle_out == 0 || obj_attr_ptr == 0 {
        return STATUS_INVALID_PARAMETER;
    }

    let mut oa_raw = [0u8; size_of::<ObjectAttributes64>()];
    if let Err(err) = ops.copy_from_user(&mut oa_raw, obj_attr_ptr) {
        return from_host_error(err);
    }
    let obj_name_ptr = u64::from_le_bytes([
        oa_raw[16], oa_raw[17], oa_raw[18], oa_raw[19], oa_raw[20], oa_raw[21], oa_raw[22],
        oa_raw[23],
    ]);
    if obj_name_ptr == 0 {
        return STATUS_INVALID_PARAMETER;
    }

    let mut us_raw = [0u8; size_of::<UnicodeString64>()];
    if let Err(err) = ops.copy_from_user(&mut us_raw, obj_name_ptr) {
        return from_host_error(err);
    }
    let byte_len = u16::from_le_bytes([us_raw[0], us_raw[1]]) as usize;
    let buf_ptr = u64::from_le_bytes([
        us_raw[8], us_raw[9], us_raw[10], us_raw[11], us_raw[12], us_raw[13], us_raw[14],
        us_raw[15],
    ]);

    if byte_len == 0 || (byte_len & 1) != 0 || byte_len > 512 || buf_ptr == 0 {
        return STATUS_INVALID_PARAMETER;
    }

    let mut utf16_raw = [0u8; 512];
    if let Err(err) = ops.copy_from_user(&mut utf16_raw[..byte_len], buf_ptr) {
        return from_host_error(err);
    }

    // Decode UTF-16LE -> ASCII and normalize `\` -> `/`.
    let mut ascii = [0u8; 256];
    let char_count = byte_len / 2;
    for i in 0..char_count {
        let ch = u16::from_le_bytes([utf16_raw[i * 2], utf16_raw[i * 2 + 1]]);
        if ch == 0 || ch >= 0x80 {
            return STATUS_INVALID_PARAMETER;
        }
        ascii[i] = if ch as u8 == b'\\' { b'/' } else { ch as u8 };
    }

    let Ok(full_str) = core::str::from_utf8(&ascii[..char_count]) else {
        return STATUS_INVALID_PARAMETER;
    };

    let mut cwd_buf = [0u8; 256];
    let cwd_opt = ops
        .get_cwd(&mut cwd_buf)
        .ok()
        .and_then(|n| core::str::from_utf8(&cwd_buf[..n]).ok());
    let mut vfs_buf = [0u8; 264];
    let norm_path = match translate_win_path(full_str, cwd_opt, &mut vfs_buf) {
        Ok(p) => p,
        Err(err) => return from_host_error(err),
    };

    // GENERIC_WRITE (0x40000000) or FILE_WRITE_DATA (0x2)
    let writable = create || (desired_access & 0x4000_0002) != 0;
    let kernel_handle = match ops.open_file(norm_path, create, create, writable) {
        Ok(h) => h,
        Err(err) => return from_host_error(err),
    };
    let win_handle = u64::from(kernel_handle) << 2;
    if let Err(st) = write_user_u64(ops, file_handle_out, win_handle) {
        return st;
    }

    if io_status_ptr != 0 {
        let mut iosb = [0u8; 16];
        iosb[0..4].copy_from_slice(&STATUS_SUCCESS.to_le_bytes());
        iosb[8..16].copy_from_slice(&1u64.to_le_bytes()); // FILE_OPENED = 1
        if let Err(err) = ops.copy_to_user(io_status_ptr, &iosb) {
            return from_host_error(err);
        }
    }

    STATUS_SUCCESS
}

const CLR_INVALID: u32 = 0xFFFF_FFFF;
const GDI_TRANSPARENT: u32 = 1;
const GDI_OPAQUE: u32 = 2;
const PEB_GDI_TEXT_COLOR_OFF: u64 = 0x1D0;
const PEB_GDI_BK_COLOR_OFF: u64 = 0x1D4;
const PEB_GDI_BK_MODE_OFF: u64 = 0x1D8;

#[inline]
fn colorref_to_rgb(c: u32) -> u32 {
    let r = c & 0xFF;
    let g = (c >> 8) & 0xFF;
    let b = (c >> 16) & 0xFF;
    (r << 16) | (g << 8) | b
}

fn current_peb_vaddr(ops: &dyn SyscallHost) -> Option<u64> {
    let teb = ops.current_teb_base();
    read_user_u64(ops, teb.wrapping_add(0x60)).ok().filter(|&p| p != 0)
}

fn read_peb_u32(ops: &dyn SyscallHost, peb: u64, off: u64) -> Option<u32> {
    let mut raw = [0u8; 4];
    ops.copy_from_user(&mut raw, peb.wrapping_add(off)).ok()?;
    Some(u32::from_le_bytes(raw))
}

fn write_peb_u32(ops: &dyn SyscallHost, peb: u64, off: u64, val: u32) -> bool {
    ops.copy_to_user(peb.wrapping_add(off), &val.to_le_bytes()).is_ok()
}

fn win32k_set_dc_color(ops: &dyn SyscallHost, hdc: u64, color_raw: u64, peb_off: u64) -> u32 {
    if crate::window::resolve_hdc_origin(ops, hdc).is_none() {
        return CLR_INVALID;
    }
    let Some(peb) = current_peb_vaddr(ops) else {
        return CLR_INVALID;
    };
    let Some(prev) = read_peb_u32(ops, peb, peb_off) else {
        return CLR_INVALID;
    };
    let next = (color_raw as u32) & 0x00FF_FFFF;
    if !write_peb_u32(ops, peb, peb_off, next) {
        return CLR_INVALID;
    }
    prev
}

fn win32k_set_bk_mode(ops: &dyn SyscallHost, hdc: u64, mode_raw: u64) -> u32 {
    let mode = mode_raw as u32;
    if mode != GDI_TRANSPARENT && mode != GDI_OPAQUE {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    if crate::window::resolve_hdc_origin(ops, hdc).is_none() {
        return 0;
    }
    let Some(peb) = current_peb_vaddr(ops) else {
        return 0;
    };
    let Some(prev) = read_peb_u32(ops, peb, PEB_GDI_BK_MODE_OFF) else {
        return 0;
    };
    if !write_peb_u32(ops, peb, PEB_GDI_BK_MODE_OFF, mode) {
        return 0;
    }
    prev
}

fn win32k_text_out_a(
    ops: &dyn SyscallHost,
    hdc: u64,
    x_raw: u64,
    y_raw: u64,
    str_ptr: u64,
    user_rsp: u64,
) -> u32 {
    let Some((ox, oy)) = crate::window::resolve_hdc_origin(ops, hdc) else {
        return 0;
    };
    let Ok(count_u64) = read_user_u64(ops, user_rsp.wrapping_add(0x28)) else {
        return 0;
    };
    let count_i32 = count_u64 as i32;
    if count_i32 < 0 {
        return 0;
    }
    if count_i32 == 0 {
        return 1;
    }
    if str_ptr == 0 {
        return 0;
    }
    let x = (x_raw as i32).saturating_add(ox);
    let y = (y_raw as i32).saturating_add(oy);
    if x < 0 || y < 0 {
        return 0;
    }
    let Some(peb) = current_peb_vaddr(ops) else {
        return 0;
    };
    let text_color = read_peb_u32(ops, peb, PEB_GDI_TEXT_COLOR_OFF).unwrap_or(0);
    let bk_color = read_peb_u32(ops, peb, PEB_GDI_BK_COLOR_OFF).unwrap_or(0x00FF_FFFF);
    let bk_mode = read_peb_u32(ops, peb, PEB_GDI_BK_MODE_OFF).unwrap_or(GDI_OPAQUE);

    let len = (count_i32 as usize).min(256);
    let mut buf = [0u8; 256];
    if ops.copy_from_user(&mut buf[..len], str_ptr).is_err() {
        return 0;
    }
    let fg_rgb = colorref_to_rgb(text_color);
    let bg_rgb = if bk_mode == GDI_TRANSPARENT {
        None
    } else {
        Some(colorref_to_rgb(bk_color))
    };
    if let Some(sid) = crate::window::resolve_hdc_surface_id(ops, hdc) {
        return match ops.surface_draw_text(
            sid,
            x_raw as i32,
            y_raw as i32,
            &buf[..len],
            fg_rgb,
            bg_rgb,
        ) {
            Ok(()) => 1,
            Err(_) => 0,
        };
    }
    match ops.draw_text(x as u32, y as u32, &buf[..len], fg_rgb, bg_rgb) {
        Ok(()) => 1,
        Err(_) => 0,
    }
}

fn win32k_fill_rect(ops: &dyn SyscallHost, hdc: u64, rect_ptr: u64, brush: u64) -> u32 {
    let Some((ox, oy)) = crate::window::resolve_hdc_origin(ops, hdc) else {
        return 0;
    };
    if rect_ptr == 0 {
        return 0;
    }
    let mut raw = [0u8; 16];
    if ops.copy_from_user(&mut raw, rect_ptr).is_err() {
        return 0;
    }
    let left = i32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]).saturating_add(ox);
    let top = i32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]).saturating_add(oy);
    let right = i32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]).saturating_add(ox);
    let bottom = i32::from_le_bytes([raw[12], raw[13], raw[14], raw[15]]).saturating_add(oy);
    if left < 0 || top < 0 || right <= left || bottom <= top {
        return 0;
    }
    // Win32 COLORREF is 0x00BBGGRR -> convert to 0x00RRGGBB for VirtIO-gpu BGRX.
    let colorref = (brush as u32) & 0x00FF_FFFF;
    let r = colorref & 0xFF;
    let g = (colorref >> 8) & 0xFF;
    let b = (colorref >> 16) & 0xFF;
    let rgb = (r << 16) | (g << 8) | b;
    if let Some(sid) = crate::window::resolve_hdc_surface_id(ops, hdc) {
        let sl = i32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
        let st = i32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]);
        let sr = i32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]);
        let sb = i32::from_le_bytes([raw[12], raw[13], raw[14], raw[15]]);
        if sr <= sl || sb <= st {
            return 0;
        }
        return match ops.surface_fill_rect(sid, sl, st, sr - sl, sb - st, rgb) {
            Ok(()) => 1,
            Err(_) => 0,
        };
    }
    match ops.draw_rect(
        left as u32,
        top as u32,
        (right - left) as u32,
        (bottom - top) as u32,
        rgb,
    ) {
        Ok(()) => 1,
        Err(_) => 0,
    }
}

fn read_sockaddr_in(ops: &dyn SyscallHost, ptr: u64, len: u64) -> Option<([u8; 4], u16)> {
    if ptr == 0 || (len as u32 as usize) < SOCKADDR_IN_LEN {
        return None;
    }
    let mut raw = [0u8; SOCKADDR_IN_LEN];
    ops.copy_from_user(&mut raw, ptr).ok()?;
    if u16::from_le_bytes([raw[0], raw[1]]) != AF_INET as u16 {
        return None;
    }
    Some(([raw[4], raw[5], raw[6], raw[7]], u16::from_be_bytes([raw[2], raw[3]])))
}

fn ws_handle(s: u64) -> Option<u32> {
    translate_win_handle(s).ok()
}

fn ws_socket(ops: &dyn SyscallHost, af: u64, ty: u64, proto: u64) -> u64 {
    if (af as u32) != AF_INET {
        return INVALID_SOCKET;
    }
    let kind = match (ty as u32, proto as u32) {
        (SOCK_STREAM, 0 | IPPROTO_TCP) => SocketKind::Tcp,
        (SOCK_DGRAM, 0 | IPPROTO_UDP) => SocketKind::Udp,
        (SOCK_DGRAM, IPPROTO_ICMP) => SocketKind::Icmp,
        _ => return INVALID_SOCKET,
    };
    match ops.socket_create(kind) {
        Ok(h) => u64::from(h) << 2,
        Err(_) => INVALID_SOCKET,
    }
}

fn ws_connect(ops: &dyn SyscallHost, s: u64, name: u64, namelen: u64) -> u64 {
    let (Some(h), Some((ip, port))) = (ws_handle(s), read_sockaddr_in(ops, name, namelen)) else {
        return SOCKET_ERROR;
    };
    match ops.socket_connect(h, ip, port) {
        Ok(()) => 0,
        Err(_) => SOCKET_ERROR,
    }
}

fn ws_send(ops: &dyn SyscallHost, s: u64, buf: u64, len: u64) -> u64 {
    let Some(h) = ws_handle(s) else {
        return SOCKET_ERROR;
    };
    let len = len as u32 as usize;
    if len > MAX_DGRAM {
        return SOCKET_ERROR;
    }
    let mut kbuf = [0u8; MAX_DGRAM];
    if len > 0 && ops.copy_from_user(&mut kbuf[..len], buf).is_err() {
        return SOCKET_ERROR;
    }
    match ops.write_handle(h, &kbuf[..len]) {
        Ok(n) => n as u64,
        Err(_) => SOCKET_ERROR,
    }
}

fn ws_recv(ops: &dyn SyscallHost, s: u64, buf: u64, len: u64) -> u64 {
    let Some(h) = ws_handle(s) else {
        return SOCKET_ERROR;
    };
    let want = (len as u32 as usize).min(MAX_DGRAM);
    let mut kbuf = [0u8; MAX_DGRAM];
    let Ok(n) = ops.read_handle(h, &mut kbuf[..want]) else {
        return SOCKET_ERROR;
    };
    if n > 0 && ops.copy_to_user(buf, &kbuf[..n]).is_err() {
        return SOCKET_ERROR;
    }
    n as u64
}

fn ws_bind(ops: &dyn SyscallHost, s: u64, name: u64, namelen: u64) -> u64 {
    let (Some(h), Some((_ip, port))) = (ws_handle(s), read_sockaddr_in(ops, name, namelen)) else {
        return SOCKET_ERROR;
    };
    match ops.socket_bind(h, port) {
        Ok(()) => 0,
        Err(_) => SOCKET_ERROR,
    }
}

fn ws_listen(ops: &dyn SyscallHost, s: u64, backlog_raw: u64) -> u64 {
    let Some(h) = ws_handle(s) else {
        return SOCKET_ERROR;
    };
    let backlog = (backlog_raw as i32).max(1) as usize;
    match ops.socket_listen(h, backlog) {
        Ok(()) => 0,
        Err(_) => SOCKET_ERROR,
    }
}

fn ws_accept(ops: &dyn SyscallHost, s: u64, addr_ptr: u64, addrlen_ptr: u64) -> u64 {
    let Some(h) = ws_handle(s) else {
        return INVALID_SOCKET;
    };
    if addr_ptr != 0 && addrlen_ptr == 0 {
        return INVALID_SOCKET;
    }
    let mut caller_len = 0usize;
    if addr_ptr != 0 {
        let mut raw_len = [0u8; 4];
        if ops.copy_from_user(&mut raw_len, addrlen_ptr).is_err() {
            return INVALID_SOCKET;
        }
        let len_i32 = i32::from_le_bytes(raw_len);
        if len_i32 < 0 {
            return INVALID_SOCKET;
        }
        caller_len = len_i32 as usize;
    }

    let Ok((new_kh, rip, rport)) = ops.socket_accept(h) else {
        return INVALID_SOCKET;
    };

    if addr_ptr != 0 {
        let mut sa = [0u8; SOCKADDR_IN_LEN];
        sa[0..2].copy_from_slice(&(AF_INET as u16).to_le_bytes());
        sa[2..4].copy_from_slice(&rport.to_be_bytes());
        sa[4..8].copy_from_slice(&rip);
        let copy_len = caller_len.min(SOCKADDR_IN_LEN);
        if (copy_len > 0 && ops.copy_to_user(addr_ptr, &sa[..copy_len]).is_err())
            || ops
                .copy_to_user(addrlen_ptr, &(SOCKADDR_IN_LEN as u32).to_le_bytes())
                .is_err()
        {
            let _ = ops.close_handle(new_kh);
            return INVALID_SOCKET;
        }
    }
    u64::from(new_kh) << 2
}

fn read_ws_fdset(ops: &dyn SyscallHost, ptr: u64, out: &mut [u64; 64]) -> Option<usize> {
    if ptr == 0 {
        return Some(0);
    }
    let mut cnt_raw = [0u8; 4];
    ops.copy_from_user(&mut cnt_raw, ptr).ok()?;
    let cnt = (u32::from_le_bytes(cnt_raw) as usize).min(64);
    for (i, slot) in out.iter_mut().take(cnt).enumerate() {
        *slot = read_user_u64(ops, ptr.checked_add(8 + (i * 8) as u64)?).ok()?;
    }
    Some(cnt)
}

fn write_ws_fdset(ops: &dyn SyscallHost, ptr: u64, socks: &[u64]) -> bool {
    if ptr == 0 {
        return true;
    }
    if ops
        .copy_to_user(ptr, &(socks.len() as u32).to_le_bytes())
        .is_err()
    {
        return false;
    }
    for (i, &s) in socks.iter().enumerate() {
        let Some(off) = ptr.checked_add(8 + (i * 8) as u64) else {
            return false;
        };
        if write_user_u64(ops, off, s).is_err() {
            return false;
        }
    }
    true
}

fn ws_select(
    ops: &dyn SyscallHost,
    read_ptr: u64,
    write_ptr: u64,
    except_ptr: u64,
    user_rsp: u64,
) -> u64 {
    let Ok(timeout_ptr) = read_user_u64(ops, user_rsp.wrapping_add(0x28)) else {
        return SOCKET_ERROR;
    };
    if read_ptr == 0 && write_ptr == 0 && except_ptr == 0 {
        return SOCKET_ERROR;
    }
    let timeout_ms: Option<u64> = if timeout_ptr == 0 {
        None
    } else {
        let mut tv_raw = [0u8; 8];
        if ops.copy_from_user(&mut tv_raw, timeout_ptr).is_err() {
            return SOCKET_ERROR;
        }
        let sec = i32::from_le_bytes([tv_raw[0], tv_raw[1], tv_raw[2], tv_raw[3]]);
        let usec = i32::from_le_bytes([tv_raw[4], tv_raw[5], tv_raw[6], tv_raw[7]]);
        if sec < 0 || usec < 0 {
            return SOCKET_ERROR;
        }
        Some(
            (sec as u64)
                .saturating_mul(1000)
                .saturating_add(((usec as u64) + 999) / 1000),
        )
    };

    let mut r_in = [0u64; 64];
    let mut w_in = [0u64; 64];
    let mut e_in = [0u64; 64];
    let (Some(r_cnt), Some(w_cnt), Some(e_cnt)) = (
        read_ws_fdset(ops, read_ptr, &mut r_in),
        read_ws_fdset(ops, write_ptr, &mut w_in),
        read_ws_fdset(ops, except_ptr, &mut e_in),
    ) else {
        return SOCKET_ERROR;
    };
    if r_cnt == 0 && w_cnt == 0 && e_cnt == 0 {
        return SOCKET_ERROR;
    }

    let deadline = timeout_ms.map(|ms| ops.monotonic_ms().saturating_add(ms));
    loop {
        let mut r_out = [0u64; 64];
        let mut r_ready = 0usize;
        for &sock in &r_in[..r_cnt] {
            let Some(kh) = ws_handle(sock) else {
                return SOCKET_ERROR;
            };
            let Ok((readable, _)) = ops.poll_handle(kh) else {
                return SOCKET_ERROR;
            };
            if readable {
                r_out[r_ready] = sock;
                r_ready += 1;
            }
        }

        let mut w_out = [0u64; 64];
        let mut w_ready = 0usize;
        for &sock in &w_in[..w_cnt] {
            let Some(kh) = ws_handle(sock) else {
                return SOCKET_ERROR;
            };
            let Ok((_, writable)) = ops.poll_handle(kh) else {
                return SOCKET_ERROR;
            };
            if writable {
                w_out[w_ready] = sock;
                w_ready += 1;
            }
        }

        for &sock in &e_in[..e_cnt] {
            let Some(kh) = ws_handle(sock) else {
                return SOCKET_ERROR;
            };
            if ops.poll_handle(kh).is_err() {
                return SOCKET_ERROR;
            }
        }

        let total = r_ready + w_ready;
        if total > 0 {
            if !write_ws_fdset(ops, read_ptr, &r_out[..r_ready])
                || !write_ws_fdset(ops, write_ptr, &w_out[..w_ready])
                || !write_ws_fdset(ops, except_ptr, &[])
            {
                return SOCKET_ERROR;
            }
            return total as u64;
        }

        if let Some(dl) = deadline
            && ops.monotonic_ms() >= dl
        {
            if !write_ws_fdset(ops, read_ptr, &[])
                || !write_ws_fdset(ops, write_ptr, &[])
                || !write_ws_fdset(ops, except_ptr, &[])
            {
                return SOCKET_ERROR;
            }
            return 0;
        }
        ops.sleep_ns(2_000_000);
    }
}

fn ws_sendto(ops: &dyn SyscallHost, s: u64, buf: u64, len: u64, user_rsp: u64) -> u64 {
    let len = len as u32 as usize;
    let (Ok(to_ptr), Ok(to_len)) = (
        read_user_u64(ops, user_rsp.wrapping_add(0x28)),
        read_user_u64(ops, user_rsp.wrapping_add(0x30)),
    ) else {
        return SOCKET_ERROR;
    };
    let (Some(h), Some((ip, port))) = (ws_handle(s), read_sockaddr_in(ops, to_ptr, to_len)) else {
        return SOCKET_ERROR;
    };
    if len > MAX_DGRAM {
        return SOCKET_ERROR;
    }
    let mut kbuf = [0u8; MAX_DGRAM];
    if len > 0 && ops.copy_from_user(&mut kbuf[..len], buf).is_err() {
        return SOCKET_ERROR;
    }
    match ops.socket_send_to(h, ip, port, &kbuf[..len]) {
        Ok(n) => n as u64,
        Err(_) => SOCKET_ERROR,
    }
}

fn ws_recvfrom(ops: &dyn SyscallHost, s: u64, buf: u64, len: u64, user_rsp: u64) -> u64 {
    let want = (len as u32 as usize).min(MAX_DGRAM);
    let (Ok(from_ptr), Ok(fromlen_ptr)) = (
        read_user_u64(ops, user_rsp.wrapping_add(0x28)),
        read_user_u64(ops, user_rsp.wrapping_add(0x30)),
    ) else {
        return SOCKET_ERROR;
    };
    let Some(h) = ws_handle(s) else {
        return SOCKET_ERROR;
    };
    let mut kbuf = [0u8; MAX_DGRAM];
    let Ok((n, ip, port)) = ops.socket_recv_from(h, &mut kbuf[..want]) else {
        return SOCKET_ERROR;
    };
    if ops.copy_to_user(buf, &kbuf[..n]).is_err() {
        return SOCKET_ERROR;
    }
    if from_ptr != 0 {
        let mut sa = [0u8; SOCKADDR_IN_LEN];
        sa[0..2].copy_from_slice(&(AF_INET as u16).to_le_bytes());
        sa[2..4].copy_from_slice(&port.to_be_bytes());
        sa[4..8].copy_from_slice(&ip);
        if ops.copy_to_user(from_ptr, &sa).is_err() {
            return SOCKET_ERROR;
        }
        if fromlen_ptr != 0
            && ops
                .copy_to_user(fromlen_ptr, &(SOCKADDR_IN_LEN as u32).to_le_bytes())
                .is_err()
        {
            return SOCKET_ERROR;
        }
    }
    n as u64
}

fn k32_heap_alloc(ops: &dyn SyscallHost, heap: u64, _flags: u64, bytes_raw: u64) -> u64 {
    if heap == 0 {
        return 0;
    }
    let Ok(user_bytes) = usize::try_from(bytes_raw) else {
        return 0;
    };
    let Some(needed) = user_bytes.max(1).checked_add(16) else {
        return 0;
    };
    let total = (needed + (PAGE_SIZE - 1)) & !(PAGE_SIZE - 1);
    let perms = MapPerms {
        read: true,
        write: true,
        exec: false,
    };
    let Ok(base) = ops.reserve_memory(None, total, perms) else {
        return 0;
    };
    if ops.commit_memory(base, total).is_err() {
        let _ = ops.free_memory(base, total);
        return 0;
    }
    let mut hdr = [0u8; 16];
    hdr[0..8].copy_from_slice(&HEAP_BLOCK_MAGIC.to_le_bytes());
    hdr[8..16].copy_from_slice(&(total as u64).to_le_bytes());
    if ops.copy_to_user(base, &hdr).is_err() {
        let _ = ops.free_memory(base, total);
        return 0;
    }
    base + 16
}

fn k32_heap_free(ops: &dyn SyscallHost, heap: u64, _flags: u64, ptr: u64) -> u64 {
    if heap == 0 || ptr < 16 {
        return 0;
    }
    if ptr == 0 {
        return 1;
    }
    let base = ptr - 16;
    let mut hdr = [0u8; 16];
    if ops.copy_from_user(&mut hdr, base).is_err() {
        return 0;
    }
    let magic = u64::from_le_bytes([
        hdr[0], hdr[1], hdr[2], hdr[3], hdr[4], hdr[5], hdr[6], hdr[7],
    ]);
    let total = u64::from_le_bytes([
        hdr[8], hdr[9], hdr[10], hdr[11], hdr[12], hdr[13], hdr[14], hdr[15],
    ]) as usize;
    if magic != HEAP_BLOCK_MAGIC || total == 0 {
        return 0;
    }
    match ops.free_memory(base, total) {
        Ok(()) => 1,
        Err(_) => 0,
    }
}

fn k32_create_file_a(
    ops: &dyn SyscallHost,
    path_ptr: u64,
    desired_access: u64,
    user_rsp: u64,
) -> u64 {
    if path_ptr == 0 {
        return INVALID_HANDLE_VALUE;
    }
    let Ok(disp_raw) = read_user_u64(ops, user_rsp.wrapping_add(0x28)) else {
        return INVALID_HANDLE_VALUE;
    };
    let disp = disp_raw as u32;
    let (create, truncate) = match disp {
        1 => (true, false),  // CREATE_NEW
        2 => (true, true),   // CREATE_ALWAYS
        3 => (false, false), // OPEN_EXISTING
        4 => (true, false),  // OPEN_ALWAYS
        5 => (false, true),  // TRUNCATE_EXISTING
        _ => return INVALID_HANDLE_VALUE,
    };

    let mut raw = [0u8; 256];
    let mut len = 0usize;
    while len < raw.len() {
        let mut b = [0u8; 1];
        if ops.copy_from_user(&mut b, path_ptr + len as u64).is_err() {
            return INVALID_HANDLE_VALUE;
        }
        if b[0] == 0 {
            break;
        }
        raw[len] = if b[0] == b'\\' { b'/' } else { b[0] };
        len += 1;
    }
    if len == 0 || len == raw.len() {
        return INVALID_HANDLE_VALUE;
    }
    let Ok(raw_str) = core::str::from_utf8(&raw[..len]) else {
        return INVALID_HANDLE_VALUE;
    };
    let mut cwd_buf = [0u8; 256];
    let cwd_opt = ops
        .get_cwd(&mut cwd_buf)
        .ok()
        .and_then(|n| core::str::from_utf8(&cwd_buf[..n]).ok());
    let mut vfs_buf = [0u8; 264];
    let Ok(path_str) = translate_win_path(raw_str, cwd_opt, &mut vfs_buf) else {
        return INVALID_HANDLE_VALUE;
    };
    let writable = (desired_access as u32 & 0x4000_0002) != 0 || create || truncate;
    match ops.open_file(path_str, create, truncate, writable) {
        Ok(h) => u64::from(h) << 2,
        Err(_) => INVALID_HANDLE_VALUE,
    }
}

fn k32_read_file(
    ops: &dyn SyscallHost,
    handle: u64,
    buf_ptr: u64,
    len_raw: u64,
    read_out_ptr: u64,
) -> u64 {
    let Ok(kh) = translate_win_handle(handle) else {
        return 0;
    };
    let is_pipe = ops.is_pipe_handle(kh);
    let want = len_raw as u32 as usize;
    let mut total = 0usize;
    let mut chunk = [0u8; IO_CHUNK_SIZE];
    while total < want {
        let step = (want - total).min(IO_CHUNK_SIZE);
        match ops.read_handle(kh, &mut chunk[..step]) {
            Ok(0) => break,
            Ok(n) => {
                if ops.copy_to_user(buf_ptr + total as u64, &chunk[..n]).is_err() {
                    return 0;
                }
                total += n;
                if is_pipe || n < step {
                    break;
                }
            }
            Err(_) => return 0,
        }
    }
    if read_out_ptr != 0
        && ops
            .copy_to_user(read_out_ptr, &(total as u32).to_le_bytes())
            .is_err()
    {
        return 0;
    }
    if is_pipe && want > 0 && total == 0 {
        set_teb_last_error(ops, ERROR_BROKEN_PIPE);
        return 0;
    }
    1
}

fn copy_parts<'a>(parts: &[&str], out: &'a mut [u8; 264]) -> Result<&'a str, HostError> {
    let mut pos = 0usize;
    for p in parts {
        let b = p.as_bytes();
        if pos.checked_add(b.len()).is_none_or(|end| end > out.len()) {
            return Err(HostError::InvalidArgument);
        }
        out[pos..pos + b.len()].copy_from_slice(b);
        pos += b.len();
    }
    core::str::from_utf8(&out[..pos]).map_err(|_| HostError::InvalidArgument)
}

/// Translates a Windows DOS or NT path (`C:\...`, `\??\C:\...`, `Z:\...`, relative)
/// into a neutral VFS path (`C:` -> `/c`, `Z:` -> `/`).
pub(crate) fn translate_win_path<'a>(
    raw_input: &str,
    cwd_neutral: Option<&str>,
    out: &'a mut [u8; 264],
) -> Result<&'a str, HostError> {
    if raw_input.is_empty() || raw_input.len() > 256 {
        return Err(HostError::InvalidArgument);
    }
    let mut norm_slashes = [0u8; 256];
    for (i, &b) in raw_input.as_bytes().iter().enumerate() {
        if b == 0 {
            return Err(HostError::InvalidArgument);
        }
        norm_slashes[i] = if b == b'\\' { b'/' } else { b };
    }
    let Ok(mut s) = core::str::from_utf8(&norm_slashes[..raw_input.len()]) else {
        return Err(HostError::InvalidArgument);
    };

    if let Some(rest) = s.strip_prefix("/??/").or_else(|| s.strip_prefix("//?/")) {
        s = rest;
    }
    if s.is_empty() {
        return Err(HostError::InvalidArgument);
    }

    let bytes = s.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        let drive = bytes[0].to_ascii_uppercase();
        let rest = &s[2..];
        return match drive {
            b'C' => {
                if rest.is_empty() || rest == "/" {
                    copy_parts(&["/c"], out)
                } else if rest.starts_with('/') {
                    copy_parts(&["/c", rest], out)
                } else if cwd_neutral
                    .is_some_and(|c| c == "/c" || c.starts_with("/c/"))
                {
                    copy_parts(&[rest], out)
                } else {
                    copy_parts(&["/c/", rest], out)
                }
            }
            b'Z' => {
                if rest.is_empty() || rest == "/" {
                    copy_parts(&["/"], out)
                } else if rest.starts_with('/') {
                    copy_parts(&[rest], out)
                } else {
                    copy_parts(&["/", rest], out)
                }
            }
            _ => Err(HostError::NotFound),
        };
    }

    if s.starts_with('/') {
        let in_c_drive = cwd_neutral.is_none_or(|c| c == "/c" || c.starts_with("/c/"));
        if in_c_drive {
            if s == "/" {
                copy_parts(&["/c"], out)
            } else {
                copy_parts(&["/c", s], out)
            }
        } else {
            copy_parts(&[s], out)
        }
    } else {
        copy_parts(&[s], out)
    }
}

/// Converts a neutral normalized VFS path (`/c/...` or `/...`) into a DOS path (`C:\...` or `Z:\...`).
pub(crate) fn neutral_to_dos_path(
    neutral: &str,
    out: &mut [u8; 260],
) -> Result<usize, HostError> {
    if !neutral.starts_with('/') {
        return Err(HostError::InvalidArgument);
    }
    let (drive, sub) = if neutral == "/c" || neutral == "/c/" {
        (b'C', "")
    } else if let Some(rest) = neutral.strip_prefix("/c/") {
        (b'C', rest)
    } else if neutral == "/" {
        (b'Z', "")
    } else {
        (b'Z', &neutral[1..])
    };

    if 3usize.checked_add(sub.len()).is_none_or(|n| n >= out.len()) {
        return Err(HostError::InvalidArgument);
    }
    out[0] = drive;
    out[1] = b':';
    out[2] = b'\\';
    if sub.is_empty() {
        return Ok(3);
    }
    let mut len = 3usize;
    for &b in sub.as_bytes() {
        out[len] = if b == b'/' { b'\\' } else { b };
        len += 1;
    }
    Ok(len)
}

fn k32_get_current_directory_a(ops: &dyn SyscallHost, buf_len_raw: u64, buf_ptr: u64) -> u64 {
    let buf_len = buf_len_raw as u32 as usize;
    let mut nbuf = [0u8; 256];
    let Ok(nlen) = ops.get_cwd(&mut nbuf) else {
        return 0;
    };
    let Ok(nstr) = core::str::from_utf8(&nbuf[..nlen]) else {
        return 0;
    };
    let mut dos = [0u8; 260];
    let Ok(dlen) = neutral_to_dos_path(nstr, &mut dos) else {
        return 0;
    };
    if buf_len <= dlen {
        return (dlen + 1) as u64;
    }
    if buf_ptr == 0 {
        return 0;
    }
    dos[dlen] = 0;
    if ops.copy_to_user(buf_ptr, &dos[..dlen + 1]).is_err() {
        return 0;
    }
    dlen as u64
}

fn k32_set_current_directory_a(ops: &dyn SyscallHost, path_ptr: u64) -> u64 {
    if path_ptr == 0 {
        return 0;
    }
    let mut raw = [0u8; 256];
    let mut len = 0usize;
    while len < raw.len() {
        let mut b = [0u8; 1];
        if ops.copy_from_user(&mut b, path_ptr + len as u64).is_err() {
            return 0;
        }
        if b[0] == 0 {
            break;
        }
        raw[len] = b[0];
        len += 1;
    }
    if len == 0 || len == raw.len() {
        return 0;
    }
    let Ok(raw_str) = core::str::from_utf8(&raw[..len]) else {
        return 0;
    };
    let mut cwd_buf = [0u8; 256];
    let cwd_opt = ops
        .get_cwd(&mut cwd_buf)
        .ok()
        .and_then(|n| core::str::from_utf8(&cwd_buf[..n]).ok());
    let mut vfs_buf = [0u8; 264];
    let Ok(vfs_path) = translate_win_path(raw_str, cwd_opt, &mut vfs_buf) else {
        return 0;
    };
    if ops.set_cwd(vfs_path).is_ok() { 1 } else { 0 }
}

fn read_user_cstr_256(ops: &dyn SyscallHost, ptr: u64, out: &mut [u8; 256]) -> Option<usize> {
    if ptr == 0 {
        return None;
    }
    let mut len = 0usize;
    while len < out.len() {
        let mut b = [0u8; 1];
        ops.copy_from_user(&mut b, ptr.checked_add(len as u64)?)
            .ok()?;
        if b[0] == 0 {
            break;
        }
        out[len] = b[0];
        len += 1;
    }
    if len == 0 || len == out.len() {
        return None;
    }
    Some(len)
}

fn k32_create_directory_a(ops: &dyn SyscallHost, path_ptr: u64) -> u64 {
    let mut raw = [0u8; 256];
    let Some(len) = read_user_cstr_256(ops, path_ptr, &mut raw) else {
        return 0;
    };
    let Ok(raw_str) = core::str::from_utf8(&raw[..len]) else {
        return 0;
    };
    let mut cwd_buf = [0u8; 256];
    let cwd_opt = ops
        .get_cwd(&mut cwd_buf)
        .ok()
        .and_then(|n| core::str::from_utf8(&cwd_buf[..n]).ok());
    let mut vfs_buf = [0u8; 264];
    let Ok(vfs_path) = translate_win_path(raw_str, cwd_opt, &mut vfs_buf) else {
        return 0;
    };
    if ops.create_dir(vfs_path).is_ok() { 1 } else { 0 }
}

fn k32_delete_file_a(ops: &dyn SyscallHost, path_ptr: u64) -> u64 {
    let mut raw = [0u8; 256];
    let Some(len) = read_user_cstr_256(ops, path_ptr, &mut raw) else {
        return 0;
    };
    let Ok(raw_str) = core::str::from_utf8(&raw[..len]) else {
        return 0;
    };
    let mut cwd_buf = [0u8; 256];
    let cwd_opt = ops
        .get_cwd(&mut cwd_buf)
        .ok()
        .and_then(|n| core::str::from_utf8(&cwd_buf[..n]).ok());
    let mut vfs_buf = [0u8; 264];
    let Ok(vfs_path) = translate_win_path(raw_str, cwd_opt, &mut vfs_buf) else {
        return 0;
    };
    if ops.remove_path(vfs_path).is_ok() { 1 } else { 0 }
}

fn k32_get_environment_variable_a(
    ops: &dyn SyscallHost,
    name_ptr: u64,
    buf_ptr: u64,
    size_raw: u64,
) -> u64 {
    let mut name_buf = [0u8; 256];
    let Some(name_len) = read_user_cstr_256(ops, name_ptr, &mut name_buf) else {
        return 0;
    };
    let Ok(target_name) = core::str::from_utf8(&name_buf[..name_len]) else {
        return 0;
    };
    let buf_cap = size_raw as u32 as usize;

    // Read PEB->ProcessParameters (+0x20) -> Environment (+0x80).
    let Ok(params_ptr) = read_user_u64(ops, PEB_USER_VADDR + 0x20) else {
        return 0;
    };
    if params_ptr == 0 {
        return 0;
    }
    let Ok(env_ptr) = read_user_u64(ops, params_ptr.wrapping_add(0x80)) else {
        return 0;
    };
    if env_ptr == 0 {
        return 0;
    }

    let mut cur = env_ptr;
    let mut entry = [0u8; 256];
    for _ in 0..64 {
        let mut elen = 0usize;
        while elen < entry.len() {
            let mut w = [0u8; 2];
            if ops.copy_from_user(&mut w, cur).is_err() {
                return 0;
            }
            cur = cur.wrapping_add(2);
            let ch = u16::from_le_bytes(w);
            if ch == 0 {
                break;
            }
            entry[elen] = if ch < 0x80 { ch as u8 } else { b'?' };
            elen += 1;
        }
        if elen == 0 {
            break;
        }
        let Ok(s) = core::str::from_utf8(&entry[..elen]) else {
            continue;
        };
        let Some(eq_idx) = s.find('=') else {
            continue;
        };
        let key = &s[..eq_idx];
        let val = &s[eq_idx + 1..];
        if key.eq_ignore_ascii_case(target_name) {
            let vbytes = val.as_bytes();
            if buf_cap <= vbytes.len() {
                return (vbytes.len() + 1) as u64;
            }
            if buf_ptr == 0 {
                return 0;
            }
            let mut out = [0u8; 257];
            out[..vbytes.len()].copy_from_slice(vbytes);
            out[vbytes.len()] = 0;
            if ops.copy_to_user(buf_ptr, &out[..vbytes.len() + 1]).is_err() {
                return 0;
            }
            return vbytes.len() as u64;
        }
    }
    0
}

fn k32_get_file_attributes_a(ops: &dyn SyscallHost, path_ptr: u64) -> u64 {
    let mut raw = [0u8; 256];
    let Some(len) = read_user_cstr_256(ops, path_ptr, &mut raw) else {
        return INVALID_FILE_ATTRIBUTES;
    };
    let Ok(raw_str) = core::str::from_utf8(&raw[..len]) else {
        return INVALID_FILE_ATTRIBUTES;
    };
    let mut cwd_buf = [0u8; 256];
    let cwd_opt = ops
        .get_cwd(&mut cwd_buf)
        .ok()
        .and_then(|n| core::str::from_utf8(&cwd_buf[..n]).ok());
    let mut vfs_buf = [0u8; 264];
    let Ok(vfs_path) = translate_win_path(raw_str, cwd_opt, &mut vfs_buf) else {
        return INVALID_FILE_ATTRIBUTES;
    };
    match ops.stat_path(vfs_path) {
        Some((true, _)) => u64::from(FILE_ATTRIBUTE_DIRECTORY),
        Some((false, _)) => u64::from(FILE_ATTRIBUTE_ARCHIVE),
        None => INVALID_FILE_ATTRIBUTES,
    }
}

fn k32_remove_directory_a(ops: &dyn SyscallHost, path_ptr: u64) -> u64 {
    let mut raw = [0u8; 256];
    let Some(len) = read_user_cstr_256(ops, path_ptr, &mut raw) else {
        return 0;
    };
    let Ok(raw_str) = core::str::from_utf8(&raw[..len]) else {
        return 0;
    };
    let mut cwd_buf = [0u8; 256];
    let cwd_opt = ops
        .get_cwd(&mut cwd_buf)
        .ok()
        .and_then(|n| core::str::from_utf8(&cwd_buf[..n]).ok());
    let mut vfs_buf = [0u8; 264];
    let Ok(vfs_path) = translate_win_path(raw_str, cwd_opt, &mut vfs_buf) else {
        return 0;
    };
    if ops.remove_dir(vfs_path).is_ok() { 1 } else { 0 }
}

fn write_find_data(
    ops: &dyn SyscallHost,
    data_ptr: u64,
    name: &[u8],
    is_dir: bool,
    size: u64,
) -> bool {
    if data_ptr == 0 {
        return false;
    }
    let mut ffd = Win32FindDataA {
        dw_file_attributes: if is_dir {
            FILE_ATTRIBUTE_DIRECTORY
        } else {
            FILE_ATTRIBUTE_ARCHIVE
        },
        ft_times: [0; 6],
        n_file_size_high: (size >> 32) as u32,
        n_file_size_low: (size & 0xFFFF_FFFF) as u32,
        dw_reserved0: 0,
        dw_reserved1: 0,
        c_file_name: [0; 260],
        c_alternate_file_name: [0; 14],
        _pad: [0; 2],
    };
    let copy_len = name.len().min(259);
    ffd.c_file_name[..copy_len].copy_from_slice(&name[..copy_len]);
    // SAFETY: `Win32FindDataA` is `#[repr(C)]` (320 bytes) with all fields initialized.
    let raw = unsafe {
        core::slice::from_raw_parts(
            (&ffd as *const Win32FindDataA) as *const u8,
            size_of::<Win32FindDataA>(),
        )
    };
    ops.copy_to_user(data_ptr, raw).is_ok()
}

fn k32_find_first_file_a(ops: &dyn SyscallHost, pattern_ptr: u64, data_ptr: u64) -> u64 {
    if data_ptr == 0 {
        return INVALID_HANDLE_VALUE;
    }
    let mut raw = [0u8; 256];
    let Some(len) = read_user_cstr_256(ops, pattern_ptr, &mut raw) else {
        return INVALID_HANDLE_VALUE;
    };
    let Ok(raw_str) = core::str::from_utf8(&raw[..len]) else {
        return INVALID_HANDLE_VALUE;
    };
    let mut cwd_buf = [0u8; 256];
    let cwd_opt = ops
        .get_cwd(&mut cwd_buf)
        .ok()
        .and_then(|n| core::str::from_utf8(&cwd_buf[..n]).ok());
    let mut vfs_buf = [0u8; 264];
    let Ok(vfs_pat) = translate_win_path(raw_str, cwd_opt, &mut vfs_buf) else {
        return INVALID_HANDLE_VALUE;
    };

    let (dir_vfs, exact_leaf) = if vfs_pat == "*" || vfs_pat == "*.*" {
        (".", None)
    } else if let Some(d) = vfs_pat
        .strip_suffix("/*.*")
        .or_else(|| vfs_pat.strip_suffix("/*"))
    {
        (if d.is_empty() { "/" } else { d }, None)
    } else {
        match vfs_pat.rfind('/') {
            Some(0) => ("/", Some(&vfs_pat[1..])),
            Some(idx) => (&vfs_pat[..idx], Some(&vfs_pat[idx + 1..])),
            None => (".", Some(vfs_pat)),
        }
    };

    let Ok(kh) = ops.open_dir(dir_vfs) else {
        return INVALID_HANDLE_VALUE;
    };
    let mut name_buf = [0u8; 255];
    while let Ok(Some((nlen, is_dir))) = ops.next_dir_entry(kh, &mut name_buf) {
        let Ok(ename) = core::str::from_utf8(&name_buf[..nlen]) else {
            continue;
        };
        if let Some(want) = exact_leaf {
            if !ename.eq_ignore_ascii_case(want) {
                continue;
            }
            let mut drain = [0u8; 64];
            while let Ok(Some(_)) = ops.next_dir_entry(kh, &mut drain) {}
        }

        let mut full_buf = [0u8; 264];
        let size = if !is_dir
            && let Ok(full_p) = copy_parts(&[dir_vfs, "/", ename], &mut full_buf)
            && let Some((_, sz)) = ops.stat_path(full_p)
        {
            sz
        } else {
            0
        };

        if !write_find_data(ops, data_ptr, &name_buf[..nlen], is_dir, size) {
            let _ = ops.close_handle(kh);
            return INVALID_HANDLE_VALUE;
        }
        return u64::from(kh) << 2;
    }

    let _ = ops.close_handle(kh);
    INVALID_HANDLE_VALUE
}

fn k32_find_next_file_a(ops: &dyn SyscallHost, handle: u64, data_ptr: u64) -> u64 {
    let Ok(kh) = translate_win_handle(handle) else {
        return 0;
    };
    let mut name_buf = [0u8; 255];
    let Ok(Some((nlen, is_dir))) = ops.next_dir_entry(kh, &mut name_buf) else {
        return 0;
    };
    if write_find_data(ops, data_ptr, &name_buf[..nlen], is_dir, 0) {
        1
    } else {
        0
    }
}

fn k32_find_close(ops: &dyn SyscallHost, handle: u64) -> u64 {
    let Ok(kh) = translate_win_handle(handle) else {
        return 0;
    };
    if ops.close_handle(kh).is_ok() { 1 } else { 0 }
}

fn k32_wait_for_single_object(ops: &dyn SyscallHost, handle: u64, ms_raw: u64) -> u64 {
    let Ok(kh) = translate_win_handle(handle) else {
        return WAIT_FAILED;
    };
    let ms = ms_raw as u32;
    let timeout_ns = if ms == WIN_INFINITE {
        None
    } else {
        Some(u64::from(ms).saturating_mul(1_000_000))
    };
    match ops.wait_handle(kh, timeout_ns) {
        Ok(()) => WAIT_OBJECT_0,
        Err(HostError::TimedOut) => WAIT_TIMEOUT,
        Err(_) => WAIT_FAILED,
    }
}

fn k32_create_pipe(
    ops: &dyn SyscallHost,
    read_out_ptr: u64,
    write_out_ptr: u64,
    size_raw: u64,
) -> u64 {
    if read_out_ptr == 0 || write_out_ptr == 0 {
        return 0;
    }
    let cap = if (size_raw as u32) == 0 {
        4096
    } else {
        (size_raw as u32 as usize).clamp(64, 65536)
    };
    let Ok((r_kh, w_kh)) = ops.create_pipe(cap) else {
        return 0;
    };
    if write_user_u64(ops, read_out_ptr, u64::from(r_kh) << 2).is_err()
        || write_user_u64(ops, write_out_ptr, u64::from(w_kh) << 2).is_err()
    {
        let _ = ops.close_handle(r_kh);
        let _ = ops.close_handle(w_kh);
        return 0;
    }
    1
}

fn k32_create_event_a(
    ops: &dyn SyscallHost,
    manual_raw: u64,
    initial_raw: u64,
    name_ptr: u64,
) -> u64 {
    let manual = (manual_raw as u32) != 0;
    let initial = (initial_raw as u32) != 0;
    let mut name_buf = [0u8; 256];
    let name_opt = if name_ptr != 0 {
        let Some(nlen) = read_user_cstr_256(ops, name_ptr, &mut name_buf) else {
            return 0;
        };
        if nlen == 0 {
            None
        } else {
            let Ok(s) = core::str::from_utf8(&name_buf[..nlen]) else {
                return 0;
            };
            Some(s)
        }
    } else {
        None
    };
    let Ok((kh, existed)) = ops.create_event(manual, initial, name_opt) else {
        return 0;
    };
    set_teb_last_error(ops, if existed { ERROR_ALREADY_EXISTS } else { 0 });
    u64::from(kh) << 2
}

fn k32_set_or_reset_event(ops: &dyn SyscallHost, handle: u64, signaled: bool) -> u64 {
    let Ok(kh) = translate_win_handle(handle) else {
        return 0;
    };
    if ops.set_event(kh, signaled).is_ok() {
        1
    } else {
        0
    }
}

fn k32_create_thread(
    ops: &dyn SyscallHost,
    stack_size_raw: u64,
    start_addr: u64,
    param: u64,
    user_rsp: u64,
) -> u64 {
    const USER_MAX: u64 = 0x0000_7FFF_FFFF_FFFF;
    const DEFAULT_THREAD_STACK: usize = 64 * 1024;
    const MIN_THREAD_STACK: usize = 16 * 1024;
    const MAX_THREAD_STACK: usize = 1024 * 1024;

    if start_addr == 0 || start_addr > USER_MAX {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    let Ok(flags_u64) = read_user_u64(ops, user_rsp.wrapping_add(0x28)) else {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };
    let Ok(tid_out_ptr) = read_user_u64(ops, user_rsp.wrapping_add(0x30)) else {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };

    let flags = flags_u64 as u32;
    if (flags & !STACK_SIZE_PARAM_IS_A_RESERVATION) != 0 {
        set_teb_last_error(ops, ERROR_NOT_SUPPORTED);
        return 0;
    }

    if tid_out_ptr != 0 {
        let mut probe = [0u8; 4];
        if ops.copy_from_user(&mut probe, tid_out_ptr).is_err() {
            set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
            return 0;
        }
    }

    let requested = if stack_size_raw == 0 {
        DEFAULT_THREAD_STACK
    } else {
        usize::try_from(stack_size_raw)
            .unwrap_or(MAX_THREAD_STACK)
            .clamp(MIN_THREAD_STACK, MAX_THREAD_STACK)
    };
    let aligned_stack = (requested + 0xFFF) & !0xFFF;

    let (new_tid, kh) = match ops.spawn_thread(aligned_stack, start_addr, param) {
        Ok(pair) => pair,
        Err(_) => {
            set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
            return 0;
        }
    };

    if tid_out_ptr != 0
        && ops
            .copy_to_user(tid_out_ptr, &(new_tid as u32).to_le_bytes())
            .is_err()
    {
        let _ = ops.close_handle(kh);
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }

    u64::from(kh) << 2
}

fn k32_create_file_mapping_a(
    ops: &dyn SyscallHost,
    hfile_raw: u64,
    protect_raw: u64,
    max_size_high_raw: u64,
    user_rsp: u64,
) -> u64 {
    let Ok(max_size_low_u64) = read_user_u64(ops, user_rsp.wrapping_add(0x28)) else {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };
    let Ok(name_ptr) = read_user_u64(ops, user_rsp.wrapping_add(0x30)) else {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };

    let protect = (protect_raw as u32) & !SEC_FLAGS_MASK;
    let writable = match protect {
        PAGE_READWRITE => true,
        PAGE_READONLY | PAGE_WRITECOPY => false,
        _ => {
            set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
            return 0;
        }
    };

    let max_size_64 = ((max_size_high_raw & 0xFFFF_FFFF) << 32) | (max_size_low_u64 & 0xFFFF_FFFF);
    let Ok(max_size) = usize::try_from(max_size_64) else {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };

    let file_kh_opt = if hfile_raw == u64::MAX || hfile_raw == 0 {
        if max_size == 0 {
            set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
            return 0;
        }
        None
    } else {
        let Ok(kh) = translate_win_handle(hfile_raw) else {
            set_teb_last_error(ops, ERROR_INVALID_HANDLE);
            return 0;
        };
        Some(kh)
    };

    let mut name_raw = [0u8; 256];
    let name_opt = if name_ptr != 0 {
        let Some(nlen) = read_user_cstr_256(ops, name_ptr, &mut name_raw) else {
            set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
            return 0;
        };
        if nlen == 0 {
            None
        } else {
            let Ok(s) = core::str::from_utf8(&name_raw[..nlen]) else {
                set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
                return 0;
            };
            Some(s)
        }
    } else {
        None
    };

    match ops.create_section(file_kh_opt, max_size, writable, name_opt) {
        Ok((kh, existed)) => {
            set_teb_last_error(ops, if existed { ERROR_ALREADY_EXISTS } else { 0 });
            u64::from(kh) << 2
        }
        Err(HostError::PermissionDenied) => {
            set_teb_last_error(ops, ERROR_ACCESS_DENIED);
            0
        }
        Err(HostError::BadHandle) => {
            set_teb_last_error(ops, ERROR_INVALID_HANDLE);
            0
        }
        Err(_) => {
            set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
            0
        }
    }
}

fn k32_map_view_of_file(
    ops: &dyn SyscallHost,
    hmap_raw: u64,
    access_raw: u64,
    off_high_raw: u64,
    off_low_raw: u64,
    user_rsp: u64,
) -> u64 {
    let Ok(kh) = translate_win_handle(hmap_raw) else {
        set_teb_last_error(ops, ERROR_INVALID_HANDLE);
        return 0;
    };
    let Ok(bytes_to_map_u64) = read_user_u64(ops, user_rsp.wrapping_add(0x28)) else {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };
    let Ok(bytes_to_map) = usize::try_from(bytes_to_map_u64) else {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };
    let offset = ((off_high_raw & 0xFFFF_FFFF) << 32) | (off_low_raw & 0xFFFF_FFFF);
    if (offset & 0xFFF) != 0 {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }

    let access = access_raw as u32;
    let copy_on_write = (access & FILE_MAP_COPY) != 0;
    let want_write = copy_on_write || (access & FILE_MAP_WRITE) != 0;
    let want_read = want_write || (access & FILE_MAP_READ) != 0;
    if !want_read {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    let perms = MapPerms {
        read: true,
        write: want_write,
        exec: false,
    };

    match ops.map_section_view(kh, offset, bytes_to_map, perms, copy_on_write) {
        Ok(addr) => addr,
        Err(HostError::PermissionDenied) => {
            set_teb_last_error(ops, ERROR_ACCESS_DENIED);
            0
        }
        Err(HostError::BadHandle) => {
            set_teb_last_error(ops, ERROR_INVALID_HANDLE);
            0
        }
        Err(_) => {
            set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
            0
        }
    }
}

fn k32_flush_view_of_file(ops: &dyn SyscallHost, addr: u64, len_raw: u64) -> u64 {
    let Ok(len) = usize::try_from(len_raw) else {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };
    match ops.flush_view(addr, len) {
        Ok(()) => 1,
        Err(_) => {
            set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
            0
        }
    }
}

fn k32_unmap_view_of_file(ops: &dyn SyscallHost, base_addr: u64) -> u64 {
    match ops.unmap_view(base_addr) {
        Ok(()) => 1,
        Err(_) => {
            set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
            0
        }
    }
}

fn adv_reg_create_key_ex_a(
    ops: &dyn SyscallHost,
    hkey: u64,
    subkey_ptr: u64,
    user_rsp: u64,
) -> u64 {
    use crate::registry::{
        ERROR_INVALID_PARAMETER as REG_EINVAL, ERROR_SUCCESS, REG_CREATED_NEW_KEY,
        REG_OPENED_EXISTING_KEY,
    };
    let Ok(phk_result) = read_user_u64(ops, user_rsp.wrapping_add(0x40)) else {
        return u64::from(REG_EINVAL);
    };
    let Ok(disp_ptr) = read_user_u64(ops, user_rsp.wrapping_add(0x48)) else {
        return u64::from(REG_EINVAL);
    };
    if phk_result == 0 {
        return u64::from(REG_EINVAL);
    }
    let mut sub_buf = [0u8; 256];
    let subkey = if subkey_ptr != 0 {
        let Some(slen) = read_user_cstr_256(ops, subkey_ptr, &mut sub_buf) else {
            return u64::from(REG_EINVAL);
        };
        let Ok(s) = core::str::from_utf8(&sub_buf[..slen]) else {
            return u64::from(REG_EINVAL);
        };
        s
    } else {
        ""
    };
    match ops.reg_create_or_open_key(hkey, subkey, true) {
        Ok((new_hkey, created)) => {
            if ops.copy_to_user(phk_result, &new_hkey.to_le_bytes()).is_err() {
                let _ = ops.reg_close_key(new_hkey);
                return u64::from(REG_EINVAL);
            }
            if disp_ptr != 0 {
                let disp = if created {
                    REG_CREATED_NEW_KEY
                } else {
                    REG_OPENED_EXISTING_KEY
                };
                let _ = ops.copy_to_user(disp_ptr, &disp.to_le_bytes());
            }
            u64::from(ERROR_SUCCESS)
        }
        Err(status) => u64::from(status),
    }
}

fn adv_reg_open_key_ex_a(
    ops: &dyn SyscallHost,
    hkey: u64,
    subkey_ptr: u64,
    user_rsp: u64,
) -> u64 {
    use crate::registry::{ERROR_INVALID_PARAMETER as REG_EINVAL, ERROR_SUCCESS};
    let Ok(phk_result) = read_user_u64(ops, user_rsp.wrapping_add(0x28)) else {
        return u64::from(REG_EINVAL);
    };
    if phk_result == 0 {
        return u64::from(REG_EINVAL);
    }
    let mut sub_buf = [0u8; 256];
    let subkey = if subkey_ptr != 0 {
        let Some(slen) = read_user_cstr_256(ops, subkey_ptr, &mut sub_buf) else {
            return u64::from(REG_EINVAL);
        };
        let Ok(s) = core::str::from_utf8(&sub_buf[..slen]) else {
            return u64::from(REG_EINVAL);
        };
        s
    } else {
        ""
    };
    match ops.reg_create_or_open_key(hkey, subkey, false) {
        Ok((new_hkey, _)) => {
            if ops.copy_to_user(phk_result, &new_hkey.to_le_bytes()).is_err() {
                let _ = ops.reg_close_key(new_hkey);
                return u64::from(REG_EINVAL);
            }
            u64::from(ERROR_SUCCESS)
        }
        Err(status) => u64::from(status),
    }
}

fn adv_reg_set_value_ex_a(
    ops: &dyn SyscallHost,
    hkey: u64,
    val_name_ptr: u64,
    val_type_raw: u64,
    user_rsp: u64,
) -> u64 {
    use crate::registry::{ERROR_INVALID_PARAMETER as REG_EINVAL, ERROR_SUCCESS};
    let Ok(data_ptr) = read_user_u64(ops, user_rsp.wrapping_add(0x28)) else {
        return u64::from(REG_EINVAL);
    };
    let Ok(cb_data_u64) = read_user_u64(ops, user_rsp.wrapping_add(0x30)) else {
        return u64::from(REG_EINVAL);
    };
    let cb_data = cb_data_u64 as u32 as usize;
    if cb_data > 512 || (cb_data > 0 && data_ptr == 0) {
        return u64::from(REG_EINVAL);
    }
    let mut name_buf = [0u8; 256];
    let val_name = if val_name_ptr != 0 {
        let Some(nlen) = read_user_cstr_256(ops, val_name_ptr, &mut name_buf) else {
            return u64::from(REG_EINVAL);
        };
        let Ok(s) = core::str::from_utf8(&name_buf[..nlen]) else {
            return u64::from(REG_EINVAL);
        };
        s
    } else {
        ""
    };
    let mut data_buf = [0u8; 512];
    if cb_data > 0 && ops.copy_from_user(&mut data_buf[..cb_data], data_ptr).is_err() {
        return u64::from(REG_EINVAL);
    }
    match ops.reg_set_value(hkey, None, val_name, val_type_raw as u32, &data_buf[..cb_data]) {
        Ok(()) => u64::from(ERROR_SUCCESS),
        Err(status) => u64::from(status),
    }
}

fn adv_reg_query_value_ex_a(
    ops: &dyn SyscallHost,
    hkey: u64,
    val_name_ptr: u64,
    type_ptr: u64,
    user_rsp: u64,
) -> u64 {
    use crate::registry::{
        ERROR_INVALID_PARAMETER as REG_EINVAL, ERROR_MORE_DATA, ERROR_SUCCESS,
    };
    let Ok(data_ptr) = read_user_u64(ops, user_rsp.wrapping_add(0x28)) else {
        return u64::from(REG_EINVAL);
    };
    let Ok(cb_ptr) = read_user_u64(ops, user_rsp.wrapping_add(0x30)) else {
        return u64::from(REG_EINVAL);
    };
    if data_ptr != 0 && cb_ptr == 0 {
        return u64::from(REG_EINVAL);
    }
    let mut name_buf = [0u8; 256];
    let val_name = if val_name_ptr != 0 {
        let Some(nlen) = read_user_cstr_256(ops, val_name_ptr, &mut name_buf) else {
            return u64::from(REG_EINVAL);
        };
        let Ok(s) = core::str::from_utf8(&name_buf[..nlen]) else {
            return u64::from(REG_EINVAL);
        };
        s
    } else {
        ""
    };

    let mut caller_cap = 0usize;
    if cb_ptr != 0 {
        let mut raw_cb = [0u8; 4];
        if ops.copy_from_user(&mut raw_cb, cb_ptr).is_err() {
            return u64::from(REG_EINVAL);
        }
        caller_cap = u32::from_le_bytes(raw_cb) as usize;
    }

    let mut val_buf = [0u8; 512];
    let (vtype, vlen) = match ops.reg_query_value(hkey, None, val_name, Some(&mut val_buf)) {
        Ok(pair) => pair,
        Err(status) => return u64::from(status),
    };

    if type_ptr != 0 && ops.copy_to_user(type_ptr, &vtype.to_le_bytes()).is_err() {
        return u64::from(REG_EINVAL);
    }
    if cb_ptr != 0 && ops.copy_to_user(cb_ptr, &(vlen as u32).to_le_bytes()).is_err() {
        return u64::from(REG_EINVAL);
    }
    if data_ptr == 0 {
        return u64::from(ERROR_SUCCESS);
    }
    if caller_cap < vlen {
        return u64::from(ERROR_MORE_DATA);
    }
    if vlen > 0 && ops.copy_to_user(data_ptr, &val_buf[..vlen]).is_err() {
        return u64::from(REG_EINVAL);
    }
    u64::from(ERROR_SUCCESS)
}

fn adv_reg_delete_value_a(ops: &dyn SyscallHost, hkey: u64, val_name_ptr: u64) -> u64 {
    use crate::registry::{ERROR_INVALID_PARAMETER as REG_EINVAL, ERROR_SUCCESS};
    let mut name_buf = [0u8; 256];
    let val_name = if val_name_ptr != 0 {
        let Some(nlen) = read_user_cstr_256(ops, val_name_ptr, &mut name_buf) else {
            return u64::from(REG_EINVAL);
        };
        let Ok(s) = core::str::from_utf8(&name_buf[..nlen]) else {
            return u64::from(REG_EINVAL);
        };
        s
    } else {
        ""
    };
    match ops.reg_delete_value(hkey, None, val_name) {
        Ok(()) => u64::from(ERROR_SUCCESS),
        Err(status) => u64::from(status),
    }
}

fn adv_reg_close_key(ops: &dyn SyscallHost, hkey: u64) -> u64 {
    match ops.reg_close_key(hkey) {
        Ok(()) => u64::from(crate::registry::ERROR_SUCCESS),
        Err(status) => u64::from(status),
    }
}

fn k32_virtual_protect(
    ops: &dyn SyscallHost,
    addr: u64,
    size_raw: u64,
    new_prot_raw: u64,
    old_prot_ptr: u64,
) -> u64 {
    const PAGE_NOACCESS: u32 = 0x01;
    const PAGE_EXECUTE: u32 = 0x10;
    const PAGE_EXECUTE_READ: u32 = 0x20;
    const PAGE_EXECUTE_READWRITE: u32 = 0x40;

    if old_prot_ptr == 0 || size_raw == 0 {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    let page_base = addr & !0xFFF;
    let end = match addr.checked_add(size_raw) {
        Some(e) => (e + 0xFFF) & !0xFFF,
        None => {
            set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
            return 0;
        }
    };
    let Ok(aligned_len) = usize::try_from(end.saturating_sub(page_base)) else {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };

    let prot = (new_prot_raw as u32) & 0xFF;
    let perms = match prot {
        PAGE_NOACCESS => MapPerms {
            read: false,
            write: false,
            exec: false,
        },
        PAGE_READONLY => MapPerms {
            read: true,
            write: false,
            exec: false,
        },
        PAGE_READWRITE | PAGE_WRITECOPY => MapPerms {
            read: true,
            write: true,
            exec: false,
        },
        PAGE_EXECUTE | PAGE_EXECUTE_READ => MapPerms {
            read: true,
            write: false,
            exec: true,
        },
        // Keep W^X discipline: map RWX request to RW for data reloc fixups.
        PAGE_EXECUTE_READWRITE => MapPerms {
            read: true,
            write: true,
            exec: false,
        },
        _ => {
            set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
            return 0;
        }
    };

    let old_prot = match ops.query_memory(page_base) {
        Some((_, _, p)) if p.exec => PAGE_EXECUTE_READ,
        Some((_, _, p)) if p.write => PAGE_READWRITE,
        Some((_, _, p)) if p.read => PAGE_READONLY,
        _ => PAGE_READWRITE,
    };

    if ops.protect_memory(page_base, aligned_len, perms).is_err() {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    if ops
        .copy_to_user(old_prot_ptr, &old_prot.to_le_bytes())
        .is_err()
    {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    1
}

fn k32_virtual_query(ops: &dyn SyscallHost, addr: u64, buf_ptr: u64, len_raw: u64) -> u64 {
    const MEM_COMMIT: u32 = 0x1000;
    const MEM_FREE: u32 = 0x10000;
    const MEM_PRIVATE: u32 = 0x20000;
    const PAGE_NOACCESS: u32 = 0x01;
    const PAGE_EXECUTE_READ: u32 = 0x20;

    if buf_ptr == 0 || (len_raw as usize) < size_of::<MemoryBasicInformation64>() {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    let page_addr = addr & !0xFFF;
    let mbi = match ops.query_memory(page_addr) {
        Some((base, region_size, perms)) => {
            let prot = if perms.exec {
                PAGE_EXECUTE_READ
            } else if perms.write {
                PAGE_READWRITE
            } else if perms.read {
                PAGE_READONLY
            } else {
                PAGE_NOACCESS
            };
            MemoryBasicInformation64 {
                base_address: base,
                allocation_base: base,
                allocation_protect: prot,
                partition_id: 0,
                _pad0: 0,
                region_size: region_size as u64,
                state: MEM_COMMIT,
                protect: prot,
                region_type: MEM_PRIVATE,
                _pad1: 0,
            }
        }
        None => MemoryBasicInformation64 {
            base_address: page_addr,
            allocation_base: 0,
            allocation_protect: 0,
            partition_id: 0,
            _pad0: 0,
            region_size: 4096,
            state: MEM_FREE,
            protect: PAGE_NOACCESS,
            region_type: 0,
            _pad1: 0,
        },
    };
    // SAFETY: `MemoryBasicInformation64` is `#[repr(C)]` (48 bytes) with all fields initialized.
    let raw = unsafe {
        core::slice::from_raw_parts(
            (&mbi as *const MemoryBasicInformation64) as *const u8,
            size_of::<MemoryBasicInformation64>(),
        )
    };
    if ops.copy_to_user(buf_ptr, raw).is_err() {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    size_of::<MemoryBasicInformation64>() as u64
}

fn is_builtin_system_dll(name: &str) -> bool {
    let canon = crate::pe32plus::canonicalize_dll_name(name);
    let base = canon.rsplit(['\\', '/']).next().unwrap_or(canon);
    base.eq_ignore_ascii_case("kernel32.dll")
        || base.eq_ignore_ascii_case("kernel32")
        || base.eq_ignore_ascii_case("kernelbase.dll")
        || base.eq_ignore_ascii_case("kernelbase")
        || base.eq_ignore_ascii_case("ntdll.dll")
        || base.eq_ignore_ascii_case("ntdll")
        || base.eq_ignore_ascii_case("advapi32.dll")
        || base.eq_ignore_ascii_case("advapi32")
        || base.eq_ignore_ascii_case("user32.dll")
        || base.eq_ignore_ascii_case("user32")
        || base.eq_ignore_ascii_case("gdi32.dll")
        || base.eq_ignore_ascii_case("gdi32")
        || base.eq_ignore_ascii_case("ws2_32.dll")
        || base.eq_ignore_ascii_case("ws2_32")
}

fn k32_get_module_handle_by_str(ops: &dyn SyscallHost, name: &str) -> u64 {
    const STUB_BASE: u64 = 0x0000_7FFF_D000_0000;
    let canon = crate::pe32plus::canonicalize_dll_name(name);
    if is_builtin_system_dll(canon) {
        return STUB_BASE;
    }
    if let Some(base) = ops.find_loaded_module(canon) {
        return base;
    }
    set_teb_last_error(ops, ERROR_MOD_NOT_FOUND);
    0
}

fn k32_load_library_by_str(ops: &dyn SyscallHost, name: &str) -> u64 {
    const STUB_BASE: u64 = 0x0000_7FFF_D000_0000;
    let canon = crate::pe32plus::canonicalize_dll_name(name);
    if is_builtin_system_dll(canon) {
        return STUB_BASE;
    }
    if let Some(base) = ops.find_loaded_module(canon) {
        return base;
    }
    match ops.load_library(canon) {
        Ok(base) => base,
        Err(_) => {
            set_teb_last_error(ops, ERROR_MOD_NOT_FOUND);
            0
        }
    }
}

fn k32_get_module_handle_a(ops: &dyn SyscallHost, name_ptr: u64) -> u64 {
    if name_ptr == 0 {
        return read_user_u64(ops, PEB_USER_VADDR + 0x10).unwrap_or(0x0000_0002_0000_0000);
    }
    let mut nbuf = [0u8; 256];
    let Some(nlen) = read_user_cstr_256(ops, name_ptr, &mut nbuf) else {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };
    let Ok(name) = core::str::from_utf8(&nbuf[..nlen]) else {
        return 0;
    };
    k32_get_module_handle_by_str(ops, name)
}

fn k32_load_library_a(ops: &dyn SyscallHost, name_ptr: u64) -> u64 {
    if name_ptr == 0 {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    let mut nbuf = [0u8; 256];
    let Some(nlen) = read_user_cstr_256(ops, name_ptr, &mut nbuf) else {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };
    let Ok(name) = core::str::from_utf8(&nbuf[..nlen]) else {
        return 0;
    };
    k32_load_library_by_str(ops, name)
}

fn k32_get_proc_address(ops: &dyn SyscallHost, hmod: u64, proc_name_ptr: u64) -> u64 {
    const STUB_BASE: u64 = 0x0000_7FFF_D000_0000;
    if proc_name_ptr == 0 {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    // Ordinal lookup: HIWORD(lpProcName) == 0 (`proc_name_ptr < 0x10000`).
    if proc_name_ptr < 0x1_0000 {
        let ord = proc_name_ptr as u16;
        if let Some(addr) = ops.resolve_module_proc(hmod, None, ord) {
            return addr;
        }
        set_teb_last_error(ops, ERROR_PROC_NOT_FOUND);
        return 0;
    }
    let mut nbuf = [0u8; 256];
    let Some(nlen) = read_user_cstr_256(ops, proc_name_ptr, &mut nbuf) else {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };
    let Ok(fn_name) = core::str::from_utf8(&nbuf[..nlen]) else {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };
    if hmod == 0 || hmod == STUB_BASE {
        if let Some(addr) = crate::lookup_builtin_export(fn_name, STUB_BASE) {
            return addr;
        }
    }
    if let Some(addr) = ops.resolve_module_proc(hmod, Some(fn_name), 0) {
        return addr;
    }
    if let Some(addr) = crate::lookup_builtin_export(fn_name, STUB_BASE) {
        return addr;
    }
    set_teb_last_error(ops, ERROR_PROC_NOT_FOUND);
    0
}

/// Encodes UTF-8 (or Latin-1 when `code_page != 65001` and invalid UTF-8) bytes into UTF-16LE.
/// When `dst` is `None`, computes and returns only the required UTF-16 code-unit count.
pub(crate) fn encode_mb_to_utf16(
    code_page: u32,
    src: &[u8],
    mut dst: Option<&mut [u16]>,
) -> Result<usize, u32> {
    let mut out_idx = 0usize;
    if code_page == 65001 || core::str::from_utf8(src).is_ok() {
        let Ok(s) = core::str::from_utf8(src) else {
            return Err(ERROR_NO_UNICODE_TRANSLATION);
        };
        for ch in s.chars() {
            let mut tmp = [0u16; 2];
            let units = ch.encode_utf16(&mut tmp);
            if let Some(ref mut out) = dst {
                if out_idx + units.len() > out.len() {
                    return Err(ERROR_INSUFFICIENT_BUFFER);
                }
                for &u in units.iter() {
                    out[out_idx] = u;
                    out_idx += 1;
                }
            } else {
                out_idx += units.len();
            }
        }
    } else {
        for &b in src {
            if let Some(ref mut out) = dst {
                if out_idx >= out.len() {
                    return Err(ERROR_INSUFFICIENT_BUFFER);
                }
                out[out_idx] = u16::from(b);
            }
            out_idx += 1;
        }
    }
    Ok(out_idx)
}

/// Decodes UTF-16 code units (including UTF-16 surrogate pairs) into UTF-8 bytes.
/// When `dst` is `None`, computes and returns only the required byte count.
pub(crate) fn encode_utf16_to_utf8(
    src: &[u16],
    mut dst: Option<&mut [u8]>,
) -> Result<usize, u32> {
    let mut out_idx = 0usize;
    for decoded in char::decode_utf16(src.iter().copied()) {
        let ch = decoded.unwrap_or('\u{FFFD}');
        let mut tmp = [0u8; 4];
        let enc = ch.encode_utf8(&mut tmp).as_bytes();
        if let Some(ref mut out) = dst {
            if out_idx + enc.len() > out.len() {
                return Err(ERROR_INSUFFICIENT_BUFFER);
            }
            out[out_idx..out_idx + enc.len()].copy_from_slice(enc);
        }
        out_idx += enc.len();
    }
    Ok(out_idx)
}

/// Reads a NUL-terminated UTF-16LE user string (`LPCWSTR`) and converts it to UTF-8 in `out`.
/// Set `allow_empty = true` for optional empty strings (`L""`, e.g. registry default value).
fn read_user_wstr_utf8(
    ops: &dyn SyscallHost,
    ptr: u64,
    out: &mut [u8],
    allow_empty: bool,
) -> Option<usize> {
    if ptr == 0 {
        return None;
    }
    let mut wbuf = [0u16; 260];
    let mut wlen = 0usize;
    while wlen < wbuf.len() {
        let mut raw = [0u8; 2];
        ops.copy_from_user(&mut raw, ptr.checked_add((wlen * 2) as u64)?)
            .ok()?;
        let u = u16::from_le_bytes(raw);
        if u == 0 {
            break;
        }
        wbuf[wlen] = u;
        wlen += 1;
    }
    if wlen == wbuf.len() || (!allow_empty && wlen == 0) {
        return None;
    }
    encode_utf16_to_utf8(&wbuf[..wlen], Some(out)).ok()
}

fn write_user_utf16_slice(ops: &dyn SyscallHost, dst_ptr: u64, units: &[u16]) -> Result<(), ()> {
    let mut chunk = [0u8; 128];
    let mut idx = 0usize;
    while idx < units.len() {
        let take = (units.len() - idx).min(64);
        for k in 0..take {
            let le = units[idx + k].to_le_bytes();
            chunk[k * 2] = le[0];
            chunk[k * 2 + 1] = le[1];
        }
        let addr = dst_ptr.checked_add((idx * 2) as u64).ok_or(())?;
        ops.copy_to_user(addr, &chunk[..take * 2]).map_err(|_| ())?;
        idx += take;
    }
    Ok(())
}

fn k32_multi_byte_to_wide_char(
    ops: &dyn SyscallHost,
    code_page_raw: u64,
    _flags_raw: u64,
    mb_ptr: u64,
    cb_mb_raw: u64,
    user_rsp: u64,
) -> u64 {
    let Ok(wc_ptr) = read_user_u64(ops, user_rsp.wrapping_add(0x28)) else {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };
    let Ok(cch_wc_u64) = read_user_u64(ops, user_rsp.wrapping_add(0x30)) else {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };
    let cb_mb = cb_mb_raw as i32;
    let cch_wc = cch_wc_u64 as i32;
    if mb_ptr == 0 || cb_mb == 0 || cch_wc < 0 || (cch_wc > 0 && wc_ptr == 0) {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }

    let mut src_buf = [0u8; 512];
    let src_len = if cb_mb < 0 {
        let mut n = 0usize;
        loop {
            if n >= src_buf.len() {
                set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
                return 0;
            }
            let mut b = [0u8; 1];
            if ops.copy_from_user(&mut b, mb_ptr.wrapping_add(n as u64)).is_err() {
                set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
                return 0;
            }
            src_buf[n] = b[0];
            n += 1;
            if b[0] == 0 {
                break;
            }
        }
        n
    } else {
        let n = (cb_mb as usize).min(src_buf.len());
        if ops.copy_from_user(&mut src_buf[..n], mb_ptr).is_err() {
            set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
            return 0;
        }
        n
    };

    let code_page = code_page_raw as u32;
    if cch_wc == 0 {
        return match encode_mb_to_utf16(code_page, &src_buf[..src_len], None) {
            Ok(needed) => needed as u64,
            Err(err) => {
                set_teb_last_error(ops, err);
                0
            }
        };
    }

    let mut wout = [0u16; 512];
    let cap = (cch_wc as usize).min(wout.len());
    match encode_mb_to_utf16(code_page, &src_buf[..src_len], Some(&mut wout[..cap])) {
        Ok(written) => {
            if write_user_utf16_slice(ops, wc_ptr, &wout[..written]).is_err() {
                set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
                return 0;
            }
            written as u64
        }
        Err(err) => {
            set_teb_last_error(ops, err);
            0
        }
    }
}

fn k32_wide_char_to_multi_byte(
    ops: &dyn SyscallHost,
    _code_page_raw: u64,
    _flags_raw: u64,
    wc_ptr: u64,
    cch_wc_raw: u64,
    user_rsp: u64,
) -> u64 {
    let Ok(mb_ptr) = read_user_u64(ops, user_rsp.wrapping_add(0x28)) else {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };
    let Ok(cb_mb_u64) = read_user_u64(ops, user_rsp.wrapping_add(0x30)) else {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };
    let used_def_ptr = read_user_u64(ops, user_rsp.wrapping_add(0x40)).unwrap_or(0);
    let cch_wc = cch_wc_raw as i32;
    let cb_mb = cb_mb_u64 as i32;
    if wc_ptr == 0 || cch_wc == 0 || cb_mb < 0 || (cb_mb > 0 && mb_ptr == 0) {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }

    let mut wsrc = [0u16; 512];
    let wlen = if cch_wc < 0 {
        let mut n = 0usize;
        loop {
            if n >= wsrc.len() {
                set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
                return 0;
            }
            let mut raw = [0u8; 2];
            if ops
                .copy_from_user(&mut raw, wc_ptr.wrapping_add((n * 2) as u64))
                .is_err()
            {
                set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
                return 0;
            }
            let u = u16::from_le_bytes(raw);
            wsrc[n] = u;
            n += 1;
            if u == 0 {
                break;
            }
        }
        n
    } else {
        let n = (cch_wc as usize).min(wsrc.len());
        for i in 0..n {
            let mut raw = [0u8; 2];
            if ops
                .copy_from_user(&mut raw, wc_ptr.wrapping_add((i * 2) as u64))
                .is_err()
            {
                set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
                return 0;
            }
            wsrc[i] = u16::from_le_bytes(raw);
        }
        n
    };

    if used_def_ptr != 0 {
        let _ = ops.copy_to_user(used_def_ptr, &0u32.to_le_bytes());
    }

    if cb_mb == 0 {
        return match encode_utf16_to_utf8(&wsrc[..wlen], None) {
            Ok(needed) => needed as u64,
            Err(err) => {
                set_teb_last_error(ops, err);
                0
            }
        };
    }

    let mut mb_out = [0u8; 1024];
    let cap = (cb_mb as usize).min(mb_out.len());
    match encode_utf16_to_utf8(&wsrc[..wlen], Some(&mut mb_out[..cap])) {
        Ok(written) => {
            if ops.copy_to_user(mb_ptr, &mb_out[..written]).is_err() {
                set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
                return 0;
            }
            written as u64
        }
        Err(err) => {
            set_teb_last_error(ops, err);
            0
        }
    }
}

fn translate_wpath<'a>(
    ops: &dyn SyscallHost,
    wpath_ptr: u64,
    cwd_buf: &mut [u8; 256],
    vfs_buf: &'a mut [u8; 264],
) -> Option<&'a str> {
    let mut utf8_raw = [0u8; 260];
    let len = read_user_wstr_utf8(ops, wpath_ptr, &mut utf8_raw, false)?;
    let raw_str = core::str::from_utf8(&utf8_raw[..len]).ok()?;
    let cwd_opt = ops
        .get_cwd(cwd_buf)
        .ok()
        .and_then(|n| core::str::from_utf8(&cwd_buf[..n]).ok());
    translate_win_path(raw_str, cwd_opt, vfs_buf).ok()
}

fn k32_create_file_w(
    ops: &dyn SyscallHost,
    path_ptr: u64,
    desired_access: u64,
    user_rsp: u64,
) -> u64 {
    if path_ptr == 0 {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return INVALID_HANDLE_VALUE;
    }
    let Ok(disp_raw) = read_user_u64(ops, user_rsp.wrapping_add(0x28)) else {
        return INVALID_HANDLE_VALUE;
    };
    let (create, truncate) = match disp_raw as u32 {
        1 => (true, false),
        2 => (true, true),
        3 => (false, false),
        4 => (true, false),
        5 => (false, true),
        _ => return INVALID_HANDLE_VALUE,
    };
    let mut cwd_buf = [0u8; 256];
    let mut vfs_buf = [0u8; 264];
    let Some(vfs_path) = translate_wpath(ops, path_ptr, &mut cwd_buf, &mut vfs_buf) else {
        set_teb_last_error(ops, crate::registry::ERROR_FILE_NOT_FOUND);
        return INVALID_HANDLE_VALUE;
    };
    let access = desired_access as u32;
    let writable = (access & 0x4000_0000) != 0 || (access & 0x1000_0000) != 0 || create || truncate;
    match ops.open_file(vfs_path, create, truncate, writable) {
        Ok(kh) => {
            set_teb_last_error(ops, 0);
            u64::from(kh) << 2
        }
        Err(_) => {
            set_teb_last_error(ops, crate::registry::ERROR_FILE_NOT_FOUND);
            INVALID_HANDLE_VALUE
        }
    }
}

fn k32_delete_file_w(ops: &dyn SyscallHost, path_ptr: u64) -> u64 {
    let mut cwd_buf = [0u8; 256];
    let mut vfs_buf = [0u8; 264];
    let Some(vfs_path) = translate_wpath(ops, path_ptr, &mut cwd_buf, &mut vfs_buf) else {
        set_teb_last_error(ops, crate::registry::ERROR_FILE_NOT_FOUND);
        return 0;
    };
    if ops.remove_path(vfs_path).is_ok() {
        1
    } else {
        set_teb_last_error(ops, crate::registry::ERROR_FILE_NOT_FOUND);
        0
    }
}

fn k32_create_directory_w(ops: &dyn SyscallHost, path_ptr: u64) -> u64 {
    let mut cwd_buf = [0u8; 256];
    let mut vfs_buf = [0u8; 264];
    let Some(vfs_path) = translate_wpath(ops, path_ptr, &mut cwd_buf, &mut vfs_buf) else {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };
    match ops.create_dir(vfs_path) {
        Ok(()) => 1,
        Err(HostError::AlreadyExists) => {
            set_teb_last_error(ops, ERROR_ALREADY_EXISTS);
            0
        }
        Err(_) => {
            set_teb_last_error(ops, crate::registry::ERROR_FILE_NOT_FOUND);
            0
        }
    }
}

fn k32_remove_directory_w(ops: &dyn SyscallHost, path_ptr: u64) -> u64 {
    let mut cwd_buf = [0u8; 256];
    let mut vfs_buf = [0u8; 264];
    let Some(vfs_path) = translate_wpath(ops, path_ptr, &mut cwd_buf, &mut vfs_buf) else {
        set_teb_last_error(ops, crate::registry::ERROR_FILE_NOT_FOUND);
        return 0;
    };
    if ops.remove_dir(vfs_path).is_ok() { 1 } else { 0 }
}

fn k32_get_file_attributes_w(ops: &dyn SyscallHost, path_ptr: u64) -> u64 {
    let mut cwd_buf = [0u8; 256];
    let mut vfs_buf = [0u8; 264];
    let Some(vfs_path) = translate_wpath(ops, path_ptr, &mut cwd_buf, &mut vfs_buf) else {
        set_teb_last_error(ops, crate::registry::ERROR_FILE_NOT_FOUND);
        return INVALID_FILE_ATTRIBUTES;
    };
    match ops.stat_path(vfs_path) {
        Some((true, _)) => u64::from(FILE_ATTRIBUTE_DIRECTORY),
        Some((false, _)) => u64::from(FILE_ATTRIBUTE_ARCHIVE),
        None => {
            set_teb_last_error(ops, crate::registry::ERROR_FILE_NOT_FOUND);
            INVALID_FILE_ATTRIBUTES
        }
    }
}

fn k32_get_current_directory_w(ops: &dyn SyscallHost, buf_len_raw: u64, buf_ptr: u64) -> u64 {
    let cap = buf_len_raw as u32 as usize;
    let mut neutral = [0u8; 256];
    let Ok(nlen) = ops.get_cwd(&mut neutral) else {
        return 0;
    };
    let Ok(nstr) = core::str::from_utf8(&neutral[..nlen]) else {
        return 0;
    };
    let mut dos = [0u8; 260];
    let Ok(dlen) = neutral_to_dos_path(nstr, &mut dos) else {
        return 0;
    };
    let mut wdos = [0u16; 264];
    let Ok(wlen) = encode_mb_to_utf16(65001, &dos[..dlen], Some(&mut wdos[..262])) else {
        return 0;
    };
    if cap <= wlen {
        return (wlen + 1) as u64;
    }
    if buf_ptr == 0 {
        return 0;
    }
    wdos[wlen] = 0;
    if write_user_utf16_slice(ops, buf_ptr, &wdos[..wlen + 1]).is_err() {
        return 0;
    }
    wlen as u64
}

fn k32_set_current_directory_w(ops: &dyn SyscallHost, path_ptr: u64) -> u64 {
    let mut cwd_buf = [0u8; 256];
    let mut vfs_buf = [0u8; 264];
    let Some(vfs_path) = translate_wpath(ops, path_ptr, &mut cwd_buf, &mut vfs_buf) else {
        set_teb_last_error(ops, crate::registry::ERROR_FILE_NOT_FOUND);
        return 0;
    };
    if ops.set_cwd(vfs_path).is_ok() { 1 } else { 0 }
}

fn k32_get_environment_variable_w(
    ops: &dyn SyscallHost,
    name_ptr: u64,
    buf_ptr: u64,
    size_raw: u64,
) -> u64 {
    let mut name_utf8 = [0u8; 256];
    let Some(name_len) = read_user_wstr_utf8(ops, name_ptr, &mut name_utf8, false) else {
        return 0;
    };
    let Ok(target_name) = core::str::from_utf8(&name_utf8[..name_len]) else {
        return 0;
    };
    let buf_cap = size_raw as u32 as usize;

    let Some(peb) = current_peb_vaddr(ops) else {
        return 0;
    };
    let Ok(params_ptr) = read_user_u64(ops, peb.wrapping_add(0x20)) else {
        return 0;
    };
    if params_ptr == 0 {
        return 0;
    }
    let Ok(env_ptr) = read_user_u64(ops, params_ptr.wrapping_add(0x80)) else {
        return 0;
    };
    if env_ptr == 0 {
        return 0;
    }

    let mut cur = env_ptr;
    let mut wentry = [0u16; 260];
    for _ in 0..64 {
        let mut elen = 0usize;
        while elen < wentry.len() {
            let mut w = [0u8; 2];
            if ops.copy_from_user(&mut w, cur).is_err() {
                return 0;
            }
            cur = cur.wrapping_add(2);
            let ch = u16::from_le_bytes(w);
            if ch == 0 {
                break;
            }
            wentry[elen] = ch;
            elen += 1;
        }
        if elen == 0 {
            break;
        }
        let Some(eq_idx) = wentry[..elen].iter().position(|&c| c == b'=' as u16) else {
            continue;
        };
        let mut key_utf8 = [0u8; 128];
        let Ok(klen) = encode_utf16_to_utf8(&wentry[..eq_idx], Some(&mut key_utf8)) else {
            continue;
        };
        let Ok(kstr) = core::str::from_utf8(&key_utf8[..klen]) else {
            continue;
        };
        if kstr.eq_ignore_ascii_case(target_name) {
            let val_units = &wentry[eq_idx + 1..elen];
            if buf_cap <= val_units.len() {
                return (val_units.len() + 1) as u64;
            }
            if buf_ptr == 0 {
                return 0;
            }
            let mut wout = [0u16; 261];
            wout[..val_units.len()].copy_from_slice(val_units);
            wout[val_units.len()] = 0;
            if write_user_utf16_slice(ops, buf_ptr, &wout[..val_units.len() + 1]).is_err() {
                return 0;
            }
            return val_units.len() as u64;
        }
    }
    set_teb_last_error(ops, 203); // ERROR_ENVVAR_NOT_FOUND
    0
}

fn k32_get_module_handle_w(ops: &dyn SyscallHost, name_ptr: u64) -> u64 {
    if name_ptr == 0 {
        let peb = current_peb_vaddr(ops).unwrap_or(PEB_USER_VADDR);
        return read_user_u64(ops, peb.wrapping_add(0x10)).unwrap_or(0x0000_0002_0000_0000);
    }
    let mut nbuf = [0u8; 256];
    let Some(nlen) = read_user_wstr_utf8(ops, name_ptr, &mut nbuf, false) else {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };
    let Ok(name) = core::str::from_utf8(&nbuf[..nlen]) else {
        return 0;
    };
    k32_get_module_handle_by_str(ops, name)
}

fn k32_load_library_w(ops: &dyn SyscallHost, name_ptr: u64) -> u64 {
    let mut nbuf = [0u8; 256];
    let Some(nlen) = read_user_wstr_utf8(ops, name_ptr, &mut nbuf, false) else {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };
    let Ok(name) = core::str::from_utf8(&nbuf[..nlen]) else {
        return 0;
    };
    k32_load_library_by_str(ops, name)
}

fn resolve_module_dos_path(ops: &dyn SyscallHost, hmod: u64, dos_out: &mut [u8; 260]) -> Option<usize> {
    const STUB_BASE: u64 = 0x0000_7FFF_D000_0000;
    let peb = current_peb_vaddr(ops).unwrap_or(PEB_USER_VADDR);
    let exe_base = read_user_u64(ops, peb.wrapping_add(0x10)).unwrap_or(0x0000_0002_0000_0000);
    let query_mod = if hmod == exe_base { 0 } else { hmod };
    if query_mod == STUB_BASE {
        let s = b"C:\\Windows\\System32\\kernel32.dll";
        dos_out[..s.len()].copy_from_slice(s);
        return Some(s.len());
    }
    let mut vfs_buf = [0u8; 256];
    let n = ops.get_module_path(query_mod, &mut vfs_buf).ok()?;
    let vfs_str = core::str::from_utf8(&vfs_buf[..n]).ok()?;
    neutral_to_dos_path(vfs_str, dos_out).ok()
}

fn k32_get_module_file_name_a(ops: &dyn SyscallHost, hmod: u64, buf_ptr: u64, size_raw: u64) -> u64 {
    let cap = size_raw as u32 as usize;
    if buf_ptr == 0 || cap == 0 {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    let mut dos = [0u8; 260];
    let Some(dlen) = resolve_module_dos_path(ops, hmod, &mut dos) else {
        set_teb_last_error(ops, ERROR_MOD_NOT_FOUND);
        return 0;
    };
    let mut out = [0u8; 261];
    if dlen < cap {
        out[..dlen].copy_from_slice(&dos[..dlen]);
        out[dlen] = 0;
        if ops.copy_to_user(buf_ptr, &out[..dlen + 1]).is_err() {
            return 0;
        }
        set_teb_last_error(ops, 0);
        dlen as u64
    } else {
        let copy_n = (cap - 1).min(260);
        out[..copy_n].copy_from_slice(&dos[..copy_n]);
        out[copy_n] = 0;
        if ops.copy_to_user(buf_ptr, &out[..copy_n + 1]).is_err() {
            return 0;
        }
        set_teb_last_error(ops, ERROR_INSUFFICIENT_BUFFER);
        cap as u64
    }
}

fn k32_get_module_file_name_w(ops: &dyn SyscallHost, hmod: u64, buf_ptr: u64, size_raw: u64) -> u64 {
    let cap = size_raw as u32 as usize;
    if buf_ptr == 0 || cap == 0 {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    let mut dos = [0u8; 260];
    let Some(dlen) = resolve_module_dos_path(ops, hmod, &mut dos) else {
        set_teb_last_error(ops, ERROR_MOD_NOT_FOUND);
        return 0;
    };
    let mut wdos = [0u16; 262];
    let Ok(wlen) = encode_mb_to_utf16(65001, &dos[..dlen], Some(&mut wdos[..260])) else {
        return 0;
    };
    if wlen < cap {
        wdos[wlen] = 0;
        if write_user_utf16_slice(ops, buf_ptr, &wdos[..wlen + 1]).is_err() {
            return 0;
        }
        set_teb_last_error(ops, 0);
        wlen as u64
    } else {
        let copy_n = (cap - 1).min(260);
        wdos[copy_n] = 0;
        if write_user_utf16_slice(ops, buf_ptr, &wdos[..copy_n + 1]).is_err() {
            return 0;
        }
        set_teb_last_error(ops, ERROR_INSUFFICIENT_BUFFER);
        cap as u64
    }
}

fn k32_get_console_mode(ops: &dyn SyscallHost, handle_raw: u64, mode_out_ptr: u64) -> u64 {
    if mode_out_ptr == 0 {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    let Ok(kh) = translate_win_handle(handle_raw) else {
        set_teb_last_error(ops, ERROR_INVALID_HANDLE);
        return 0;
    };
    let Ok((raw, echo)) = ops.console_get_mode(kh) else {
        set_teb_last_error(ops, ERROR_INVALID_HANDLE);
        return 0;
    };
    let mode: u32 = if kh == 0 {
        if raw {
            0
        } else {
            ENABLE_PROCESSED_INPUT
                | ENABLE_LINE_INPUT
                | if echo { ENABLE_ECHO_INPUT } else { 0 }
        }
    } else {
        ENABLE_PROCESSED_OUTPUT | ENABLE_WRAP_AT_EOL_OUTPUT
    };
    if ops.copy_to_user(mode_out_ptr, &mode.to_le_bytes()).is_err() {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    1
}

fn k32_set_console_mode(ops: &dyn SyscallHost, handle_raw: u64, mode_raw: u64) -> u64 {
    let Ok(kh) = translate_win_handle(handle_raw) else {
        set_teb_last_error(ops, ERROR_INVALID_HANDLE);
        return 0;
    };
    let mode = mode_raw as u32;
    if kh == 0 {
        let raw = (mode & ENABLE_LINE_INPUT) == 0;
        let echo = (mode & ENABLE_ECHO_INPUT) != 0;
        if ops.console_set_mode(kh, raw, echo).is_err() {
            set_teb_last_error(ops, ERROR_INVALID_HANDLE);
            return 0;
        }
    } else if ops.console_get_mode(kh).is_err() {
        set_teb_last_error(ops, ERROR_INVALID_HANDLE);
        return 0;
    }
    1
}

fn k32_write_console_a(
    ops: &dyn SyscallHost,
    handle_raw: u64,
    buf_ptr: u64,
    chars_raw: u64,
    written_ptr: u64,
) -> u64 {
    let Ok(kh) = translate_win_handle(handle_raw) else {
        set_teb_last_error(ops, ERROR_INVALID_HANDLE);
        return 0;
    };
    let count = chars_raw as u32 as usize;
    if count > 0 && buf_ptr == 0 {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    let mut done = 0usize;
    let mut chunk = [0u8; IO_CHUNK_SIZE];
    while done < count {
        let step = (count - done).min(IO_CHUNK_SIZE);
        if ops
            .copy_from_user(&mut chunk[..step], buf_ptr.wrapping_add(done as u64))
            .is_err()
        {
            set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
            return 0;
        }
        match ops.write_handle(kh, &chunk[..step]) {
            Ok(0) => break,
            Ok(n) => done += n,
            Err(_) => {
                set_teb_last_error(ops, ERROR_INVALID_HANDLE);
                return 0;
            }
        }
    }
    if written_ptr != 0
        && ops
            .copy_to_user(written_ptr, &(done as u32).to_le_bytes())
            .is_err()
    {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    1
}

fn k32_write_console_w(
    ops: &dyn SyscallHost,
    handle_raw: u64,
    buf_ptr: u64,
    chars_raw: u64,
    written_ptr: u64,
) -> u64 {
    let Ok(kh) = translate_win_handle(handle_raw) else {
        set_teb_last_error(ops, ERROR_INVALID_HANDLE);
        return 0;
    };
    let count = chars_raw as u32 as usize;
    if count > 0 && buf_ptr == 0 {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    let mut done_wchars = 0usize;
    let mut wchunk = [0u16; 128];
    let mut u8chunk = [0u8; 512];
    while done_wchars < count {
        let mut step = (count - done_wchars).min(128);
        for i in 0..step {
            let mut raw = [0u8; 2];
            if ops
                .copy_from_user(
                    &mut raw,
                    buf_ptr.wrapping_add(((done_wchars + i) * 2) as u64),
                )
                .is_err()
            {
                set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
                return 0;
            }
            wchunk[i] = u16::from_le_bytes(raw);
        }
        // Avoid splitting a trailing UTF-16 high surrogate across chunk boundaries.
        if step > 1 && done_wchars + step < count && (0xD800..=0xDBFF).contains(&wchunk[step - 1]) {
            step -= 1;
        }
        let Ok(u8len) = encode_utf16_to_utf8(&wchunk[..step], Some(&mut u8chunk)) else {
            set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
            return 0;
        };
        if u8len > 0 && ops.write_handle(kh, &u8chunk[..u8len]).is_err() {
            set_teb_last_error(ops, ERROR_INVALID_HANDLE);
            return 0;
        }
        done_wchars += step;
    }
    if written_ptr != 0
        && ops
            .copy_to_user(written_ptr, &(done_wchars as u32).to_le_bytes())
            .is_err()
    {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    1
}

fn k32_read_console_a(
    ops: &dyn SyscallHost,
    handle_raw: u64,
    buf_ptr: u64,
    chars_raw: u64,
    read_ptr: u64,
) -> u64 {
    k32_read_file(ops, handle_raw, buf_ptr, chars_raw, read_ptr)
}

fn k32_read_console_w(
    ops: &dyn SyscallHost,
    handle_raw: u64,
    buf_ptr: u64,
    chars_raw: u64,
    read_ptr: u64,
) -> u64 {
    let Ok(kh) = translate_win_handle(handle_raw) else {
        set_teb_last_error(ops, ERROR_INVALID_HANDLE);
        return 0;
    };
    let max_chars = (chars_raw as u32 as usize).min(256);
    if max_chars == 0 {
        if read_ptr != 0 {
            let _ = ops.copy_to_user(read_ptr, &0u32.to_le_bytes());
        }
        return 1;
    }
    if buf_ptr == 0 {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    let mut raw = [0u8; 256];
    let Ok(got) = ops.read_handle(kh, &mut raw[..max_chars]) else {
        set_teb_last_error(ops, ERROR_INVALID_HANDLE);
        return 0;
    };
    let mut wout = [0u16; 256];
    let wlen = encode_mb_to_utf16(65001, &raw[..got], Some(&mut wout[..max_chars])).unwrap_or(0);
    if write_user_utf16_slice(ops, buf_ptr, &wout[..wlen]).is_err() {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    if read_ptr != 0
        && ops
            .copy_to_user(read_ptr, &(wlen as u32).to_le_bytes())
            .is_err()
    {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    1
}

fn k32_get_console_screen_buffer_info(ops: &dyn SyscallHost, handle_raw: u64, info_ptr: u64) -> u64 {
    if info_ptr == 0 {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    let Ok(kh) = translate_win_handle(handle_raw) else {
        set_teb_last_error(ops, ERROR_INVALID_HANDLE);
        return 0;
    };
    let Ok((cols_u16, rows_u16)) = ops.console_get_size(kh) else {
        set_teb_last_error(ops, ERROR_INVALID_HANDLE);
        return 0;
    };
    let cols = (cols_u16 as i16).max(80);
    let rows = (rows_u16 as i16).max(25);
    let (cx, cy, attrs) = with_console_st(|st| (st.cursor_x, st.cursor_y, st.attributes));
    let csbi = ConsoleScreenBufferInfo {
        dw_size: WinCoord { x: cols, y: rows },
        dw_cursor_position: WinCoord { x: cx, y: cy },
        w_attributes: attrs,
        sr_window: WinSmallRect {
            left: 0,
            top: 0,
            right: cols - 1,
            bottom: rows - 1,
        },
        dw_maximum_window_size: WinCoord { x: cols, y: rows },
    };
    // SAFETY: `ConsoleScreenBufferInfo` is `#[repr(C)]` (22 bytes) with zero uninitialized padding.
    let raw = unsafe {
        core::slice::from_raw_parts(
            (&csbi as *const ConsoleScreenBufferInfo) as *const u8,
            size_of::<ConsoleScreenBufferInfo>(),
        )
    };
    if ops.copy_to_user(info_ptr, raw).is_err() {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    1
}

fn adv_reg_create_key_ex_w(
    ops: &dyn SyscallHost,
    hkey: u64,
    subkey_ptr: u64,
    user_rsp: u64,
) -> u64 {
    use crate::registry::{
        ERROR_INVALID_PARAMETER as REG_EINVAL, ERROR_SUCCESS, REG_CREATED_NEW_KEY,
        REG_OPENED_EXISTING_KEY,
    };
    let Ok(phk_result) = read_user_u64(ops, user_rsp.wrapping_add(0x40)) else {
        return u64::from(REG_EINVAL);
    };
    let disp_ptr = read_user_u64(ops, user_rsp.wrapping_add(0x48)).unwrap_or(0);
    if phk_result == 0 {
        return u64::from(REG_EINVAL);
    }
    let mut sub_buf = [0u8; 256];
    let subkey = if subkey_ptr != 0 {
        let Some(slen) = read_user_wstr_utf8(ops, subkey_ptr, &mut sub_buf, true) else {
            return u64::from(REG_EINVAL);
        };
        let Ok(s) = core::str::from_utf8(&sub_buf[..slen]) else {
            return u64::from(REG_EINVAL);
        };
        s
    } else {
        ""
    };
    match ops.reg_create_or_open_key(hkey, subkey, true) {
        Ok((new_hkey, created)) => {
            if ops.copy_to_user(phk_result, &new_hkey.to_le_bytes()).is_err() {
                let _ = ops.reg_close_key(new_hkey);
                return u64::from(REG_EINVAL);
            }
            if disp_ptr != 0 {
                let disp = if created {
                    REG_CREATED_NEW_KEY
                } else {
                    REG_OPENED_EXISTING_KEY
                };
                let _ = ops.copy_to_user(disp_ptr, &disp.to_le_bytes());
            }
            u64::from(ERROR_SUCCESS)
        }
        Err(status) => u64::from(status),
    }
}

fn adv_reg_open_key_ex_w(
    ops: &dyn SyscallHost,
    hkey: u64,
    subkey_ptr: u64,
    user_rsp: u64,
) -> u64 {
    use crate::registry::{ERROR_INVALID_PARAMETER as REG_EINVAL, ERROR_SUCCESS};
    let Ok(phk_result) = read_user_u64(ops, user_rsp.wrapping_add(0x28)) else {
        return u64::from(REG_EINVAL);
    };
    if phk_result == 0 {
        return u64::from(REG_EINVAL);
    }
    let mut sub_buf = [0u8; 256];
    let subkey = if subkey_ptr != 0 {
        let Some(slen) = read_user_wstr_utf8(ops, subkey_ptr, &mut sub_buf, true) else {
            return u64::from(REG_EINVAL);
        };
        let Ok(s) = core::str::from_utf8(&sub_buf[..slen]) else {
            return u64::from(REG_EINVAL);
        };
        s
    } else {
        ""
    };
    match ops.reg_create_or_open_key(hkey, subkey, false) {
        Ok((new_hkey, _)) => {
            if ops.copy_to_user(phk_result, &new_hkey.to_le_bytes()).is_err() {
                let _ = ops.reg_close_key(new_hkey);
                return u64::from(REG_EINVAL);
            }
            u64::from(ERROR_SUCCESS)
        }
        Err(status) => u64::from(status),
    }
}

fn adv_reg_set_value_ex_w(
    ops: &dyn SyscallHost,
    hkey: u64,
    val_name_ptr: u64,
    val_type_raw: u64,
    user_rsp: u64,
) -> u64 {
    use crate::registry::{ERROR_INVALID_PARAMETER as REG_EINVAL, ERROR_SUCCESS};
    let Ok(data_ptr) = read_user_u64(ops, user_rsp.wrapping_add(0x28)) else {
        return u64::from(REG_EINVAL);
    };
    let Ok(cb_data_u64) = read_user_u64(ops, user_rsp.wrapping_add(0x30)) else {
        return u64::from(REG_EINVAL);
    };
    let cb_data = cb_data_u64 as u32 as usize;
    if cb_data > 512 || (cb_data > 0 && data_ptr == 0) {
        return u64::from(REG_EINVAL);
    }
    let mut name_buf = [0u8; 256];
    let val_name = if val_name_ptr != 0 {
        let Some(nlen) = read_user_wstr_utf8(ops, val_name_ptr, &mut name_buf, true) else {
            return u64::from(REG_EINVAL);
        };
        let Ok(s) = core::str::from_utf8(&name_buf[..nlen]) else {
            return u64::from(REG_EINVAL);
        };
        s
    } else {
        ""
    };
    let mut data_buf = [0u8; 512];
    if cb_data > 0 && ops.copy_from_user(&mut data_buf[..cb_data], data_ptr).is_err() {
        return u64::from(REG_EINVAL);
    }
    let val_type = val_type_raw as u32;
    // REG_SZ (1) and REG_EXPAND_SZ (2): convert UTF-16LE bytes to NUL-terminated UTF-8 in hive.
    if val_type == 1 || val_type == 2 {
        let wcount = cb_data / 2;
        let mut wunits = [0u16; 256];
        let mut actual_w = 0usize;
        for i in 0..wcount {
            let u = u16::from_le_bytes([data_buf[i * 2], data_buf[i * 2 + 1]]);
            if u == 0 {
                break;
            }
            wunits[actual_w] = u;
            actual_w += 1;
        }
        let mut utf8_val = [0u8; 512];
        let Ok(ulen) = encode_utf16_to_utf8(&wunits[..actual_w], Some(&mut utf8_val[..511])) else {
            return u64::from(REG_EINVAL);
        };
        utf8_val[ulen] = 0;
        return match ops.reg_set_value(hkey, None, val_name, val_type, &utf8_val[..ulen + 1]) {
            Ok(()) => u64::from(ERROR_SUCCESS),
            Err(status) => u64::from(status),
        };
    }
    match ops.reg_set_value(hkey, None, val_name, val_type, &data_buf[..cb_data]) {
        Ok(()) => u64::from(ERROR_SUCCESS),
        Err(status) => u64::from(status),
    }
}

fn adv_reg_query_value_ex_w(
    ops: &dyn SyscallHost,
    hkey: u64,
    val_name_ptr: u64,
    type_ptr: u64,
    user_rsp: u64,
) -> u64 {
    use crate::registry::{
        ERROR_INVALID_PARAMETER as REG_EINVAL, ERROR_MORE_DATA, ERROR_SUCCESS,
    };
    let Ok(data_ptr) = read_user_u64(ops, user_rsp.wrapping_add(0x28)) else {
        return u64::from(REG_EINVAL);
    };
    let Ok(cb_ptr) = read_user_u64(ops, user_rsp.wrapping_add(0x30)) else {
        return u64::from(REG_EINVAL);
    };
    if data_ptr != 0 && cb_ptr == 0 {
        return u64::from(REG_EINVAL);
    }
    let mut name_buf = [0u8; 256];
    let val_name = if val_name_ptr != 0 {
        let Some(nlen) = read_user_wstr_utf8(ops, val_name_ptr, &mut name_buf, true) else {
            return u64::from(REG_EINVAL);
        };
        let Ok(s) = core::str::from_utf8(&name_buf[..nlen]) else {
            return u64::from(REG_EINVAL);
        };
        s
    } else {
        ""
    };

    let mut caller_cap = 0usize;
    if cb_ptr != 0 {
        let mut raw_cb = [0u8; 4];
        if ops.copy_from_user(&mut raw_cb, cb_ptr).is_err() {
            return u64::from(REG_EINVAL);
        }
        caller_cap = u32::from_le_bytes(raw_cb) as usize;
    }

    let mut val_buf = [0u8; 512];
    let (vtype, vlen) = match ops.reg_query_value(hkey, None, val_name, Some(&mut val_buf)) {
        Ok(pair) => pair,
        Err(status) => return u64::from(status),
    };

    if vtype == 1 || vtype == 2 {
        let trimmed = val_buf[..vlen]
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(vlen);
        let mut wout = [0u16; 260];
        let Ok(wchars) = encode_mb_to_utf16(65001, &val_buf[..trimmed], Some(&mut wout[..259]))
        else {
            return u64::from(REG_EINVAL);
        };
        wout[wchars] = 0;
        let byte_len = (wchars + 1) * 2;
        if type_ptr != 0 && ops.copy_to_user(type_ptr, &vtype.to_le_bytes()).is_err() {
            return u64::from(REG_EINVAL);
        }
        if cb_ptr != 0 && ops.copy_to_user(cb_ptr, &(byte_len as u32).to_le_bytes()).is_err() {
            return u64::from(REG_EINVAL);
        }
        if data_ptr == 0 {
            return u64::from(ERROR_SUCCESS);
        }
        if caller_cap < byte_len {
            return u64::from(ERROR_MORE_DATA);
        }
        if write_user_utf16_slice(ops, data_ptr, &wout[..wchars + 1]).is_err() {
            return u64::from(REG_EINVAL);
        }
        return u64::from(ERROR_SUCCESS);
    }

    if type_ptr != 0 && ops.copy_to_user(type_ptr, &vtype.to_le_bytes()).is_err() {
        return u64::from(REG_EINVAL);
    }
    if cb_ptr != 0 && ops.copy_to_user(cb_ptr, &(vlen as u32).to_le_bytes()).is_err() {
        return u64::from(REG_EINVAL);
    }
    if data_ptr == 0 {
        return u64::from(ERROR_SUCCESS);
    }
    if caller_cap < vlen {
        return u64::from(ERROR_MORE_DATA);
    }
    if vlen > 0 && ops.copy_to_user(data_ptr, &val_buf[..vlen]).is_err() {
        return u64::from(REG_EINVAL);
    }
    u64::from(ERROR_SUCCESS)
}

fn adv_reg_delete_value_w(ops: &dyn SyscallHost, hkey: u64, val_name_ptr: u64) -> u64 {
    use crate::registry::{ERROR_INVALID_PARAMETER as REG_EINVAL, ERROR_SUCCESS};
    let mut name_buf = [0u8; 256];
    let val_name = if val_name_ptr != 0 {
        let Some(nlen) = read_user_wstr_utf8(ops, val_name_ptr, &mut name_buf, true) else {
            return u64::from(REG_EINVAL);
        };
        let Ok(s) = core::str::from_utf8(&name_buf[..nlen]) else {
            return u64::from(REG_EINVAL);
        };
        s
    } else {
        ""
    };
    match ops.reg_delete_value(hkey, None, val_name) {
        Ok(()) => u64::from(ERROR_SUCCESS),
        Err(status) => u64::from(status),
    }
}

fn k32_create_process_a(
    ops: &dyn SyscallHost,
    app_ptr: u64,
    cmdline_ptr: u64,
    user_rsp: u64,
) -> u64 {
    let Ok(cwd_override_ptr) = read_user_u64(ops, user_rsp.wrapping_add(0x40)) else {
        return 0;
    };
    let Ok(proc_info_ptr) = read_user_u64(ops, user_rsp.wrapping_add(0x50)) else {
        return 0;
    };
    if proc_info_ptr == 0 || (app_ptr == 0 && cmdline_ptr == 0) {
        return 0;
    }

    let mut cmd_buf = [0u8; 256];
    let cmd_len = if cmdline_ptr != 0 {
        read_user_cstr_256(ops, cmdline_ptr, &mut cmd_buf).unwrap_or(0)
    } else {
        0
    };

    let mut arg_ranges: [(usize, usize); 8] = [(0, 0); 8];
    let mut argc = 0usize;
    let mut i = 0usize;
    while i < cmd_len && argc < 8 {
        while i < cmd_len && (cmd_buf[i] == b' ' || cmd_buf[i] == b'\t') {
            i += 1;
        }
        if i >= cmd_len {
            break;
        }
        if cmd_buf[i] == b'"' {
            i += 1;
            let start = i;
            while i < cmd_len && cmd_buf[i] != b'"' {
                i += 1;
            }
            arg_ranges[argc] = (start, i);
            argc += 1;
            if i < cmd_len {
                i += 1;
            }
        } else {
            let start = i;
            while i < cmd_len && cmd_buf[i] != b' ' && cmd_buf[i] != b'\t' {
                i += 1;
            }
            arg_ranges[argc] = (start, i);
            argc += 1;
        }
    }

    let mut app_raw = [0u8; 256];
    let app_str = if app_ptr != 0 {
        let Some(alen) = read_user_cstr_256(ops, app_ptr, &mut app_raw) else {
            return 0;
        };
        let Ok(s) = core::str::from_utf8(&app_raw[..alen]) else {
            return 0;
        };
        s
    } else if argc > 0 {
        let (s0, e0) = arg_ranges[0];
        let Ok(s) = core::str::from_utf8(&cmd_buf[s0..e0]) else {
            return 0;
        };
        s
    } else {
        return 0;
    };

    let mut cwd_buf = [0u8; 256];
    let cwd_opt = ops
        .get_cwd(&mut cwd_buf)
        .ok()
        .and_then(|n| core::str::from_utf8(&cwd_buf[..n]).ok());

    let mut exe_vfs_buf = [0u8; 264];
    let Ok(exe_vfs) = translate_win_path(app_str, cwd_opt, &mut exe_vfs_buf) else {
        return 0;
    };

    let mut exe_ext_buf = [0u8; 264];
    let final_exe = if ops.stat_path(exe_vfs).is_some() {
        exe_vfs
    } else if !exe_vfs.contains('.')
        && let Ok(with_exe) = copy_parts(&[exe_vfs, ".exe"], &mut exe_ext_buf)
        && ops.stat_path(with_exe).is_some()
    {
        with_exe
    } else {
        exe_vfs
    };

    let mut child_cwd_raw = [0u8; 256];
    let mut child_cwd_vfs_buf = [0u8; 264];
    let child_cwd_opt = if cwd_override_ptr != 0 {
        let Some(clen) = read_user_cstr_256(ops, cwd_override_ptr, &mut child_cwd_raw) else {
            return 0;
        };
        let Ok(cstr) = core::str::from_utf8(&child_cwd_raw[..clen]) else {
            return 0;
        };
        let Ok(cvfs) = translate_win_path(cstr, cwd_opt, &mut child_cwd_vfs_buf) else {
            return 0;
        };
        Some(cvfs)
    } else {
        None
    };

    let mut argv_strs: [&str; 8] = [""; 8];
    if argc == 0 {
        argv_strs[0] = final_exe;
        argc = 1;
    } else {
        argv_strs[0] = final_exe;
        for k in 1..argc {
            let (st, en) = arg_ranges[k];
            let Ok(as_str) = core::str::from_utf8(&cmd_buf[st..en]) else {
                return 0;
            };
            argv_strs[k] = as_str;
        }
    }

    let Ok((child_pid, proc_kh)) = ops.spawn_process(final_exe, &argv_strs[..argc], child_cwd_opt)
    else {
        return 0;
    };
    let thread_kh = ops.dup_handle(proc_kh).unwrap_or(proc_kh);
    let pi = ProcessInformation64 {
        h_process: u64::from(proc_kh) << 2,
        h_thread: u64::from(thread_kh) << 2,
        dw_process_id: child_pid as u32,
        dw_thread_id: child_pid as u32,
    };
    // SAFETY: `ProcessInformation64` is `#[repr(C)]` (24 bytes) with all fields initialized.
    let pi_raw = unsafe {
        core::slice::from_raw_parts(
            (&pi as *const ProcessInformation64) as *const u8,
            size_of::<ProcessInformation64>(),
        )
    };
    if ops.copy_to_user(proc_info_ptr, pi_raw).is_err() {
        let _ = ops.close_handle(proc_kh);
        if thread_kh != proc_kh {
            let _ = ops.close_handle(thread_kh);
        }
        return 0;
    }
    1
}

fn k32_move_file_a(ops: &dyn SyscallHost, old_ptr: u64, new_ptr: u64) -> u64 {
    let mut old_raw = [0u8; 256];
    let mut new_raw = [0u8; 256];
    let Some(old_len) = read_user_cstr_256(ops, old_ptr, &mut old_raw) else {
        return 0;
    };
    let Some(new_len) = read_user_cstr_256(ops, new_ptr, &mut new_raw) else {
        return 0;
    };
    let (Ok(old_str), Ok(new_str)) = (
        core::str::from_utf8(&old_raw[..old_len]),
        core::str::from_utf8(&new_raw[..new_len]),
    ) else {
        return 0;
    };
    let mut cwd_buf = [0u8; 256];
    let cwd_opt = ops
        .get_cwd(&mut cwd_buf)
        .ok()
        .and_then(|n| core::str::from_utf8(&cwd_buf[..n]).ok());
    let mut old_vfs_buf = [0u8; 264];
    let mut new_vfs_buf = [0u8; 264];
    let (Ok(old_vfs), Ok(new_vfs)) = (
        translate_win_path(old_str, cwd_opt, &mut old_vfs_buf),
        translate_win_path(new_str, cwd_opt, &mut new_vfs_buf),
    ) else {
        return 0;
    };
    if ops.rename_path(old_vfs, new_vfs, false).is_ok() {
        1
    } else {
        0
    }
}

fn k32_set_file_pointer(
    ops: &dyn SyscallHost,
    handle: u64,
    dist_low_raw: u64,
    dist_high_ptr: u64,
    method_raw: u64,
) -> u64 {
    let Ok(kh) = translate_win_handle(handle) else {
        return INVALID_SET_FILE_POINTER;
    };
    let distance: i64 = if dist_high_ptr == 0 {
        i64::from(dist_low_raw as u32 as i32)
    } else {
        let mut hi_bytes = [0u8; 4];
        if ops.copy_from_user(&mut hi_bytes, dist_high_ptr).is_err() {
            return INVALID_SET_FILE_POINTER;
        }
        let hi = i64::from(i32::from_le_bytes(hi_bytes));
        let lo = i64::from(dist_low_raw as u32);
        (hi << 32) | lo
    };

    let whence = match method_raw as u32 {
        0 => {
            let Ok(pos) = u64::try_from(distance) else {
                return INVALID_SET_FILE_POINTER;
            };
            SeekWhence::Start(pos)
        }
        1 => SeekWhence::Current(distance),
        2 => SeekWhence::End(distance),
        _ => return INVALID_SET_FILE_POINTER,
    };

    let Ok(new_pos) = ops.seek_handle(kh, whence) else {
        return INVALID_SET_FILE_POINTER;
    };
    if dist_high_ptr != 0 {
        let new_hi = ((new_pos >> 32) as u32).to_le_bytes();
        if ops.copy_to_user(dist_high_ptr, &new_hi).is_err() {
            return INVALID_SET_FILE_POINTER;
        }
    }
    new_pos & 0xFFFF_FFFF
}

fn k32_set_end_of_file(ops: &dyn SyscallHost, handle: u64) -> u64 {
    let Ok(kh) = translate_win_handle(handle) else {
        return 0;
    };
    let Ok(cur_pos) = ops.seek_handle(kh, SeekWhence::Current(0)) else {
        return 0;
    };
    if ops.truncate_handle(kh, cur_pos).is_ok() {
        1
    } else {
        0
    }
}

/// 64-bit return dispatcher: Winsock calls return `SOCKET`/`int` values, every
/// other service returns an `NTSTATUS` zero-extended.
fn k32_get_exit_code_process(ops: &dyn SyscallHost, hproc_raw: u64, out_ptr: u64) -> u64 {
    const STILL_ACTIVE: u32 = 259;
    if out_ptr == 0 {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    let Ok(kh) = translate_win_handle(hproc_raw) else {
        set_teb_last_error(ops, ERROR_INVALID_HANDLE);
        return 0;
    };
    let code = match ops.get_process_exit_code(kh) {
        Ok(Some(c)) => c,
        Ok(None) => STILL_ACTIVE,
        Err(_) => {
            set_teb_last_error(ops, ERROR_INVALID_HANDLE);
            return 0;
        }
    };
    if ops.copy_to_user(out_ptr, &code.to_le_bytes()).is_err() {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    1
}

pub fn dispatch64(
    ops: &dyn SyscallHost,
    ssn: u64,
    r10: u64,
    rdx: u64,
    r8: u64,
    r9: u64,
    user_rsp: u64,
) -> u64 {
    match ssn {
        SSN_WS_STARTUP | SSN_WS_CLEANUP => 0,
        SSN_WS_SOCKET => ws_socket(ops, r10, rdx, r8),
        SSN_WS_BIND => ws_bind(ops, r10, rdx, r8),
        SSN_WS_SENDTO => ws_sendto(ops, r10, rdx, r8, user_rsp),
        SSN_WS_RECVFROM => ws_recvfrom(ops, r10, rdx, r8, user_rsp),
        SSN_WS_CLOSESOCKET => {
            if nt_close(ops, r10) == STATUS_SUCCESS {
                0
            } else {
                SOCKET_ERROR
            }
        }
        SSN_WS_CONNECT => ws_connect(ops, r10, rdx, r8),
        SSN_WS_SEND => ws_send(ops, r10, rdx, r8),
        SSN_WS_RECV => ws_recv(ops, r10, rdx, r8),
        SSN_WS_LISTEN => ws_listen(ops, r10, rdx),
        SSN_WS_ACCEPT => ws_accept(ops, r10, rdx, r8),
        SSN_WS_SELECT => ws_select(ops, rdx, r8, r9, user_rsp),
        SSN_K32_HEAP_ALLOC => k32_heap_alloc(ops, r10, rdx, r8),
        SSN_K32_HEAP_FREE => k32_heap_free(ops, r10, rdx, r8),
        SSN_K32_SLEEP => {
            ops.sleep_ns((r10 as u32 as u64).saturating_mul(1_000_000));
            0
        }
        SSN_K32_GET_TICK_COUNT64 => ops.monotonic_ms(),
        SSN_K32_CREATE_FILE_A => k32_create_file_a(ops, r10, rdx, user_rsp),
        SSN_K32_READ_FILE => k32_read_file(ops, r10, rdx, r8, r9),
        SSN_K32_GET_CURRENT_DIRECTORY_A => k32_get_current_directory_a(ops, r10, rdx),
        SSN_K32_SET_CURRENT_DIRECTORY_A => k32_set_current_directory_a(ops, r10),
        SSN_K32_CREATE_DIRECTORY_A => k32_create_directory_a(ops, r10),
        SSN_K32_MOVE_FILE_A => k32_move_file_a(ops, r10, rdx),
        SSN_K32_SET_FILE_POINTER => k32_set_file_pointer(ops, r10, rdx, r8, r9),
        SSN_K32_SET_END_OF_FILE => k32_set_end_of_file(ops, r10),
        SSN_K32_DELETE_FILE_A => k32_delete_file_a(ops, r10),
        SSN_K32_GET_ENV_VAR_A => k32_get_environment_variable_a(ops, r10, rdx, r8),
        SSN_K32_GET_FILE_ATTR_A => k32_get_file_attributes_a(ops, r10),
        SSN_K32_REMOVE_DIR_A => k32_remove_directory_a(ops, r10),
        SSN_K32_FIND_FIRST_FILE_A => k32_find_first_file_a(ops, r10, rdx),
        SSN_K32_FIND_NEXT_FILE_A => k32_find_next_file_a(ops, r10, rdx),
        SSN_K32_FIND_CLOSE => k32_find_close(ops, r10),
        SSN_K32_WAIT_FOR_SINGLE_OBJECT => k32_wait_for_single_object(ops, r10, rdx),
        SSN_K32_CREATE_PROCESS_A => k32_create_process_a(ops, r10, rdx, user_rsp),
        SSN_K32_CREATE_PIPE => k32_create_pipe(ops, r10, rdx, r9),
        SSN_K32_CREATE_EVENT_A => k32_create_event_a(ops, rdx, r8, r9),
        SSN_K32_SET_EVENT => k32_set_or_reset_event(ops, r10, true),
        SSN_K32_RESET_EVENT => k32_set_or_reset_event(ops, r10, false),
        SSN_K32_CREATE_THREAD => k32_create_thread(ops, rdx, r8, r9, user_rsp),
        SSN_K32_EXIT_THREAD => ops.exit_thread(r10 as u32 as i32),
        SSN_K32_CREATE_FILE_MAPPING_A => k32_create_file_mapping_a(ops, r10, r8, r9, user_rsp),
        SSN_K32_MAP_VIEW_OF_FILE => k32_map_view_of_file(ops, r10, rdx, r8, r9, user_rsp),
        SSN_K32_FLUSH_VIEW_OF_FILE => k32_flush_view_of_file(ops, r10, rdx),
        SSN_K32_UNMAP_VIEW_OF_FILE => k32_unmap_view_of_file(ops, r10),
        SSN_ADV_REG_CREATE_KEY_EX_A => adv_reg_create_key_ex_a(ops, r10, rdx, user_rsp),
        SSN_ADV_REG_OPEN_KEY_EX_A => adv_reg_open_key_ex_a(ops, r10, rdx, user_rsp),
        SSN_ADV_REG_SET_VALUE_EX_A => adv_reg_set_value_ex_a(ops, r10, rdx, r9, user_rsp),
        SSN_ADV_REG_QUERY_VALUE_EX_A => adv_reg_query_value_ex_a(ops, r10, rdx, r9, user_rsp),
        SSN_ADV_REG_DELETE_VALUE_A => adv_reg_delete_value_a(ops, r10, rdx),
        SSN_ADV_REG_CLOSE_KEY => adv_reg_close_key(ops, r10),
        SSN_K32_VIRTUAL_PROTECT => k32_virtual_protect(ops, r10, rdx, r8, r9),
        SSN_K32_VIRTUAL_QUERY => k32_virtual_query(ops, r10, rdx, r8),
        SSN_K32_GET_MODULE_HANDLE_A => k32_get_module_handle_a(ops, r10),
        SSN_K32_LOAD_LIBRARY_A => k32_load_library_a(ops, r10),
        SSN_K32_GET_PROC_ADDRESS => k32_get_proc_address(ops, r10, rdx),
        SSN_K32_GET_EXIT_CODE_PROCESS => k32_get_exit_code_process(ops, r10, rdx),
        SSN_K32_MULTI_BYTE_TO_WIDE_CHAR => {
            k32_multi_byte_to_wide_char(ops, r10, rdx, r8, r9, user_rsp)
        }
        SSN_K32_WIDE_CHAR_TO_MULTI_BYTE => {
            k32_wide_char_to_multi_byte(ops, r10, rdx, r8, r9, user_rsp)
        }
        SSN_K32_CREATE_FILE_W => k32_create_file_w(ops, r10, rdx, user_rsp),
        SSN_K32_DELETE_FILE_W => k32_delete_file_w(ops, r10),
        SSN_K32_CREATE_DIRECTORY_W => k32_create_directory_w(ops, r10),
        SSN_K32_REMOVE_DIR_W => k32_remove_directory_w(ops, r10),
        SSN_K32_GET_FILE_ATTR_W => k32_get_file_attributes_w(ops, r10),
        SSN_K32_GET_CURRENT_DIRECTORY_W => k32_get_current_directory_w(ops, r10, rdx),
        SSN_K32_SET_CURRENT_DIRECTORY_W => k32_set_current_directory_w(ops, r10),
        SSN_K32_GET_ENV_VAR_W => k32_get_environment_variable_w(ops, r10, rdx, r8),
        SSN_K32_GET_MODULE_HANDLE_W => k32_get_module_handle_w(ops, r10),
        SSN_K32_LOAD_LIBRARY_W => k32_load_library_w(ops, r10),
        SSN_K32_GET_MODULE_FILE_NAME_A => k32_get_module_file_name_a(ops, r10, rdx, r8),
        SSN_K32_GET_MODULE_FILE_NAME_W => k32_get_module_file_name_w(ops, r10, rdx, r8),
        SSN_K32_GET_CONSOLE_MODE => k32_get_console_mode(ops, r10, rdx),
        SSN_K32_SET_CONSOLE_MODE => k32_set_console_mode(ops, r10, rdx),
        SSN_K32_WRITE_CONSOLE_A => k32_write_console_a(ops, r10, rdx, r8, r9),
        SSN_K32_WRITE_CONSOLE_W => k32_write_console_w(ops, r10, rdx, r8, r9),
        SSN_K32_READ_CONSOLE_A => k32_read_console_a(ops, r10, rdx, r8, r9),
        SSN_K32_READ_CONSOLE_W => k32_read_console_w(ops, r10, rdx, r8, r9),
        SSN_K32_GET_CONSOLE_SCREEN_BUFFER_INFO => {
            k32_get_console_screen_buffer_info(ops, r10, rdx)
        }
        SSN_ADV_REG_CREATE_KEY_EX_W => adv_reg_create_key_ex_w(ops, r10, rdx, user_rsp),
        SSN_ADV_REG_OPEN_KEY_EX_W => adv_reg_open_key_ex_w(ops, r10, rdx, user_rsp),
        SSN_ADV_REG_SET_VALUE_EX_W => adv_reg_set_value_ex_w(ops, r10, rdx, r9, user_rsp),
        SSN_ADV_REG_QUERY_VALUE_EX_W => adv_reg_query_value_ex_w(ops, r10, rdx, r9, user_rsp),
        SSN_ADV_REG_DELETE_VALUE_W => adv_reg_delete_value_w(ops, r10, rdx),
        SSN_U32_REGISTER_CLASS_EX_A => crate::window::u32_register_class_ex_a(ops, r10),
        SSN_U32_CREATE_WINDOW_EX_A => {
            crate::window::u32_create_window_ex_a(ops, r10, rdx, r8, r9, user_rsp)
        }
        SSN_U32_SHOW_WINDOW => crate::window::u32_show_window(ops, r10, rdx),
        SSN_U32_UPDATE_WINDOW => crate::window::u32_update_window(ops, r10),
        SSN_U32_DESTROY_WINDOW => crate::window::u32_destroy_window(ops, r10),
        SSN_U32_GET_MESSAGE_A => crate::window::u32_get_message_a(ops, r10, rdx, r8, r9),
        SSN_U32_PEEK_MESSAGE_A => {
            crate::window::u32_peek_message_a(ops, r10, rdx, r8, r9, user_rsp)
        }
        SSN_U32_TRANSLATE_MESSAGE => crate::window::u32_translate_message(ops, r10),
        SSN_U32_POST_MESSAGE_A => crate::window::u32_post_message_a(ops, r10, rdx, r8, r9),
        SSN_U32_GET_WNDPROC => crate::window::u32_get_wndproc(ops, r10),
        SSN_U32_POST_QUIT_MESSAGE => crate::window::u32_post_quit_message(ops, r10),
        SSN_U32_DEF_WINDOW_PROC_A => crate::window::u32_def_window_proc_a(ops, r10, rdx, r8, r9),
        SSN_U32_BEGIN_PAINT => crate::window::u32_begin_paint(ops, r10, rdx),
        SSN_U32_END_PAINT => crate::window::u32_end_paint(ops, r10, rdx),
        SSN_U32_INVALIDATE_RECT => crate::window::u32_invalidate_rect(ops, r10, rdx, r8),
        SSN_U32_GET_CLIENT_RECT => crate::window::u32_get_client_rect(ops, r10, rdx),
        SSN_U32_GET_CURSOR_POS => crate::window::u32_get_cursor_pos(ops, r10),
        SSN_U32_GET_DC => crate::window::u32_get_dc(ops, r10),
        SSN_GDI_CREATE_PEN => crate::window::gdi_create_pen(r10, rdx, r8),
        SSN_GDI_SELECT_OBJECT => crate::window::gdi_select_object(ops, r10, rdx),
        SSN_GDI_GET_STOCK_OBJECT => crate::window::gdi_get_stock_object(r10),
        SSN_GDI_MOVE_TO_EX => crate::window::gdi_move_to_ex(ops, r10, rdx, r8, r9),
        SSN_GDI_LINE_TO => crate::window::gdi_line_to(ops, r10, rdx, r8),
        SSN_GDI_RECTANGLE => crate::window::gdi_rectangle(ops, r10, rdx, r8, r9, user_rsp),
        SSN_GDI_SET_PIXEL => crate::window::gdi_set_pixel(ops, r10, rdx, r8, r9),
        SSN_GDI_CREATE_COMPATIBLE_DC => crate::window::gdi_create_compatible_dc(ops, r10),
        SSN_GDI_DELETE_DC => crate::window::gdi_delete_dc(ops, r10),
        SSN_GDI_CREATE_DIB_SECTION => crate::window::gdi_create_dib_section(ops, r10, rdx, r8, r9),
        SSN_GDI_BIT_BLT => crate::window::gdi_bit_blt(ops, r10, rdx, r8, r9, user_rsp),
        SSN_U32_DRAW_TEXT_A => crate::window::u32_draw_text_a(ops, r10, rdx, r8, r9, user_rsp),
        SSN_K32_INIT_SRW_LOCK => k32_init_srw_lock(ops, r10),
        SSN_K32_ACQUIRE_SRW_EXCL => k32_acquire_srw_excl(ops, r10),
        SSN_K32_RELEASE_SRW_EXCL => k32_release_srw_excl(ops, r10),
        SSN_K32_ACQUIRE_SRW_SHARED => k32_acquire_srw_shared(ops, r10),
        SSN_K32_RELEASE_SRW_SHARED => k32_release_srw_shared(ops, r10),
        SSN_K32_TRY_ACQUIRE_SRW_EXCL => k32_try_acquire_srw_excl(ops, r10),
        SSN_K32_INIT_CV => k32_init_cv(ops, r10),
        SSN_K32_SLEEP_CV_SRW => k32_sleep_cv_srw(ops, r10, rdx, r8, r9),
        SSN_K32_WAKE_CV => k32_wake_cv(ops, r10, false),
        SSN_K32_WAKE_ALL_CV => k32_wake_cv(ops, r10, true),
        SSN_K32_WAIT_FOR_MULTIPLE_OBJECTS => k32_wait_for_multiple_objects(ops, r10, rdx, r8, r9),
        SSN_K32_TERMINATE_PROCESS => k32_terminate_process(ops, r10, rdx),
        SSN_K32_CREATE_PROCESS_W => k32_create_process_w(ops, r10, rdx, user_rsp),
        SSN_K32_GET_COMMAND_LINE_A => k32_get_command_line_a(ops),
        SSN_K32_SET_FILE_POINTER_EX => k32_set_file_pointer_ex(ops, r10, rdx, r8, r9),
        SSN_K32_GET_FILE_SIZE_EX => k32_get_file_size_ex(ops, r10, rdx),
        SSN_K32_GET_FULL_PATH_NAME_A => k32_get_full_path_name_a(ops, r10, rdx, r8, r9),
        SSN_K32_GET_FULL_PATH_NAME_W => k32_get_full_path_name_w(ops, r10, rdx, r8, r9),
        SSN_K32_GET_FILE_ATTRIBUTES_EX_A => k32_get_file_attributes_ex_a(ops, r10, rdx, r8),
        SSN_K32_GET_FILE_ATTRIBUTES_EX_W => k32_get_file_attributes_ex_w(ops, r10, rdx, r8),
        SSN_K32_FIND_FIRST_FILE_W => k32_find_first_file_w(ops, r10, rdx),
        SSN_K32_FIND_NEXT_FILE_W => k32_find_next_file_w(ops, r10, rdx),
        SSN_K32_MOVE_FILE_EX_A => k32_move_file_ex_a(ops, r10, rdx),
        SSN_K32_MOVE_FILE_EX_W => k32_move_file_ex_w(ops, r10, rdx),
        SSN_K32_QUERY_PERF_COUNTER => k32_query_perf_counter(ops, r10),
        SSN_K32_QUERY_PERF_FREQ => k32_query_perf_freq(ops, r10),
        SSN_K32_GET_SYSTEM_INFO => k32_get_system_info(ops, r10),
        SSN_K32_DUPLICATE_HANDLE => k32_duplicate_handle(ops, r10, rdx, r8, r9),
        SSN_K32_HEAP_REALLOC => k32_heap_realloc(ops, r10, rdx, r8, r9),
        SSN_K32_SET_CONSOLE_CURSOR_POS => k32_set_console_cursor_position(ops, r10, rdx),
        SSN_K32_SET_CONSOLE_TEXT_ATTR => k32_set_console_text_attribute(ops, r10, rdx),
        SSN_K32_READ_CONSOLE_INPUT_A => k32_read_or_peek_console_input(ops, r10, rdx, r8, r9, false),
        SSN_K32_READ_CONSOLE_INPUT_W => k32_read_or_peek_console_input(ops, r10, rdx, r8, r9, false),
        SSN_K32_PEEK_CONSOLE_INPUT_A => k32_read_or_peek_console_input(ops, r10, rdx, r8, r9, true),
        SSN_K32_PEEK_CONSOLE_INPUT_W => k32_read_or_peek_console_input(ops, r10, rdx, r8, r9, true),
        SSN_K32_GET_NUM_CONSOLE_INPUT_EVENTS => k32_get_num_console_input_events(ops, r10, rdx),
        SSN_K32_WRITE_CONSOLE_OUTPUT_CHAR_A => k32_write_console_output_char_a(ops, r10, rdx, r8, r9, user_rsp),
        SSN_K32_FILL_CONSOLE_OUTPUT_CHAR_A => k32_fill_console_output_char_a(ops, r10, rdx, r8, r9, user_rsp),
        SSN_K32_FILL_CONSOLE_OUTPUT_ATTR => k32_fill_console_output_attr(ops, r10, rdx, r8, r9, user_rsp),
        SSN_K32_SET_CONSOLE_TITLE_A => k32_set_console_title_a(ops, r10),
        SSN_K32_SET_CONSOLE_TITLE_W => k32_set_console_title_w(ops, r10),
        SSN_K32_GET_CONSOLE_CP | SSN_K32_GET_CONSOLE_OUTPUT_CP => 65001,
        SSN_K32_SET_CONSOLE_CTRL_HANDLER | SSN_K32_FLUSH_CONSOLE_INPUT_BUF => 1,
        SSN_K32_GET_CONSOLE_CURSOR_INFO => k32_get_console_cursor_info(ops, r10, rdx),
        SSN_K32_SET_CONSOLE_CURSOR_INFO => k32_set_console_cursor_info(ops, r10, rdx),
        SSN_NT_RTL_STATUS_TO_DOS => rs_nt_status_to_dos(r10),
        SSN_NT_CREATE_NAMED_PIPE_FILE => u64::from(STATUS_NOT_IMPLEMENTED),
        SSN_NT_QUERY_VOL_INFO_FILE => u64::from(STATUS_NOT_IMPLEMENTED),
        SSN_U32_FIND_WINDOW_W | SSN_U32_FIND_WINDOW_EX_W | SSN_U32_GET_SHELL_WINDOW => 0,
        SSN_U32_GET_WIN_THREAD_PID => 0,
        SSN_U32_IS_WIN_VISIBLE => 0,
        SSN_U32_CHANGE_DISP_W => 0,
        SSN_U32_ENUM_DISP_W => 0,
        SSN_K32_WAIT_ON_ADDR => rs_wait_on_address(ops, r10, rdx, r8, r9),
        SSN_K32_WAKE_ADDR_SINGLE | SSN_K32_WAKE_ADDR_ALL => rs_wake_by_address(),
        SSN_K32_ADD_VEH => 1,
        SSN_K32_CANCEL_IO => 1,
        SSN_K32_COMPARE_STR_ORD => rs_compare_string_ordinal(ops, r10, rdx, r8, r9, user_rsp),
        SSN_K32_CREATE_EVENT_W => rs_create_event_or_mutex_w(ops, rdx, r8, r9, false),
        SSN_K32_CREATE_MUTEX_W => rs_create_event_or_mutex_w(ops, 0, rdx, r8, true),
        SSN_K32_CREATE_TH32_SNAP => INVALID_HANDLE_VALUE,
        SSN_K32_CREATE_WAIT_TIMER_EX_W => 0,
        SSN_K32_FIND_FIRST_FILE_EX_W => k32_find_first_file_w(ops, r10, r8),
        SSN_K32_FLS_ALLOC => rs_fls_alloc(ops),
        SSN_K32_FLS_FREE => 1,
        SSN_K32_FLS_SET_VALUE => rs_fls_set_value(ops, r10, rdx),
        SSN_K32_FORMAT_MSG_W => 0,
        SSN_K32_FREE_CONSOLE => 1,
        SSN_K32_GET_ENV_STRINGS_W => rs_get_env_strings_w(ops),
        SSN_K32_FREE_ENV_STRINGS_W => rs_free_env_strings_w(ops, r10),
        SSN_K32_GET_CUR_PROC => NT_CURRENT_PROCESS,
        SSN_K32_GET_CUR_THREAD => NT_CURRENT_THREAD,
        SSN_K32_GET_FILE_INFO_HANDLE => rs_get_file_info_by_handle(ops, r10, rdx),
        SSN_K32_GET_FILE_INFO_HANDLE_EX => rs_get_file_info_by_handle_ex(ops, r10, rdx, r8, r9),
        SSN_K32_GET_LOCAL_TIME => rs_get_local_time(ops, r10),
        SSN_K32_GET_MOD_HANDLE_EX_W => rs_get_module_handle_ex_w(ops, r10, rdx, r8),
        SSN_K32_GET_OVERLAPPED => 0,
        SSN_K32_GET_SYS_DIR_W => rs_write_fixed_dir_w(ops, r10, rdx, "C:\\Windows\\System32"),
        SSN_K32_GET_SYS_TIME_PRECISE => rs_get_sys_time_filetime(ops, r10),
        SSN_K32_GET_USER_UI_LANG => 0x0409,
        SSN_K32_GET_WIN_DIR_W => rs_write_fixed_dir_w(ops, r10, rdx, "C:\\Windows"),
        SSN_K32_IS_THREAD_FIBER => 0,
        SSN_K32_MOD32_FIRST_W | SSN_K32_MOD32_NEXT_W => 0,
        SSN_K32_OPEN_PROC => 0,
        SSN_K32_QUERY_FULL_PROC_IMG_W => rs_query_full_proc_img_w(ops, r8, r9),
        SSN_K32_RAISE_EXCEPTION => {
            ops.exit_process(r10 as i32);
        }
        SSN_K32_READ_FILE_EX | SSN_K32_WRITE_FILE_EX => 0,
        SSN_K32_RTL_CAPTURE_CTX | SSN_K32_RTL_LOOKUP_FN | SSN_K32_RTL_UNWIND_EX | SSN_K32_RTL_VIRT_UNWIND => 0,
        SSN_K32_SET_FILE_INFO_HANDLE | SSN_K32_SET_FILE_TIME => 1,
        SSN_K32_SET_STD_HANDLE => rs_set_std_handle(ops, r10, rdx),
        SSN_K32_SET_THREAD_STACK_GUAR => 1,
        SSN_K32_SET_WAIT_TIMER => 1,
        SSN_K32_SLEEP_EX => {
            ops.sleep_ns((r10 as u32 as u64).saturating_mul(1_000_000));
            0
        }
        SSN_K32_C_SPECIFIC_HANDLER => 1,
        SSN_NT_QUERY_INFO_PROCESS => 0xC000_0002, // STATUS_NOT_IMPLEMENTED
        SSN_NT_RTL_GET_VERSION => rs_rtl_get_version(ops, r10),
        SSN_ADV_ADJUST_TOKEN_PRIV => 1,
        SSN_ADV_CREATE_PROC_AS_USER_W => 0,
        SSN_ADV_CREATE_PROC_TOKEN_W => 0,
        SSN_ADV_DUP_TOKEN_EX => 0,
        SSN_ADV_GET_KERNEL_OBJ_SEC => 0,
        SSN_ADV_GET_TOKEN_INFO => 0,
        SSN_ADV_IMPERSONATE_LOGGED => 1,
        SSN_ADV_LOOKUP_PRIV_VAL_W => 0,
        SSN_ADV_OPEN_PROC_TOKEN => 0,
        SSN_ADV_REG_DEL_KEY_VAL_W => 2, // ERROR_FILE_NOT_FOUND
        SSN_ADV_REG_ENUM_KEY_EX_W => 259, // ERROR_NO_MORE_ITEMS
        SSN_ADV_REG_ENUM_VALUE_W => 259, // ERROR_NO_MORE_ITEMS
        SSN_ADV_REG_GET_VALUE_W => rs_reg_get_value_w(ops, r10, rdx, r8, r9, user_rsp),
        SSN_ADV_REG_NOTIFY_CHANGE => 0,
        SSN_ADV_REG_SET_KEY_VAL_W => 0,
        SSN_ADV_REVERT_TO_SELF => 1,
        SSN_ADV_SET_KERNEL_OBJ_SEC => 1,
        SSN_K32_COPY_FILE_EX_W => 0,
        SSN_K32_GET_FINAL_PATH_BY_H => 0,
        SSN_K32_GET_LOGICAL_DRIVES => (1 << 2) | (1 << 25), // C: and Z:
        SSN_K32_GET_TEMP_PATH_W => rs_write_fixed_dir_w(ops, rdx, r10, "C:\\Temp\\"),
        SSN_K32_QUERY_DOS_DEVICE_W => 0,
        SSN_K32_DEL_PROC_ATTR_LIST => 0,
        SSN_K32_FIND_RESOURCE_W => 0,
        SSN_K32_GET_APP_USER_MODEL_ID => 15703, // APPMODEL_ERROR_NO_APPLICATION
        SSN_K32_INIT_PROC_ATTR_LIST => 1,
        SSN_K32_IS_PROC_IN_JOB => rs_is_proc_in_job(ops, r8),
        SSN_K32_LOAD_LIBRARY_EX_W => k32_load_library_w(ops, r10),
        SSN_K32_LOAD_RESOURCE => 0,
        SSN_K32_LOCK_RESOURCE => 0,
        SSN_K32_OPEN_EVENT_W => {
            set_teb_last_error(ops, 2); // ERROR_FILE_NOT_FOUND
            0
        }
        SSN_K32_OPEN_MUTEX_W => {
            set_teb_last_error(ops, 2); // ERROR_FILE_NOT_FOUND
            0
        }
        SSN_K32_PROC32_FIRST_W => {
            set_teb_last_error(ops, 18); // ERROR_NO_MORE_FILES
            0
        }
        SSN_K32_PROC32_NEXT_W => {
            set_teb_last_error(ops, 18);
            0
        }
        SSN_K32_PROC_ID_TO_SESS_ID => {
            if rdx != 0 {
                let _ = write_user_u32(ops, rdx, 1);
            }
            1
        }
        SSN_K32_QUERY_INFO_JOB_OBJ => 0,
        SSN_K32_READ_PROC_MEM => 0,
        SSN_K32_RELEASE_MUTEX => 1,
        SSN_K32_RESUME_THREAD => 1,
        SSN_K32_SIZEOF_RESOURCE => 0,
        SSN_K32_UPDATE_PROC_ATTR => 1,
        SSN_K32_WTS_ACTIVE_CONSOLE => 1,
        SSN_U32_CHG_WIN_MSG_FILTER_EX => 1,
        SSN_U32_CREATE_WINDOW_EX_W => 0x0001_0001, // synthetic top-level HWND
        SSN_U32_DEF_WINDOW_PROC_W => 0,
        SSN_U32_DISPATCH_MSG_W => 0,
        SSN_U32_ENUM_WINDOWS => 1,
        SSN_U32_GET_ANCESTOR => r10,
        SSN_U32_GET_CLASS_NAME_W => 0,
        SSN_U32_GET_MESSAGE_W => 0, // WM_QUIT -> clean exit of message loops
        SSN_U32_GET_MONITOR_INFO_W => rs_get_monitor_info_w(ops, rdx),
        SSN_U32_GET_SYS_METRICS => rs_get_system_metrics(r10),
        SSN_U32_GET_WINDOW => 0,
        SSN_U32_GET_WINDOW_LONG_W => 0,
        SSN_U32_GET_WINDOW_RECT => rs_get_window_rect(ops, rdx),
        SSN_U32_GET_WIN_TEXT_LEN_W => 0,
        SSN_U32_IS_HUNG_APP_WIN => 0,
        SSN_U32_IS_ICONIC => 0,
        SSN_U32_IS_WINDOW => if r10 != 0 { 1 } else { 0 },
        SSN_U32_IS_ZOOMED => 0,
        SSN_U32_MONITOR_FROM_WIN => 1,
        SSN_U32_REGISTER_CLASS_W => 0xC001,
        SSN_U32_REGISTER_HOTKEY => 1,
        SSN_U32_REGISTER_WIN_MSG_W => 0xC002,
        SSN_U32_SEND_MSG_TIMEOUT_W => 1,
        SSN_U32_SET_TIMER => 1,
        SSN_U32_SET_WIN_EVENT_HOOK => 0,
        SSN_U32_SET_WINDOW_POS => 1,
        SSN_U32_SHOW_WINDOW_ASYNC => 1,
        SSN_U32_SYS_PARAMS_INFO_W => 1,
        SSN_U32_UNHOOK_WIN_EVENT => 1,
        SSN_U32_UNREGISTER_HOTKEY => 1,
        _ => u64::from(dispatch(ops, ssn, r10, rdx, r8, r9, user_rsp)),
    }
}

pub fn dispatch(
    ops: &dyn SyscallHost,
    ssn: u64,
    r10: u64,
    rdx: u64,
    r8: u64,
    r9: u64,
    user_rsp: u64,
) -> u32 {
    match ssn {
        SSN_NT_READ_FILE => nt_read_file(ops, r10, user_rsp),
        SSN_NT_WRITE_FILE => nt_write_file(ops, r10, user_rsp),
        SSN_NT_CLOSE => nt_close(ops, r10),
        SSN_NT_ALLOCATE_VIRTUAL_MEMORY => nt_allocate_virtual_memory(ops, r10, rdx, r9, user_rsp),
        SSN_NT_OPEN_FILE => nt_open_or_create_file(ops, r10, rdx, r8, r9, false),
        SSN_NT_CREATE_FILE => nt_open_or_create_file(ops, r10, rdx, r8, r9, true),
        SSN_WIN32K_FILL_RECT => win32k_fill_rect(ops, r10, rdx, r8),
        SSN_WIN32K_SET_TEXT_COLOR => win32k_set_dc_color(ops, r10, rdx, PEB_GDI_TEXT_COLOR_OFF),
        SSN_WIN32K_SET_BK_COLOR => win32k_set_dc_color(ops, r10, rdx, PEB_GDI_BK_COLOR_OFF),
        SSN_WIN32K_SET_BK_MODE => win32k_set_bk_mode(ops, r10, rdx),
        SSN_WIN32K_TEXT_OUT_A => win32k_text_out_a(ops, r10, rdx, r8, r9, user_rsp),
        SSN_NT_TERMINATE_PROCESS => {
            if r10 != 0 && r10 != NT_CURRENT_PROCESS {
                return STATUS_INVALID_HANDLE;
            }
            ops.exit_process(rdx as i32);
        }
        _ => STATUS_NOT_IMPLEMENTED,
    }
}

// ---------------------------------------------------------------------------
// Phase 2 kernel32.dll APIs (docs/specs/windows-kernel32-phase2.md)
// ---------------------------------------------------------------------------

const MAX_SRW_SLOTS: usize = 32;
const MAX_CV_SLOTS: usize = 32;
const ERROR_TIMEOUT_WIN32: u32 = 1460;
const CONDITION_VARIABLE_LOCKMODE_SHARED: u32 = 1;

#[repr(C)]
#[derive(Clone, Copy)]
struct Win32FileAttributeData {
    dw_file_attributes: u32,
    ft_creation_time: [u32; 2],
    ft_last_access_time: [u32; 2],
    ft_last_write_time: [u32; 2],
    n_file_size_high: u32,
    n_file_size_low: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Win32FindDataW {
    dw_file_attributes: u32,
    ft_creation_time: [u32; 2],
    ft_last_access_time: [u32; 2],
    ft_last_write_time: [u32; 2],
    n_file_size_high: u32,
    n_file_size_low: u32,
    dw_reserved0: u32,
    dw_reserved1: u32,
    c_file_name: [u16; 260],
    c_alternate_file_name: [u16; 14],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct SystemInfo64 {
    w_processor_architecture: u16,
    w_reserved: u16,
    dw_page_size: u32,
    lp_minimum_application_address: u64,
    lp_maximum_application_address: u64,
    dw_active_processor_mask: u64,
    dw_number_of_processors: u32,
    dw_processor_type: u32,
    dw_allocation_granularity: u32,
    w_processor_level: u16,
    w_processor_revision: u16,
}

const _: () = assert!(core::mem::size_of::<Win32FileAttributeData>() == 36);
const _: () = assert!(core::mem::size_of::<Win32FindDataW>() == 592);
const _: () = assert!(core::mem::offset_of!(Win32FindDataW, c_file_name) == 44);
const _: () = assert!(core::mem::size_of::<SystemInfo64>() == 48);
const _: () = assert!(core::mem::offset_of!(SystemInfo64, dw_number_of_processors) == 32);

#[derive(Clone, Copy)]
struct SrwSlot {
    in_use: bool,
    pid: u64,
    ptr: u64,
    state: u64, // 0 = unlocked, 1 = exclusive, (count << 1) = shared readers
}

#[derive(Clone, Copy)]
struct CvSlot {
    in_use: bool,
    pid: u64,
    ptr: u64,
    seq: u64,
    budget: u32,
}

struct SyncTable {
    srw: [SrwSlot; MAX_SRW_SLOTS],
    cv: [CvSlot; MAX_CV_SLOTS],
}

impl SyncTable {
    const fn new() -> Self {
        Self {
            srw: [SrwSlot {
                in_use: false,
                pid: 0,
                ptr: 0,
                state: 0,
            }; MAX_SRW_SLOTS],
            cv: [CvSlot {
                in_use: false,
                pid: 0,
                ptr: 0,
                seq: 0,
                budget: 0,
            }; MAX_CV_SLOTS],
        }
    }
}

static SYNC_LOCK: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
static mut SYNC_TBL: SyncTable = SyncTable::new();

fn with_sync_tbl<R>(f: impl FnOnce(&mut SyncTable) -> R) -> R {
    while SYNC_LOCK
        .compare_exchange_weak(
            false,
            true,
            core::sync::atomic::Ordering::Acquire,
            core::sync::atomic::Ordering::Relaxed,
        )
        .is_err()
    {
        core::hint::spin_loop();
    }
    // SAFETY: Guarded by `SYNC_LOCK` spinlock.
    let res = unsafe { f(&mut *core::ptr::addr_of_mut!(SYNC_TBL)) };
    SYNC_LOCK.store(false, core::sync::atomic::Ordering::Release);
    res
}

fn ensure_srw(tbl: &mut SyncTable, pid: u64, ptr: u64) -> Option<usize> {
    if let Some(i) = tbl.srw.iter().position(|s| s.in_use && s.pid == pid && s.ptr == ptr) {
        return Some(i);
    }
    let i = tbl.srw.iter().position(|s| !s.in_use)?;
    tbl.srw[i] = SrwSlot {
        in_use: true,
        pid,
        ptr,
        state: 0,
    };
    Some(i)
}

fn ensure_cv(tbl: &mut SyncTable, pid: u64, ptr: u64) -> Option<usize> {
    if let Some(i) = tbl.cv.iter().position(|s| s.in_use && s.pid == pid && s.ptr == ptr) {
        return Some(i);
    }
    let i = tbl.cv.iter().position(|s| !s.in_use)?;
    tbl.cv[i] = CvSlot {
        in_use: true,
        pid,
        ptr,
        seq: 0,
        budget: 0,
    };
    Some(i)
}

fn k32_init_srw_lock(ops: &dyn SyscallHost, lock_ptr: u64) -> u64 {
    if lock_ptr == 0 {
        return 0;
    }
    let _ = write_user_u64(ops, lock_ptr, 0);
    let pid = ops.current_pid();
    with_sync_tbl(|tbl| {
        if let Some(i) = ensure_srw(tbl, pid, lock_ptr) {
            tbl.srw[i].state = 0;
        }
    });
    0
}

fn k32_try_acquire_srw_excl(ops: &dyn SyscallHost, lock_ptr: u64) -> u64 {
    if lock_ptr == 0 {
        return 0;
    }
    let pid = ops.current_pid();
    let got = with_sync_tbl(|tbl| {
        let Some(i) = ensure_srw(tbl, pid, lock_ptr) else {
            return false;
        };
        if tbl.srw[i].state == 0 {
            tbl.srw[i].state = 1;
            true
        } else {
            false
        }
    });
    if got { 1 } else { 0 }
}

fn k32_acquire_srw_excl(ops: &dyn SyscallHost, lock_ptr: u64) -> u64 {
    while k32_try_acquire_srw_excl(ops, lock_ptr) == 0 {
        ops.sleep_ns(1_000_000);
    }
    0
}

fn k32_release_srw_excl(ops: &dyn SyscallHost, lock_ptr: u64) -> u64 {
    if lock_ptr == 0 {
        return 0;
    }
    let pid = ops.current_pid();
    with_sync_tbl(|tbl| {
        if let Some(i) = tbl.srw.iter().position(|s| s.in_use && s.pid == pid && s.ptr == lock_ptr) {
            tbl.srw[i].state = 0;
        }
    });
    0
}

fn k32_acquire_srw_shared(ops: &dyn SyscallHost, lock_ptr: u64) -> u64 {
    if lock_ptr == 0 {
        return 0;
    }
    let pid = ops.current_pid();
    loop {
        let got = with_sync_tbl(|tbl| {
            let Some(i) = ensure_srw(tbl, pid, lock_ptr) else {
                return false;
            };
            if tbl.srw[i].state != 1 {
                tbl.srw[i].state = tbl.srw[i].state.saturating_add(2);
                true
            } else {
                false
            }
        });
        if got {
            return 0;
        }
        ops.sleep_ns(1_000_000);
    }
}

fn k32_release_srw_shared(ops: &dyn SyscallHost, lock_ptr: u64) -> u64 {
    if lock_ptr == 0 {
        return 0;
    }
    let pid = ops.current_pid();
    with_sync_tbl(|tbl| {
        if let Some(i) = tbl.srw.iter().position(|s| s.in_use && s.pid == pid && s.ptr == lock_ptr) {
            if tbl.srw[i].state >= 2 {
                tbl.srw[i].state -= 2;
            }
        }
    });
    0
}

fn k32_init_cv(ops: &dyn SyscallHost, cv_ptr: u64) -> u64 {
    if cv_ptr == 0 {
        return 0;
    }
    let _ = write_user_u64(ops, cv_ptr, 0);
    let pid = ops.current_pid();
    with_sync_tbl(|tbl| {
        if let Some(i) = ensure_cv(tbl, pid, cv_ptr) {
            tbl.cv[i].seq = 0;
            tbl.cv[i].budget = 0;
        }
    });
    0
}

fn k32_wake_cv(ops: &dyn SyscallHost, cv_ptr: u64, wake_all: bool) -> u64 {
    if cv_ptr == 0 {
        return 0;
    }
    let pid = ops.current_pid();
    with_sync_tbl(|tbl| {
        if let Some(i) = ensure_cv(tbl, pid, cv_ptr) {
            tbl.cv[i].seq = tbl.cv[i].seq.wrapping_add(1);
            tbl.cv[i].budget = if wake_all {
                u32::MAX
            } else {
                tbl.cv[i].budget.saturating_add(1)
            };
        }
    });
    0
}

fn k32_sleep_cv_srw(
    ops: &dyn SyscallHost,
    cv_ptr: u64,
    srw_ptr: u64,
    ms_raw: u64,
    flags_raw: u64,
) -> u64 {
    if cv_ptr == 0 || srw_ptr == 0 {
        return 0;
    }
    let pid = ops.current_pid();
    let shared = ((flags_raw as u32) & CONDITION_VARIABLE_LOCKMODE_SHARED) != 0;
    let start_gen = with_sync_tbl(|tbl| {
        ensure_cv(tbl, pid, cv_ptr).map(|i| tbl.cv[i].seq).unwrap_or(0)
    });
    if shared {
        k32_release_srw_shared(ops, srw_ptr);
    } else {
        k32_release_srw_excl(ops, srw_ptr);
    }

    let ms = ms_raw as u32;
    let deadline = if ms == WIN_INFINITE {
        None
    } else {
        Some(ops.monotonic_ms().saturating_add(u64::from(ms)))
    };

    let mut woken = false;
    loop {
        let hit = with_sync_tbl(|tbl| {
            let Some(i) = tbl.cv.iter().position(|s| s.in_use && s.pid == pid && s.ptr == cv_ptr)
            else {
                return false;
            };
            if tbl.cv[i].seq != start_gen && tbl.cv[i].budget > 0 {
                if tbl.cv[i].budget != u32::MAX {
                    tbl.cv[i].budget -= 1;
                }
                true
            } else {
                false
            }
        });
        if hit {
            woken = true;
            break;
        }
        if let Some(d) = deadline {
            if ops.monotonic_ms() >= d {
                break;
            }
        }
        ops.sleep_ns(1_000_000);
    }

    if shared {
        k32_acquire_srw_shared(ops, srw_ptr);
    } else {
        k32_acquire_srw_excl(ops, srw_ptr);
    }

    if woken {
        1
    } else {
        set_teb_last_error(ops, ERROR_TIMEOUT_WIN32);
        0
    }
}

fn k32_wait_for_multiple_objects(
    ops: &dyn SyscallHost,
    count_raw: u64,
    handles_ptr: u64,
    wait_all_raw: u64,
    ms_raw: u64,
) -> u64 {
    let count = (count_raw as usize).min(64);
    if count == 0 || handles_ptr == 0 {
        return WAIT_FAILED;
    }
    let mut khs = [0u32; 64];
    for i in 0..count {
        let Ok(h) = read_user_u64(ops, handles_ptr.wrapping_add((i as u64) * 8)) else {
            return WAIT_FAILED;
        };
        let Ok(kh) = translate_win_handle(h) else {
            return WAIT_FAILED;
        };
        khs[i] = kh;
    }
    let wait_all = (wait_all_raw as u32) != 0;
    let ms = ms_raw as u32;
    let deadline = if ms == WIN_INFINITE {
        None
    } else {
        Some(ops.monotonic_ms().saturating_add(u64::from(ms)))
    };

    loop {
        if wait_all {
            let mut all_ready = true;
            for i in 0..count {
                if ops.wait_handle(khs[i], Some(0)).is_err() {
                    all_ready = false;
                    break;
                }
            }
            if all_ready {
                return WAIT_OBJECT_0;
            }
        } else {
            for i in 0..count {
                if ops.wait_handle(khs[i], Some(0)).is_ok() {
                    return WAIT_OBJECT_0 + (i as u64);
                }
            }
        }
        if let Some(d) = deadline {
            if ops.monotonic_ms() >= d {
                return WAIT_TIMEOUT;
            }
        }
        ops.sleep_ns(1_000_000);
    }
}

fn k32_terminate_process(ops: &dyn SyscallHost, handle: u64, exit_code: u64) -> u64 {
    if handle == NT_CURRENT_PROCESS || handle == 0 {
        ops.exit_process(exit_code as i32);
    }
    1
}

fn k32_create_process_w(
    ops: &dyn SyscallHost,
    app_wptr: u64,
    cmd_wptr: u64,
    user_rsp: u64,
) -> u64 {
    let mut app_u8 = [0u8; 260];
    let mut cmd_u8 = [0u8; 260];
    let app_a = if app_wptr != 0 {
        let Some(n) = read_user_wstr_utf8(ops, app_wptr, &mut app_u8[..259], false) else {
            return 0;
        };
        app_u8[n] = 0;
        let Ok(va) = ops.reserve_memory(
            None,
            PAGE_SIZE,
            MapPerms {
                read: true,
                write: true,
                exec: false,
            },
        ) else {
            return 0;
        };
        if ops.commit_memory(va, PAGE_SIZE).is_err() {
            let _ = ops.free_memory(va, PAGE_SIZE);
            return 0;
        }
        let _ = ops.copy_to_user(va, &app_u8[..n + 1]);
        va
    } else {
        0
    };
    let cmd_a = if cmd_wptr != 0 {
        let Some(n) = read_user_wstr_utf8(ops, cmd_wptr, &mut cmd_u8[..259], true) else {
            if app_a != 0 {
                let _ = ops.free_memory(app_a, PAGE_SIZE);
            }
            return 0;
        };
        cmd_u8[n] = 0;
        let Ok(va) = ops.reserve_memory(
            None,
            PAGE_SIZE,
            MapPerms {
                read: true,
                write: true,
                exec: false,
            },
        ) else {
            if app_a != 0 {
                let _ = ops.free_memory(app_a, PAGE_SIZE);
            }
            return 0;
        };
        if ops.commit_memory(va, PAGE_SIZE).is_err() {
            let _ = ops.free_memory(va, PAGE_SIZE);
            if app_a != 0 {
                let _ = ops.free_memory(app_a, PAGE_SIZE);
            }
            return 0;
        }
        let _ = ops.copy_to_user(va, &cmd_u8[..n + 1]);
        va
    } else {
        0
    };
    let rc = k32_create_process_a(ops, app_a, cmd_a, user_rsp);
    if app_a != 0 {
        let _ = ops.free_memory(app_a, PAGE_SIZE);
    }
    if cmd_a != 0 {
        let _ = ops.free_memory(cmd_a, PAGE_SIZE);
    }
    rc
}

fn k32_get_command_line_a(ops: &dyn SyscallHost) -> u64 {
    let mut cmd_w = [0u16; 260];
    let mut wlen = 0usize;
    let Some(peb) = current_peb_vaddr(ops) else {
        return 0;
    };
    let Ok(params) = read_user_u64(ops, peb.wrapping_add(0x20)) else {
        return 0;
    };
    let Ok(cmd_ptr) = read_user_u64(ops, params.wrapping_add(0x78)) else {
        return 0;
    };
    if cmd_ptr == 0 {
        return 0;
    }
    while wlen < cmd_w.len() {
        let mut raw = [0u8; 2];
        if ops
            .copy_from_user(&mut raw, cmd_ptr.wrapping_add((wlen * 2) as u64))
            .is_err()
        {
            break;
        }
        let ch = u16::from_le_bytes(raw);
        if ch == 0 {
            break;
        }
        cmd_w[wlen] = ch;
        wlen += 1;
    }
    let mut u8buf = [0u8; 512];
    let n = encode_utf16_to_utf8(&cmd_w[..wlen], Some(&mut u8buf[..511])).unwrap_or(0);
    u8buf[n] = 0;
    let Ok(va) = ops.reserve_memory(
        None,
        PAGE_SIZE,
        MapPerms {
            read: true,
            write: true,
            exec: false,
        },
    ) else {
        return 0;
    };
    if ops.commit_memory(va, PAGE_SIZE).is_err() {
        let _ = ops.free_memory(va, PAGE_SIZE);
        return 0;
    }
    let _ = ops.copy_to_user(va, &u8buf[..n + 1]);
    va
}

fn k32_set_file_pointer_ex(
    ops: &dyn SyscallHost,
    handle: u64,
    dist_raw: u64,
    new_pos_ptr: u64,
    method_raw: u64,
) -> u64 {
    let Ok(kh) = translate_win_handle(handle) else {
        return 0;
    };
    let whence = match method_raw as u32 {
        0 => SeekWhence::Start(dist_raw),
        1 => SeekWhence::Current(dist_raw as i64),
        2 => SeekWhence::End(dist_raw as i64),
        _ => return 0,
    };
    let Ok(pos) = ops.seek_handle(kh, whence) else {
        return 0;
    };
    if new_pos_ptr != 0 {
        let _ = write_user_u64(ops, new_pos_ptr, pos);
    }
    1
}

fn k32_get_file_size_ex(ops: &dyn SyscallHost, handle: u64, size_ptr: u64) -> u64 {
    if size_ptr == 0 {
        return 0;
    }
    let Ok(kh) = translate_win_handle(handle) else {
        return 0;
    };
    let Ok(size) = ops.seek_handle(kh, SeekWhence::End(0)) else {
        return 0;
    };
    let _ = write_user_u64(ops, size_ptr, size);
    1
}

fn k32_get_full_path_name_inner(
    ops: &dyn SyscallHost,
    in_str: &str,
    out_buf_ptr: u64,
    out_cap: usize,
    file_part_ptr: u64,
    wide: bool,
) -> u64 {
    let mut cwd_buf = [0u8; 256];
    let cwd_opt = ops
        .get_cwd(&mut cwd_buf)
        .ok()
        .and_then(|n| core::str::from_utf8(&cwd_buf[..n]).ok());
    let mut vfs_buf = [0u8; 264];
    let Ok(vfs_path) = translate_win_path(in_str, cwd_opt, &mut vfs_buf) else {
        return 0;
    };
    let mut dos_buf = [0u8; 260];
    let Ok(dos_len) = neutral_to_dos_path(vfs_path, &mut dos_buf) else {
        return 0;
    };
    let dos_slice = &dos_buf[..dos_len];
    let leaf_off = dos_slice
        .iter()
        .rposition(|&b| b == b'\\')
        .map(|i| i + 1)
        .unwrap_or(0);

    if wide {
        let mut wbuf = [0u16; 260];
        let Ok(wlen) = encode_mb_to_utf16(65001, dos_slice, Some(&mut wbuf)) else {
            return 0;
        };
        if out_cap <= wlen {
            return (wlen + 1) as u64;
        }
        if out_buf_ptr != 0 {
            for i in 0..wlen {
                let _ = ops.copy_to_user(
                    out_buf_ptr.wrapping_add((i * 2) as u64),
                    &wbuf[i].to_le_bytes(),
                );
            }
            let _ = ops.copy_to_user(out_buf_ptr.wrapping_add((wlen * 2) as u64), &0u16.to_le_bytes());
            if file_part_ptr != 0 {
                let fp = if leaf_off < wlen {
                    out_buf_ptr.wrapping_add((leaf_off * 2) as u64)
                } else {
                    0
                };
                let _ = write_user_u64(ops, file_part_ptr, fp);
            }
        }
        wlen as u64
    } else {
        if out_cap <= dos_len {
            return (dos_len + 1) as u64;
        }
        if out_buf_ptr != 0 {
            let _ = ops.copy_to_user(out_buf_ptr, dos_slice);
            let _ = ops.copy_to_user(out_buf_ptr.wrapping_add(dos_len as u64), &[0]);
            if file_part_ptr != 0 {
                let fp = if leaf_off < dos_len {
                    out_buf_ptr.wrapping_add(leaf_off as u64)
                } else {
                    0
                };
                let _ = write_user_u64(ops, file_part_ptr, fp);
            }
        }
        dos_len as u64
    }
}

fn k32_get_full_path_name_a(
    ops: &dyn SyscallHost,
    name_ptr: u64,
    cap_raw: u64,
    out_ptr: u64,
    file_part_ptr: u64,
) -> u64 {
    let mut raw = [0u8; 256];
    let Some(n) = read_user_cstr_256(ops, name_ptr, &mut raw) else {
        return 0;
    };
    let Ok(s) = core::str::from_utf8(&raw[..n]) else {
        return 0;
    };
    k32_get_full_path_name_inner(ops, s, out_ptr, cap_raw as usize, file_part_ptr, false)
}

fn k32_get_full_path_name_w(
    ops: &dyn SyscallHost,
    name_ptr: u64,
    cap_raw: u64,
    out_ptr: u64,
    file_part_ptr: u64,
) -> u64 {
    let mut raw = [0u8; 260];
    let Some(n) = read_user_wstr_utf8(ops, name_ptr, &mut raw, false) else {
        return 0;
    };
    let Ok(s) = core::str::from_utf8(&raw[..n]) else {
        return 0;
    };
    k32_get_full_path_name_inner(ops, s, out_ptr, cap_raw as usize, file_part_ptr, true)
}

fn write_file_attr_data(ops: &dyn SyscallHost, out_ptr: u64, is_dir: bool, size: u64) -> u64 {
    let data = Win32FileAttributeData {
        dw_file_attributes: if is_dir { 0x10 } else { 0x80 },
        ft_creation_time: [0, 0],
        ft_last_access_time: [0, 0],
        ft_last_write_time: [0, 0],
        n_file_size_high: (size >> 32) as u32,
        n_file_size_low: size as u32,
    };
    // SAFETY: `Win32FileAttributeData` is `#[repr(C)]` (36 bytes) with no padding.
    let bytes = unsafe {
        core::slice::from_raw_parts(
            (&data as *const Win32FileAttributeData) as *const u8,
            core::mem::size_of::<Win32FileAttributeData>(),
        )
    };
    if ops.copy_to_user(out_ptr, bytes).is_ok() {
        1
    } else {
        0
    }
}

fn k32_get_file_attributes_ex_a(
    ops: &dyn SyscallHost,
    path_ptr: u64,
    level_raw: u64,
    out_ptr: u64,
) -> u64 {
    if (level_raw as u32) != 0 || out_ptr == 0 {
        return 0;
    }
    let mut raw = [0u8; 256];
    let Some(n) = read_user_cstr_256(ops, path_ptr, &mut raw) else {
        return 0;
    };
    let Ok(s) = core::str::from_utf8(&raw[..n]) else {
        return 0;
    };
    let mut cwd_buf = [0u8; 256];
    let cwd_opt = ops
        .get_cwd(&mut cwd_buf)
        .ok()
        .and_then(|k| core::str::from_utf8(&cwd_buf[..k]).ok());
    let mut vfs_buf = [0u8; 264];
    let Ok(vfs_path) = translate_win_path(s, cwd_opt, &mut vfs_buf) else {
        return 0;
    };
    let Some((is_dir, size)) = ops.stat_path(vfs_path) else {
        return 0;
    };
    write_file_attr_data(ops, out_ptr, is_dir, size)
}

fn k32_get_file_attributes_ex_w(
    ops: &dyn SyscallHost,
    path_ptr: u64,
    level_raw: u64,
    out_ptr: u64,
) -> u64 {
    if (level_raw as u32) != 0 || out_ptr == 0 {
        return 0;
    }
    let mut raw = [0u8; 260];
    let Some(n) = read_user_wstr_utf8(ops, path_ptr, &mut raw, false) else {
        return 0;
    };
    let Ok(s) = core::str::from_utf8(&raw[..n]) else {
        return 0;
    };
    let mut cwd_buf = [0u8; 256];
    let cwd_opt = ops
        .get_cwd(&mut cwd_buf)
        .ok()
        .and_then(|k| core::str::from_utf8(&cwd_buf[..k]).ok());
    let mut vfs_buf = [0u8; 264];
    let Ok(vfs_path) = translate_win_path(s, cwd_opt, &mut vfs_buf) else {
        return 0;
    };
    let Some((is_dir, size)) = ops.stat_path(vfs_path) else {
        return 0;
    };
    write_file_attr_data(ops, out_ptr, is_dir, size)
}

fn write_find_data_w(
    ops: &dyn SyscallHost,
    data_ptr: u64,
    name_utf8: &[u8],
    is_dir: bool,
    size: u64,
) -> bool {
    let mut fd = Win32FindDataW {
        dw_file_attributes: if is_dir { 0x10 } else { 0x80 },
        ft_creation_time: [0, 0],
        ft_last_access_time: [0, 0],
        ft_last_write_time: [0, 0],
        n_file_size_high: (size >> 32) as u32,
        n_file_size_low: size as u32,
        dw_reserved0: 0,
        dw_reserved1: 0,
        c_file_name: [0; 260],
        c_alternate_file_name: [0; 14],
    };
    let _ = encode_mb_to_utf16(65001, name_utf8, Some(&mut fd.c_file_name[..259]));
    // SAFETY: `Win32FindDataW` is `#[repr(C)]` (592 bytes) with no padding.
    let bytes = unsafe {
        core::slice::from_raw_parts(
            (&fd as *const Win32FindDataW) as *const u8,
            core::mem::size_of::<Win32FindDataW>(),
        )
    };
    ops.copy_to_user(data_ptr, bytes).is_ok()
}

fn k32_find_first_file_w(ops: &dyn SyscallHost, pattern_ptr: u64, data_ptr: u64) -> u64 {
    if data_ptr == 0 {
        return INVALID_HANDLE_VALUE;
    }
    let mut raw = [0u8; 260];
    let Some(len) = read_user_wstr_utf8(ops, pattern_ptr, &mut raw, false) else {
        return INVALID_HANDLE_VALUE;
    };
    let Ok(raw_str) = core::str::from_utf8(&raw[..len]) else {
        return INVALID_HANDLE_VALUE;
    };
    let mut cwd_buf = [0u8; 256];
    let cwd_opt = ops
        .get_cwd(&mut cwd_buf)
        .ok()
        .and_then(|n| core::str::from_utf8(&cwd_buf[..n]).ok());
    let mut vfs_buf = [0u8; 264];
    let Ok(vfs_pat) = translate_win_path(raw_str, cwd_opt, &mut vfs_buf) else {
        return INVALID_HANDLE_VALUE;
    };
    let (dir_vfs, exact_leaf) = if vfs_pat == "*" || vfs_pat == "*.*" {
        (".", None)
    } else if let Some(d) = vfs_pat
        .strip_suffix("/*.*")
        .or_else(|| vfs_pat.strip_suffix("/*"))
    {
        (if d.is_empty() { "/" } else { d }, None)
    } else {
        match vfs_pat.rfind('/') {
            Some(0) => ("/", Some(&vfs_pat[1..])),
            Some(idx) => (&vfs_pat[..idx], Some(&vfs_pat[idx + 1..])),
            None => (".", Some(vfs_pat)),
        }
    };
    let Ok(kh) = ops.open_dir(dir_vfs) else {
        return INVALID_HANDLE_VALUE;
    };
    let mut name_buf = [0u8; 255];
    while let Ok(Some((nlen, is_dir))) = ops.next_dir_entry(kh, &mut name_buf) {
        let Ok(ename) = core::str::from_utf8(&name_buf[..nlen]) else {
            continue;
        };
        if let Some(want) = exact_leaf {
            if !ename.eq_ignore_ascii_case(want) {
                continue;
            }
        }
        let mut full_buf = [0u8; 264];
        let size = if !is_dir
            && let Ok(full_p) = copy_parts(&[dir_vfs, "/", ename], &mut full_buf)
            && let Some((_, sz)) = ops.stat_path(full_p)
        {
            sz
        } else {
            0
        };
        if !write_find_data_w(ops, data_ptr, &name_buf[..nlen], is_dir, size) {
            let _ = ops.close_handle(kh);
            return INVALID_HANDLE_VALUE;
        }
        return u64::from(kh) << 2;
    }
    let _ = ops.close_handle(kh);
    INVALID_HANDLE_VALUE
}

fn k32_find_next_file_w(ops: &dyn SyscallHost, handle: u64, data_ptr: u64) -> u64 {
    let Ok(kh) = translate_win_handle(handle) else {
        return 0;
    };
    let mut name_buf = [0u8; 255];
    let Ok(Some((nlen, is_dir))) = ops.next_dir_entry(kh, &mut name_buf) else {
        return 0;
    };
    if write_find_data_w(ops, data_ptr, &name_buf[..nlen], is_dir, 0) {
        1
    } else {
        0
    }
}

fn k32_move_file_ex_a(ops: &dyn SyscallHost, old_ptr: u64, new_ptr: u64) -> u64 {
    k32_move_file_a(ops, old_ptr, new_ptr)
}

fn k32_move_file_ex_w(ops: &dyn SyscallHost, old_wptr: u64, new_wptr: u64) -> u64 {
    let mut o_raw = [0u8; 260];
    let mut n_raw = [0u8; 260];
    let Some(on) = read_user_wstr_utf8(ops, old_wptr, &mut o_raw, false) else {
        return 0;
    };
    let Some(nn) = read_user_wstr_utf8(ops, new_wptr, &mut n_raw, false) else {
        return 0;
    };
    let (Ok(os), Ok(ns)) = (
        core::str::from_utf8(&o_raw[..on]),
        core::str::from_utf8(&n_raw[..nn]),
    ) else {
        return 0;
    };
    let mut cwd_buf = [0u8; 256];
    let cwd_opt = ops
        .get_cwd(&mut cwd_buf)
        .ok()
        .and_then(|k| core::str::from_utf8(&cwd_buf[..k]).ok());
    let mut ov = [0u8; 264];
    let mut nv = [0u8; 264];
    let (Ok(op), Ok(np)) = (
        translate_win_path(os, cwd_opt, &mut ov),
        translate_win_path(ns, cwd_opt, &mut nv),
    ) else {
        return 0;
    };
    if ops.rename_path(op, np, true).is_ok() {
        1
    } else {
        0
    }
}

fn k32_query_perf_counter(ops: &dyn SyscallHost, out_ptr: u64) -> u64 {
    if out_ptr == 0 {
        return 0;
    }
    let us = ops.monotonic_ms().saturating_mul(1000);
    if write_user_u64(ops, out_ptr, us).is_ok() {
        1
    } else {
        0
    }
}

fn k32_query_perf_freq(ops: &dyn SyscallHost, out_ptr: u64) -> u64 {
    if out_ptr == 0 {
        return 0;
    }
    if write_user_u64(ops, out_ptr, 1_000_000).is_ok() {
        1
    } else {
        0
    }
}

fn k32_get_system_info(ops: &dyn SyscallHost, out_ptr: u64) -> u64 {
    if out_ptr == 0 {
        return 0;
    }
    let info = SystemInfo64 {
        w_processor_architecture: 9, // PROCESSOR_ARCHITECTURE_AMD64
        w_reserved: 0,
        dw_page_size: PAGE_SIZE as u32,
        lp_minimum_application_address: 0x1_0000,
        lp_maximum_application_address: 0x7FFF_FFFE_FFFF,
        dw_active_processor_mask: 0xF,
        dw_number_of_processors: 4,
        dw_processor_type: 8664,
        dw_allocation_granularity: 65536,
        w_processor_level: 6,
        w_processor_revision: 0,
    };
    // SAFETY: `SystemInfo64` is `#[repr(C)]` (48 bytes) with no padding.
    let bytes = unsafe {
        core::slice::from_raw_parts(
            (&info as *const SystemInfo64) as *const u8,
            core::mem::size_of::<SystemInfo64>(),
        )
    };
    if ops.copy_to_user(out_ptr, bytes).is_ok() {
        1
    } else {
        0
    }
}

fn k32_duplicate_handle(
    ops: &dyn SyscallHost,
    _src_proc: u64,
    src_handle: u64,
    _dst_proc: u64,
    target_ptr: u64,
) -> u64 {
    if target_ptr == 0 {
        return 0;
    }
    let Ok(kh) = translate_win_handle(src_handle) else {
        return 0;
    };
    let Ok(new_kh) = ops.dup_handle(kh) else {
        return 0;
    };
    if write_user_u64(ops, target_ptr, u64::from(new_kh) << 2).is_ok() {
        1
    } else {
        let _ = ops.close_handle(new_kh);
        0
    }
}

fn k32_heap_realloc(
    ops: &dyn SyscallHost,
    heap: u64,
    flags: u64,
    ptr: u64,
    bytes_raw: u64,
) -> u64 {
    if ptr == 0 {
        return k32_heap_alloc(ops, heap, flags, bytes_raw);
    }
    if heap == 0 || ptr < 16 {
        return 0;
    }
    let mut hdr = [0u8; 16];
    if ops.copy_from_user(&mut hdr, ptr - 16).is_err() {
        return 0;
    }
    let magic = u64::from_le_bytes([
        hdr[0], hdr[1], hdr[2], hdr[3], hdr[4], hdr[5], hdr[6], hdr[7],
    ]);
    let old_total = u64::from_le_bytes([
        hdr[8], hdr[9], hdr[10], hdr[11], hdr[12], hdr[13], hdr[14], hdr[15],
    ]);
    if magic != HEAP_BLOCK_MAGIC || old_total < 16 {
        return 0;
    }
    let old_user = (old_total - 16) as usize;
    let new_ptr = k32_heap_alloc(ops, heap, flags, bytes_raw);
    if new_ptr == 0 {
        return 0;
    }
    let copy_len = old_user.min(bytes_raw as usize);
    let mut chunk = [0u8; 512];
    let mut off = 0usize;
    while off < copy_len {
        let step = (copy_len - off).min(chunk.len());
        if ops
            .copy_from_user(&mut chunk[..step], ptr.wrapping_add(off as u64))
            .is_err()
        {
            break;
        }
        let _ = ops.copy_to_user(new_ptr.wrapping_add(off as u64), &chunk[..step]);
        off += step;
    }
    let _ = k32_heap_free(ops, heap, 0, ptr);
    new_ptr
}

// ---------------------------------------------------------------------------
// Phase 4 Win32 Console APIs (docs/specs/windows-console-phase4.md)
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy)]
struct WinInputRecord {
    event_type: u16,
    _pad: u16,
    b_key_down: i32,
    w_repeat_count: u16,
    w_virtual_key_code: u16,
    w_virtual_scan_code: u16,
    u_char: u16,
    dw_control_key_state: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct WinConsoleCursorInfo {
    dw_size: u32,
    b_visible: i32,
}

const _: () = assert!(core::mem::size_of::<WinInputRecord>() == 20);
const _: () = assert!(core::mem::offset_of!(WinInputRecord, b_key_down) == 4);
const _: () = assert!(core::mem::offset_of!(WinInputRecord, u_char) == 14);
const _: () = assert!(core::mem::size_of::<WinConsoleCursorInfo>() == 8);

struct ConsoleState {
    cursor_x: i16,
    cursor_y: i16,
    attributes: u16,
    cursor_size: u32,
    cursor_visible: bool,
    title: [u8; 128],
    title_len: usize,
}

impl ConsoleState {
    const fn new() -> Self {
        Self {
            cursor_x: 0,
            cursor_y: 0,
            attributes: 0x0007,
            cursor_size: 25,
            cursor_visible: true,
            title: [0; 128],
            title_len: 0,
        }
    }
}

static CON_LOCK: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
static mut CON_ST: ConsoleState = ConsoleState::new();

fn with_console_st<R>(f: impl FnOnce(&mut ConsoleState) -> R) -> R {
    while CON_LOCK
        .compare_exchange_weak(
            false,
            true,
            core::sync::atomic::Ordering::Acquire,
            core::sync::atomic::Ordering::Relaxed,
        )
        .is_err()
    {
        core::hint::spin_loop();
    }
    // SAFETY: Guarded by `CON_LOCK` spinlock.
    let res = unsafe { f(&mut *core::ptr::addr_of_mut!(CON_ST)) };
    CON_LOCK.store(false, core::sync::atomic::Ordering::Release);
    res
}

fn push_u32_dec(mut v: u32, out: &mut [u8], pos: &mut usize) {
    let mut tmp = [0u8; 10];
    let mut len = 0usize;
    if v == 0 {
        tmp[0] = b'0';
        len = 1;
    } else {
        while v > 0 && len < tmp.len() {
            tmp[len] = b'0' + (v % 10) as u8;
            v /= 10;
            len += 1;
        }
    }
    while len > 0 && *pos < out.len() {
        len -= 1;
        out[*pos] = tmp[len];
        *pos += 1;
    }
}

fn k32_set_console_cursor_position(ops: &dyn SyscallHost, handle_raw: u64, coord_raw: u64) -> u64 {
    let Ok(kh) = translate_win_handle(handle_raw) else {
        return 0;
    };
    let x = (coord_raw & 0xFFFF) as i16;
    let y = ((coord_raw >> 16) & 0xFFFF) as i16;
    if x < 0 || y < 0 {
        return 0;
    }
    with_console_st(|st| {
        st.cursor_x = x;
        st.cursor_y = y;
    });
    let mut esc = [0u8; 24];
    esc[0] = 0x1B;
    esc[1] = b'[';
    let mut pos = 2usize;
    push_u32_dec((y as u32) + 1, &mut esc, &mut pos);
    if pos < esc.len() {
        esc[pos] = b';';
        pos += 1;
    }
    push_u32_dec((x as u32) + 1, &mut esc, &mut pos);
    if pos < esc.len() {
        esc[pos] = b'H';
        pos += 1;
    }
    let _ = ops.write_handle(kh, &esc[..pos]);
    1
}

fn k32_set_console_text_attribute(ops: &dyn SyscallHost, handle_raw: u64, attr_raw: u64) -> u64 {
    let Ok(kh) = translate_win_handle(handle_raw) else {
        return 0;
    };
    let attr = attr_raw as u16;
    with_console_st(|st| {
        st.attributes = attr;
    });
    // Map Win32 4-bit fg/bg to ANSI SGR codes.
    const FG_MAP: [u32; 8] = [30, 34, 32, 36, 31, 35, 33, 37];
    const BG_MAP: [u32; 8] = [40, 44, 42, 46, 41, 45, 43, 47];
    let fg = FG_MAP[(attr & 0x7) as usize] + if (attr & 0x8) != 0 { 60 } else { 0 };
    let bg = BG_MAP[((attr >> 4) & 0x7) as usize] + if (attr & 0x80) != 0 { 60 } else { 0 };
    let mut esc = [0u8; 24];
    esc[0] = 0x1B;
    esc[1] = b'[';
    esc[2] = b'0';
    esc[3] = b';';
    let mut pos = 4usize;
    push_u32_dec(fg, &mut esc, &mut pos);
    if pos < esc.len() {
        esc[pos] = b';';
        pos += 1;
    }
    push_u32_dec(bg, &mut esc, &mut pos);
    if pos < esc.len() {
        esc[pos] = b'm';
        pos += 1;
    }
    let _ = ops.write_handle(kh, &esc[..pos]);
    1
}

fn byte_to_vk(b: u8) -> u16 {
    match b {
        b'\r' | b'\n' => 0x0D, // VK_RETURN
        0x08 | 0x7F => 0x08,   // VK_BACK
        b'\t' => 0x09,         // VK_TAB
        0x1B => 0x1B,          // VK_ESCAPE
        b' ' => 0x20,          // VK_SPACE
        b'a'..=b'z' => u16::from(b - 32),
        b'A'..=b'Z' | b'0'..=b'9' => u16::from(b),
        _ => 0,
    }
}

fn k32_read_or_peek_console_input(
    ops: &dyn SyscallHost,
    handle_raw: u64,
    buf_ptr: u64,
    max_events_raw: u64,
    read_ptr: u64,
    peek: bool,
) -> u64 {
    if buf_ptr == 0 || read_ptr == 0 {
        return 0;
    }
    let Ok(kh) = translate_win_handle(handle_raw) else {
        return 0;
    };
    let max_ev = (max_events_raw as u32 as usize).min(16);
    if max_ev == 0 {
        let _ = ops.copy_to_user(read_ptr, &0u32.to_le_bytes());
        return 1;
    }
    let readable = ops.poll_handle(kh).map(|(r, _)| r).unwrap_or(false);
    if peek && !readable {
        let _ = ops.copy_to_user(read_ptr, &0u32.to_le_bytes());
        return 1;
    }
    let mut raw = [0u8; 16];
    let got = ops.read_handle(kh, &mut raw[..max_ev]).unwrap_or(0);
    for i in 0..got {
        let b = raw[i];
        let rec = WinInputRecord {
            event_type: 1, // KEY_EVENT
            _pad: 0,
            b_key_down: 1,
            w_repeat_count: 1,
            w_virtual_key_code: byte_to_vk(b),
            w_virtual_scan_code: 0,
            u_char: u16::from(b),
            dw_control_key_state: 0,
        };
        // SAFETY: `WinInputRecord` is `#[repr(C)]` (20 bytes) with no padding.
        let bytes = unsafe {
            core::slice::from_raw_parts(
                (&rec as *const WinInputRecord) as *const u8,
                core::mem::size_of::<WinInputRecord>(),
            )
        };
        let _ = ops.copy_to_user(buf_ptr.wrapping_add((i * 20) as u64), bytes);
    }
    let _ = ops.copy_to_user(read_ptr, &(got as u32).to_le_bytes());
    1
}

fn k32_get_num_console_input_events(ops: &dyn SyscallHost, handle_raw: u64, out_ptr: u64) -> u64 {
    if out_ptr == 0 {
        return 0;
    }
    let Ok(kh) = translate_win_handle(handle_raw) else {
        return 0;
    };
    let count: u32 = if ops.poll_handle(kh).map(|(r, _)| r).unwrap_or(false) {
        1
    } else {
        0
    };
    if ops.copy_to_user(out_ptr, &count.to_le_bytes()).is_ok() {
        1
    } else {
        0
    }
}

fn k32_write_console_output_char_a(
    ops: &dyn SyscallHost,
    handle_raw: u64,
    chars_ptr: u64,
    len_raw: u64,
    coord_raw: u64,
    user_rsp: u64,
) -> u64 {
    let written_ptr = read_user_u64(ops, user_rsp.wrapping_add(0x28)).unwrap_or(0);
    if chars_ptr == 0 {
        return 0;
    }
    let Ok(kh) = translate_win_handle(handle_raw) else {
        return 0;
    };
    let _ = k32_set_console_cursor_position(ops, handle_raw, coord_raw);
    let len = (len_raw as u32 as usize).min(256);
    let mut buf = [0u8; 256];
    if len > 0 && ops.copy_from_user(&mut buf[..len], chars_ptr).is_err() {
        return 0;
    }
    let written = ops.write_handle(kh, &buf[..len]).unwrap_or(0);
    if written_ptr != 0 {
        let _ = ops.copy_to_user(written_ptr, &(written as u32).to_le_bytes());
    }
    1
}

fn k32_fill_console_output_char_a(
    ops: &dyn SyscallHost,
    handle_raw: u64,
    ch_raw: u64,
    len_raw: u64,
    coord_raw: u64,
    user_rsp: u64,
) -> u64 {
    let written_ptr = read_user_u64(ops, user_rsp.wrapping_add(0x28)).unwrap_or(0);
    let Ok(kh) = translate_win_handle(handle_raw) else {
        return 0;
    };
    let _ = k32_set_console_cursor_position(ops, handle_raw, coord_raw);
    let len = (len_raw as u32 as usize).min(256);
    let buf = [ch_raw as u8; 256];
    let written = ops.write_handle(kh, &buf[..len]).unwrap_or(0);
    if written_ptr != 0 {
        let _ = ops.copy_to_user(written_ptr, &(written as u32).to_le_bytes());
    }
    1
}

fn k32_fill_console_output_attr(
    ops: &dyn SyscallHost,
    handle_raw: u64,
    attr_raw: u64,
    len_raw: u64,
    _coord_raw: u64,
    user_rsp: u64,
) -> u64 {
    let written_ptr = read_user_u64(ops, user_rsp.wrapping_add(0x28)).unwrap_or(0);
    let _ = k32_set_console_text_attribute(ops, handle_raw, attr_raw);
    if written_ptr != 0 {
        let _ = ops.copy_to_user(written_ptr, &(len_raw as u32).to_le_bytes());
    }
    1
}

fn k32_set_console_title_a(ops: &dyn SyscallHost, title_ptr: u64) -> u64 {
    let mut raw = [0u8; 256];
    let Some(n) = read_user_cstr_256(ops, title_ptr, &mut raw) else {
        return 0;
    };
    let copy_n = n.min(128);
    with_console_st(|st| {
        st.title[..copy_n].copy_from_slice(&raw[..copy_n]);
        st.title_len = copy_n;
    });
    1
}

fn k32_set_console_title_w(ops: &dyn SyscallHost, title_ptr: u64) -> u64 {
    let mut raw = [0u8; 128];
    let Some(n) = read_user_wstr_utf8(ops, title_ptr, &mut raw, true) else {
        return 0;
    };
    let copy_n = n.min(128);
    with_console_st(|st| {
        st.title[..copy_n].copy_from_slice(&raw[..copy_n]);
        st.title_len = copy_n;
    });
    1
}

fn k32_get_console_cursor_info(ops: &dyn SyscallHost, _handle: u64, out_ptr: u64) -> u64 {
    if out_ptr == 0 {
        return 0;
    }
    let (sz, vis) = with_console_st(|st| (st.cursor_size, st.cursor_visible));
    let info = WinConsoleCursorInfo {
        dw_size: sz,
        b_visible: if vis { 1 } else { 0 },
    };
    // SAFETY: `WinConsoleCursorInfo` is `#[repr(C)]` (8 bytes) with no padding.
    let bytes = unsafe {
        core::slice::from_raw_parts(
            (&info as *const WinConsoleCursorInfo) as *const u8,
            core::mem::size_of::<WinConsoleCursorInfo>(),
        )
    };
    if ops.copy_to_user(out_ptr, bytes).is_ok() {
        1
    } else {
        0
    }
}

fn k32_set_console_cursor_info(ops: &dyn SyscallHost, _handle: u64, in_ptr: u64) -> u64 {
    if in_ptr == 0 {
        return 0;
    }
    let mut raw = [0u8; 8];
    if ops.copy_from_user(&mut raw, in_ptr).is_err() {
        return 0;
    }
    let sz = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]).clamp(1, 100);
    let vis = i32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]) != 0;
    with_console_st(|st| {
        st.cursor_size = sz;
        st.cursor_visible = vis;
    });
    1
}

// ---------------------------------------------------------------------------
// WinRust / ReShell.exe compatibility imports (SSNs 0x10CD..0x1106)
// ---------------------------------------------------------------------------

static WA_GEN: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

fn rs_nt_status_to_dos(status: u64) -> u64 {
    match status as u32 {
        0 => 0,
        0xC000_0034 => 2,  // ERROR_FILE_NOT_FOUND
        0xC000_0022 => 5,  // ERROR_ACCESS_DENIED
        0xC000_0008 => 6,  // ERROR_INVALID_HANDLE
        0xC000_000D => 87, // ERROR_INVALID_PARAMETER
        0xC000_0035 => 183, // ERROR_ALREADY_EXISTS
        _ => 317,          // ERROR_MR_MID_NOT_FOUND
    }
}

fn rs_wake_by_address() -> u64 {
    WA_GEN.fetch_add(1, core::sync::atomic::Ordering::Release);
    0
}

fn rs_wait_on_address(
    ops: &dyn SyscallHost,
    addr: u64,
    cmp_addr: u64,
    size_raw: u64,
    ms_raw: u64,
) -> u64 {
    let size = size_raw as usize;
    if addr == 0 || cmp_addr == 0 || !matches!(size, 1 | 2 | 4 | 8) {
        set_teb_last_error(ops, 87);
        return 0;
    }
    let ms = ms_raw as u32;
    let deadline = if ms == WIN_INFINITE {
        None
    } else {
        Some(ops.monotonic_ms().saturating_add(u64::from(ms)))
    };
    let start_gen = WA_GEN.load(core::sync::atomic::Ordering::Acquire);
    let mut a = [0u8; 8];
    let mut b = [0u8; 8];
    loop {
        if ops.copy_from_user(&mut a[..size], addr).is_err()
            || ops.copy_from_user(&mut b[..size], cmp_addr).is_err()
        {
            return 0;
        }
        if a[..size] != b[..size] {
            return 1;
        }
        if WA_GEN.load(core::sync::atomic::Ordering::Acquire) != start_gen {
            return 1;
        }
        if let Some(d) = deadline {
            if ops.monotonic_ms() >= d {
                set_teb_last_error(ops, ERROR_TIMEOUT_WIN32);
                return 0;
            }
        }
        ops.sleep_ns(1_000_000);
    }
}

fn rs_compare_string_ordinal(
    ops: &dyn SyscallHost,
    s1_ptr: u64,
    c1_raw: u64,
    s2_ptr: u64,
    c2_raw: u64,
    user_rsp: u64,
) -> u64 {
    if s1_ptr == 0 || s2_ptr == 0 {
        return 0;
    }
    let ignore_case = read_user_u64(ops, user_rsp.wrapping_add(0x28)).unwrap_or(0) != 0;
    let mut b1 = [0u8; 256];
    let mut b2 = [0u8; 256];
    let c1 = c1_raw as i32;
    let c2 = c2_raw as i32;
    let n1 = if c1 < 0 {
        read_user_wstr_utf8(ops, s1_ptr, &mut b1, true).unwrap_or(0)
    } else {
        let len = (c1 as usize).min(128);
        let mut w = [0u16; 128];
        for i in 0..len {
            let mut raw = [0u8; 2];
            if ops.copy_from_user(&mut raw, s1_ptr.wrapping_add((i * 2) as u64)).is_err() {
                break;
            }
            w[i] = u16::from_le_bytes(raw);
        }
        encode_utf16_to_utf8(&w[..len], Some(&mut b1)).unwrap_or(0)
    };
    let n2 = if c2 < 0 {
        read_user_wstr_utf8(ops, s2_ptr, &mut b2, true).unwrap_or(0)
    } else {
        let len = (c2 as usize).min(128);
        let mut w = [0u16; 128];
        for i in 0..len {
            let mut raw = [0u8; 2];
            if ops.copy_from_user(&mut raw, s2_ptr.wrapping_add((i * 2) as u64)).is_err() {
                break;
            }
            w[i] = u16::from_le_bytes(raw);
        }
        encode_utf16_to_utf8(&w[..len], Some(&mut b2)).unwrap_or(0)
    };
    let min_n = n1.min(n2);
    for i in 0..min_n {
        let ca = if ignore_case { b1[i].to_ascii_lowercase() } else { b1[i] };
        let cb = if ignore_case { b2[i].to_ascii_lowercase() } else { b2[i] };
        if ca < cb {
            return 1; // CSTR_LESS_THAN
        }
        if ca > cb {
            return 3; // CSTR_GREATER_THAN
        }
    }
    if n1 < n2 {
        1
    } else if n1 > n2 {
        3
    } else {
        2 // CSTR_EQUAL
    }
}

fn rs_create_event_or_mutex_w(
    ops: &dyn SyscallHost,
    manual_raw: u64,
    initial_raw: u64,
    name_wptr: u64,
    is_mutex: bool,
) -> u64 {
    let manual = if is_mutex { true } else { (manual_raw as u32) != 0 };
    let initial = if is_mutex { (initial_raw as u32) == 0 } else { (initial_raw as u32) != 0 };
    let mut name_buf = [0u8; 256];
    let name_opt = if name_wptr != 0 {
        read_user_wstr_utf8(ops, name_wptr, &mut name_buf, false)
            .and_then(|n| core::str::from_utf8(&name_buf[..n]).ok())
    } else {
        None
    };
    match ops.create_event(manual, initial, name_opt) {
        Ok((kh, existed)) => {
            if existed {
                set_teb_last_error(ops, ERROR_ALREADY_EXISTS);
            } else {
                set_teb_last_error(ops, 0);
            }
            u64::from(kh) << 2
        }
        Err(_) => 0,
    }
}

fn read_user_u32(ops: &dyn SyscallHost, addr: u64) -> Result<u32, HostError> {
    let mut raw = [0u8; 4];
    ops.copy_from_user(&mut raw, addr)?;
    Ok(u32::from_le_bytes(raw))
}

fn write_user_u32(ops: &dyn SyscallHost, addr: u64, val: u32) -> Result<(), HostError> {
    ops.copy_to_user(addr, &val.to_le_bytes())
}

fn rs_fls_alloc(ops: &dyn SyscallHost) -> u64 {
    let Some(peb) = current_peb_vaddr(ops) else {
        return 0xFFFF_FFFF;
    };
    let cur = read_user_u32(ops, peb.wrapping_add(0x1F0)).unwrap_or(0);
    if cur >= 64 {
        return 0xFFFF_FFFF;
    }
    let _ = write_user_u32(ops, peb.wrapping_add(0x1F0), cur + 1);
    u64::from(cur)
}

fn rs_fls_set_value(ops: &dyn SyscallHost, idx_raw: u64, val: u64) -> u64 {
    let idx = idx_raw as usize;
    if idx >= 64 {
        return 0;
    }
    let teb = ops.current_teb_base();
    if teb == 0 {
        return 0;
    }
    if write_user_u64(ops, teb.wrapping_add(0x1480 + (idx as u64) * 8), val).is_ok() {
        1
    } else {
        0
    }
}

fn rs_get_env_strings_w(ops: &dyn SyscallHost) -> u64 {
    let env_ascii = b"LOCALAPPDATA=C:\\Users\\roket\\AppData\\Local\0PATH=C:\\Windows\\System32\0SYSTEMROOT=C:\\Windows\0\0";
    let Ok(va) = ops.reserve_memory(
        None,
        PAGE_SIZE,
        MapPerms {
            read: true,
            write: true,
            exec: false,
        },
    ) else {
        return 0;
    };
    if ops.commit_memory(va, PAGE_SIZE).is_err() {
        let _ = ops.free_memory(va, PAGE_SIZE);
        return 0;
    }
    for (i, &b) in env_ascii.iter().enumerate() {
        let _ = ops.copy_to_user(va.wrapping_add((i * 2) as u64), &(u16::from(b)).to_le_bytes());
    }
    va
}

fn rs_free_env_strings_w(ops: &dyn SyscallHost, ptr: u64) -> u64 {
    if ptr != 0 {
        let _ = ops.free_memory(ptr, PAGE_SIZE);
    }
    1
}

fn rs_write_fixed_dir_w(ops: &dyn SyscallHost, buf_ptr: u64, cap_raw: u64, dir: &str) -> u64 {
    let len = dir.len();
    if buf_ptr == 0 || (cap_raw as usize) <= len {
        return (len + 1) as u64;
    }
    for (i, &b) in dir.as_bytes().iter().enumerate() {
        let _ = ops.copy_to_user(buf_ptr.wrapping_add((i * 2) as u64), &(u16::from(b)).to_le_bytes());
    }
    let _ = ops.copy_to_user(buf_ptr.wrapping_add((len * 2) as u64), &0u16.to_le_bytes());
    len as u64
}

fn rs_get_module_handle_ex_w(ops: &dyn SyscallHost, _flags: u64, name_wptr: u64, out_ptr: u64) -> u64 {
    if out_ptr == 0 {
        return 0;
    }
    let h = k32_get_module_handle_w(ops, name_wptr);
    if h == 0 {
        return 0;
    }
    if write_user_u64(ops, out_ptr, h).is_ok() {
        1
    } else {
        0
    }
}

fn rs_query_full_proc_img_w(ops: &dyn SyscallHost, buf_ptr: u64, size_ptr: u64) -> u64 {
    if buf_ptr == 0 || size_ptr == 0 {
        return 0;
    }
    let Ok(cap) = read_user_u32(ops, size_ptr) else {
        return 0;
    };
    let n = rs_write_fixed_dir_w(ops, buf_ptr, u64::from(cap), "C:\\Windows\\System32\\reshell.exe");
    let _ = write_user_u32(ops, size_ptr, n as u32);
    1
}

fn rs_get_sys_time_filetime(ops: &dyn SyscallHost, out_ptr: u64) -> u64 {
    if out_ptr == 0 {
        return 0;
    }
    // 2026-12-30 UTC base FILETIME + monotonic_ms * 10_000
    let ft = 134_430_000_000_000_000u64.saturating_add(ops.monotonic_ms().saturating_mul(10_000));
    let _ = write_user_u64(ops, out_ptr, ft);
    0
}

fn rs_get_local_time(ops: &dyn SyscallHost, out_ptr: u64) -> u64 {
    if out_ptr == 0 {
        return 0;
    }
    let st: [u16; 8] = [2026, 12, 3, 30, 18, 0, 0, 0];
    for (i, v) in st.iter().enumerate() {
        let _ = ops.copy_to_user(out_ptr.wrapping_add((i * 2) as u64), &v.to_le_bytes());
    }
    0
}

fn rs_get_file_info_by_handle(ops: &dyn SyscallHost, handle: u64, out_ptr: u64) -> u64 {
    if out_ptr == 0 {
        return 0;
    }
    let Ok(kh) = translate_win_handle(handle) else {
        return 0;
    };
    let size = ops.seek_handle(kh, SeekWhence::End(0)).unwrap_or(0);
    let mut raw = [0u8; 52];
    raw[0..4].copy_from_slice(&0x80u32.to_le_bytes()); // FILE_ATTRIBUTE_NORMAL
    raw[32..36].copy_from_slice(&((size >> 32) as u32).to_le_bytes());
    raw[36..40].copy_from_slice(&(size as u32).to_le_bytes());
    raw[40..44].copy_from_slice(&1u32.to_le_bytes()); // nNumberOfLinks
    if ops.copy_to_user(out_ptr, &raw).is_ok() {
        1
    } else {
        0
    }
}

fn rs_get_file_info_by_handle_ex(
    ops: &dyn SyscallHost,
    handle: u64,
    class_raw: u64,
    out_ptr: u64,
    buf_size_raw: u64,
) -> u64 {
    if out_ptr == 0 {
        return 0;
    }
    let Ok(kh) = translate_win_handle(handle) else {
        return 0;
    };
    if (class_raw as u32) == 1 && (buf_size_raw as usize) >= 24 {
        // FileStandardInfo
        let size = ops.seek_handle(kh, SeekWhence::End(0)).unwrap_or(0);
        let mut raw = [0u8; 24];
        raw[0..8].copy_from_slice(&size.to_le_bytes());
        raw[8..16].copy_from_slice(&size.to_le_bytes());
        raw[16..20].copy_from_slice(&1u32.to_le_bytes());
        return if ops.copy_to_user(out_ptr, &raw).is_ok() {
            1
        } else {
            0
        };
    }
    0
}

fn rs_rtl_get_version(ops: &dyn SyscallHost, out_ptr: u64) -> u64 {
    if out_ptr == 0 {
        return 0xC000_000D; // STATUS_INVALID_PARAMETER
    }
    // Report Windows 10.0.19045 (`dwMajorVersion=10, dwMinorVersion=0, dwBuildNumber=19045`).
    let _ = write_user_u32(ops, out_ptr + 4, 10);
    let _ = write_user_u32(ops, out_ptr + 8, 0);
    let _ = write_user_u32(ops, out_ptr + 12, 19045);
    let _ = write_user_u32(ops, out_ptr + 16, 2); // VER_PLATFORM_WIN32_NT
    0 // STATUS_SUCCESS
}

fn rs_reg_get_value_w(
    ops: &dyn SyscallHost,
    _hkey: u64,
    _subkey_wptr: u64,
    _val_wptr: u64,
    _flags: u64,
    _user_rsp: u64,
) -> u64 {
    let _ = ops;
    2 // ERROR_FILE_NOT_FOUND
}

fn rs_is_proc_in_job(ops: &dyn SyscallHost, result_ptr: u64) -> u64 {
    if result_ptr != 0 {
        let _ = write_user_u32(ops, result_ptr, 0);
    }
    1
}

fn rs_get_system_metrics(index: u64) -> u64 {
    match index as i32 {
        0 | 78 => 640,  // SM_CXSCREEN / SM_CXVIRTUALSCREEN
        1 | 79 => 360,  // SM_CYSCREEN / SM_CYVIRTUALSCREEN
        67 => 0,        // SM_CLEANBOOT = normal boot
        80 => 1,        // SM_CMONITORS = 1
        _ => 0,
    }
}

fn rs_get_monitor_info_w(ops: &dyn SyscallHost, out_ptr: u64) -> u64 {
    if out_ptr == 0 {
        return 0;
    }
    // `MONITORINFO`: cbSize(0), rcMonitor(4..20), rcWork(20..36), dwFlags(36..40)
    let _ = write_user_u32(ops, out_ptr + 4, 0);
    let _ = write_user_u32(ops, out_ptr + 8, 0);
    let _ = write_user_u32(ops, out_ptr + 12, 640);
    let _ = write_user_u32(ops, out_ptr + 16, 360);
    let _ = write_user_u32(ops, out_ptr + 20, 0);
    let _ = write_user_u32(ops, out_ptr + 24, 0);
    let _ = write_user_u32(ops, out_ptr + 28, 640);
    let _ = write_user_u32(ops, out_ptr + 32, 336);
    let _ = write_user_u32(ops, out_ptr + 36, 1); // MONITORINFOF_PRIMARY
    1
}

fn rs_get_window_rect(ops: &dyn SyscallHost, out_ptr: u64) -> u64 {
    if out_ptr == 0 {
        return 0;
    }
    let _ = write_user_u32(ops, out_ptr, 0);
    let _ = write_user_u32(ops, out_ptr + 4, 0);
    let _ = write_user_u32(ops, out_ptr + 8, 640);
    let _ = write_user_u32(ops, out_ptr + 12, 360);
    1
}

fn rs_set_std_handle(ops: &dyn SyscallHost, std_id: u64, handle: u64) -> u64 {
    let Some(peb) = current_peb_vaddr(ops) else {
        return 0;
    };
    let Ok(params) = read_user_u64(ops, peb.wrapping_add(0x20)) else {
        return 0;
    };
    let off = match std_id as u32 {
        0xFFFF_FFF6 => 0x20u64, // STD_INPUT_HANDLE
        0xFFFF_FFF5 => 0x28u64, // STD_OUTPUT_HANDLE
        0xFFFF_FFF4 => 0x30u64, // STD_ERROR_HANDLE
        _ => return 0,
    };
    if write_user_u64(ops, params.wrapping_add(off), handle).is_ok() {
        1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_c_and_z_drives_and_rejects_unknown() {
        let mut buf = [0u8; 264];
        assert_eq!(
            translate_win_path("C:\\", Some("/c"), &mut buf).unwrap(),
            "/c"
        );
        assert_eq!(
            translate_win_path("C:\\Windows\\system.ini", Some("/"), &mut buf).unwrap(),
            "/c/Windows/system.ini"
        );
        assert_eq!(
            translate_win_path("\\??\\c:\\Temp\\win32.txt", Some("/"), &mut buf).unwrap(),
            "/c/Temp/win32.txt"
        );
        assert_eq!(
            translate_win_path("Z:\\boot\\limine\\limine.conf", Some("/c"), &mut buf).unwrap(),
            "/boot/limine/limine.conf"
        );
        assert_eq!(
            translate_win_path("\\??\\Z:\\tmp\\shared.txt", Some("/c"), &mut buf).unwrap(),
            "/tmp/shared.txt"
        );
        assert_eq!(
            translate_win_path("\\Windows\\System32", Some("/c/Temp"), &mut buf).unwrap(),
            "/c/Windows/System32"
        );
        assert_eq!(
            translate_win_path("\\boot\\roket-kernel", Some("/boot"), &mut buf).unwrap(),
            "/boot/roket-kernel"
        );
        assert_eq!(
            translate_win_path("notes.txt", Some("/c/Temp"), &mut buf).unwrap(),
            "notes.txt"
        );
        assert_eq!(
            translate_win_path("X:\\missing.txt", Some("/c"), &mut buf).unwrap_err(),
            HostError::NotFound
        );
    }

    #[test]
    fn converts_neutral_paths_to_dos_respecting_c_boundary() {
        let mut dos = [0u8; 260];
        let n = neutral_to_dos_path("/c", &mut dos).unwrap();
        assert_eq!(&dos[..n], b"C:\\");

        let n = neutral_to_dos_path("/c/Temp/sub", &mut dos).unwrap();
        assert_eq!(&dos[..n], b"C:\\Temp\\sub");

        let n = neutral_to_dos_path("/", &mut dos).unwrap();
        assert_eq!(&dos[..n], b"Z:\\");

        // `/config` must map to `Z:\config`, NEVER `C:\onfig`.
        let n = neutral_to_dos_path("/config", &mut dos).unwrap();
        assert_eq!(&dos[..n], b"Z:\\config");
    }

    #[test]
    fn phase2_abi_struct_layouts_match_win64() {
        assert_eq!(core::mem::size_of::<Win32FileAttributeData>(), 36);
        assert_eq!(core::mem::size_of::<Win32FindDataW>(), 592);
        assert_eq!(core::mem::offset_of!(Win32FindDataW, c_file_name), 44);
        assert_eq!(core::mem::size_of::<SystemInfo64>(), 48);
        assert_eq!(core::mem::offset_of!(SystemInfo64, dw_number_of_processors), 32);
    }

    #[test]
    fn phase4_console_abi_struct_layouts() {
        assert_eq!(core::mem::size_of::<WinInputRecord>(), 20);
        assert_eq!(core::mem::offset_of!(WinInputRecord, b_key_down), 4);
        assert_eq!(core::mem::offset_of!(WinInputRecord, u_char), 14);
        assert_eq!(core::mem::size_of::<WinConsoleCursorInfo>(), 8);
    }
}
