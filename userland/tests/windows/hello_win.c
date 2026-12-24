#include <stdint.h>
#include <stddef.h>

typedef uint32_t NTSTATUS;
typedef uint64_t HANDLE;

typedef struct _IO_STATUS_BLOCK {
    uint64_t Status;
    uint64_t Information;
} IO_STATUS_BLOCK;

typedef struct _UNICODE_STRING {
    uint16_t Length;
    uint16_t MaximumLength;
    uint32_t _pad;
    const uint16_t *Buffer;
} UNICODE_STRING;

typedef struct _OBJECT_ATTRIBUTES {
    uint32_t Length;
    uint32_t _pad0;
    HANDLE RootDirectory;
    const UNICODE_STRING *ObjectName;
    uint32_t Attributes;
    uint32_t _pad1;
    void *SecurityDescriptor;
    void *SecurityQualityOfService;
} OBJECT_ATTRIBUTES;

#define NT_CURRENT_PROCESS ((HANDLE)(int64_t)-1)
#define STDOUT_HANDLE      ((HANDLE)0x4)
#define STATUS_SUCCESS     ((NTSTATUS)0x00000000)
#define MEM_COMMIT         0x1000u
#define MEM_RESERVE        0x2000u
#define PAGE_READWRITE     0x04u

/* Real PE32+ IAT imports from ntdll.dll — resolved by roket-windows loader */
__declspec(dllimport) NTSTATUS NtReadFile(
    HANDLE FileHandle,
    HANDLE Event,
    void *ApcRoutine,
    void *ApcContext,
    IO_STATUS_BLOCK *IoStatusBlock,
    void *Buffer,
    uint32_t Length,
    void *ByteOffset,
    uint32_t *Key
);

__declspec(dllimport) NTSTATUS NtWriteFile(
    HANDLE FileHandle,
    HANDLE Event,
    void *ApcRoutine,
    void *ApcContext,
    IO_STATUS_BLOCK *IoStatusBlock,
    const void *Buffer,
    uint32_t Length,
    void *ByteOffset,
    uint32_t *Key
);

__declspec(dllimport) NTSTATUS NtOpenFile(
    HANDLE *FileHandle,
    uint32_t DesiredAccess,
    const OBJECT_ATTRIBUTES *ObjectAttributes,
    IO_STATUS_BLOCK *IoStatusBlock,
    uint32_t ShareAccess,
    uint32_t OpenOptions
);

__declspec(dllimport) NTSTATUS NtClose(HANDLE Handle);

__declspec(dllimport) NTSTATUS NtAllocateVirtualMemory(
    HANDLE ProcessHandle,
    void **BaseAddress,
    uint64_t ZeroBits,
    size_t *RegionSize,
    uint32_t AllocationType,
    uint32_t Protect
);

__declspec(dllimport) __attribute__((noreturn)) void NtTerminateProcess(
    HANDLE ProcessHandle,
    NTSTATUS ExitStatus
);

/* Static pointer forces an IMAGE_REL_BASED_DIR64 entry in .reloc */
static const char pass_msg_data[] =
    "[TEST:win-pe32+] PASS (reloc+iat+teb+peb+ntalloc+ntwrite+vfs)\n";
static const char * volatile relocated_msg_ptr = pass_msg_data;

static inline uint64_t read_gs_u64(uint32_t offset) {
    uint64_t val;
    __asm__ volatile ("movq %%gs:(%1), %0" : "=r"(val) : "r"((uint64_t)offset));
    return val;
}

static uint32_t c_strlen(const char *s) {
    uint32_t n = 0;
    while (s[n] != '\0') {
        n++;
    }
    return n;
}

static NTSTATUS run_win_tests(void) {
    /* 1. Clobber XMM7 with a distinct Windows pattern to prove FXSAVE/FXRSTOR isolation */
    uint64_t win_xmm = 0xDEADDEADCAFEBABEULL;
    uint64_t win_xmm_check = 0;
    __asm__ volatile (
        "movq %1, %%xmm7\n\t"
        "movq %%xmm7, %0\n\t"
        : "=r"(win_xmm_check)
        : "r"(win_xmm)
        : "xmm7"
    );
    if (win_xmm_check != win_xmm) {
        return 10;
    }

    /* 2. Verify TEB (gs:[0x30]), PEB (gs:[0x60]), and relocated ImageBaseAddress */
    uint64_t teb_self = read_gs_u64(0x30);
    uint64_t peb_ptr = read_gs_u64(0x60);
    if (teb_self == 0 || peb_ptr == 0) {
        return 1;
    }
    uint64_t image_base = *(volatile uint64_t *)(uintptr_t)(peb_ptr + 0x10);
    if (image_base != 0x0000000200000000ULL) {
        return 2;
    }
    /* Verify PEB->ProcessParameters (peb + 0x20) -> CommandLine (params + 0x70) */
    uint64_t proc_params = *(volatile uint64_t *)(uintptr_t)(peb_ptr + 0x20);
    if (proc_params == 0) {
        return 11;
    }
    const UNICODE_STRING *cmdline = (const UNICODE_STRING *)(uintptr_t)(proc_params + 0x70);
    if (cmdline->Length == 0 || cmdline->Buffer == NULL) {
        return 12;
    }

    /* 2. Test NtAllocateVirtualMemory via ntdll.dll IAT */
    void *base = NULL;
    size_t size = 4096;
    NTSTATUS st = NtAllocateVirtualMemory(
        NT_CURRENT_PROCESS,
        &base,
        0,
        &size,
        MEM_RESERVE | MEM_COMMIT,
        PAGE_READWRITE
    );
    if (st != STATUS_SUCCESS || base == NULL || size < 4096) {
        return 3;
    }

    volatile uint64_t *slot = (volatile uint64_t *)base;
    *slot = 0x57494E36344F4B21ULL;
    if (*slot != 0x57494E36344F4B21ULL) {
        return 4;
    }

    /* 3. Open and read \??\Z:\boot\limine\limine.conf (Unix root) and \??\C:\Windows\system.ini (/c) */
    static const uint16_t nt_path[] = u"\\??\\Z:\\boot\\limine\\limine.conf";
    UNICODE_STRING us = {
        (uint16_t)(sizeof(nt_path) - 2),
        (uint16_t)sizeof(nt_path),
        0,
        nt_path
    };
    OBJECT_ATTRIBUTES oa = {
        (uint32_t)sizeof(OBJECT_ATTRIBUTES),
        0,
        0,
        &us,
        0,
        0,
        NULL,
        NULL
    };
    HANDLE hfile = 0;
    IO_STATUS_BLOCK open_iosb = { 0, 0 };
    st = NtOpenFile(&hfile, 0x80000000u, &oa, &open_iosb, 1, 0);
    if (st != STATUS_SUCCESS || hfile == 0) {
        return 6;
    }

    char fbuf[128];
    IO_STATUS_BLOCK read_iosb = { 0, 0 };
    st = NtReadFile(hfile, 0, NULL, NULL, &read_iosb, fbuf, (uint32_t)sizeof(fbuf), NULL, NULL);
    if (st != STATUS_SUCCESS || read_iosb.Information == 0) {
        return 7;
    }

    int found_roket = 0;
    for (uint64_t i = 0; i + 5 <= read_iosb.Information; i++) {
        if (fbuf[i] == 'r' && fbuf[i + 1] == 'o' && fbuf[i + 2] == 'k'
            && fbuf[i + 3] == 'e' && fbuf[i + 4] == 't') {
            found_roket = 1;
            break;
        }
    }
    if (!found_roket) {
        return 8;
    }
    if (NtClose(hfile) != STATUS_SUCCESS) {
        return 9;
    }

    static const uint16_t c_ini_path[] = u"\\??\\C:\\Windows\\system.ini";
    UNICODE_STRING cus = {
        (uint16_t)(sizeof(c_ini_path) - 2),
        (uint16_t)sizeof(c_ini_path),
        0,
        c_ini_path
    };
    OBJECT_ATTRIBUTES coa = {
        (uint32_t)sizeof(OBJECT_ATTRIBUTES), 0, 0, &cus, 0, 0, NULL, NULL
    };
    HANDLE hini = 0;
    IO_STATUS_BLOCK ciosb = { 0, 0 };
    if (NtOpenFile(&hini, 0x80000000u, &coa, &ciosb, 1, 0) != STATUS_SUCCESS || hini == 0) {
        return 15;
    }
    char ibuf[64];
    IO_STATUS_BLOCK criosb = { 0, 0 };
    if (NtReadFile(hini, 0, NULL, NULL, &criosb, ibuf, (uint32_t)sizeof(ibuf), NULL, NULL) != STATUS_SUCCESS
        || criosb.Information < 7 || ibuf[0] != '[') {
        return 16;
    }
    NtClose(hini);

    /* 3b. If launched with "--hybrid" from Linux, read Z:\tmp\shared.txt and C:\Temp\HYBRID.TXT! */
    int has_hybrid = 0;
    uint32_t cmd_chars = cmdline->Length / 2;
    for (uint32_t i = 0; i + 8 <= cmd_chars; i++) {
        if (cmdline->Buffer[i] == '-' && cmdline->Buffer[i + 1] == '-'
            && cmdline->Buffer[i + 2] == 'h' && cmdline->Buffer[i + 7] == 'd') {
            has_hybrid = 1;
            break;
        }
    }
    if (has_hybrid) {
        static const uint16_t shared_nt_path[] = u"\\??\\Z:\\tmp\\shared.txt";
        UNICODE_STRING sus = {
            (uint16_t)(sizeof(shared_nt_path) - 2),
            (uint16_t)sizeof(shared_nt_path),
            0,
            shared_nt_path
        };
        OBJECT_ATTRIBUTES soa = {
            (uint32_t)sizeof(OBJECT_ATTRIBUTES), 0, 0, &sus, 0, 0, NULL, NULL
        };
        HANDLE hshared = 0;
        IO_STATUS_BLOCK siosb = { 0, 0 };
        if (NtOpenFile(&hshared, 0x80000000u, &soa, &siosb, 1, 0) != STATUS_SUCCESS || hshared == 0) {
            return 13;
        }
        char sbuf[32];
        IO_STATUS_BLOCK sriosb = { 0, 0 };
        if (NtReadFile(hshared, 0, NULL, NULL, &sriosb, sbuf, (uint32_t)sizeof(sbuf), NULL, NULL) != STATUS_SUCCESS
            || sriosb.Information != 17
            || sbuf[0] != 'f' || sbuf[5] != 'l' || sbuf[14] != 'w') {
            return 14;
        }
        NtClose(hshared);

        static const uint16_t c_hyb_path[] = u"\\??\\C:\\Temp\\HYBRID.TXT";
        UNICODE_STRING hus = {
            (uint16_t)(sizeof(c_hyb_path) - 2),
            (uint16_t)sizeof(c_hyb_path),
            0,
            c_hyb_path
        };
        OBJECT_ATTRIBUTES hoa = {
            (uint32_t)sizeof(OBJECT_ATTRIBUTES), 0, 0, &hus, 0, 0, NULL, NULL
        };
        HANDLE hhyb = 0;
        IO_STATUS_BLOCK hiosb = { 0, 0 };
        if (NtOpenFile(&hhyb, 0x80000000u, &hoa, &hiosb, 1, 0) != STATUS_SUCCESS || hhyb == 0) {
            return 17;
        }
        char hbuf[32];
        IO_STATUS_BLOCK hriosb = { 0, 0 };
        if (NtReadFile(hhyb, 0, NULL, NULL, &hriosb, hbuf, (uint32_t)sizeof(hbuf), NULL, NULL) != STATUS_SUCCESS
            || hriosb.Information != 17 || hbuf[0] != 'u' || hbuf[5] != 'c') {
            return 18;
        }
        NtClose(hhyb);

        /* Verify Linux execve envp ("ROKET_CROSS_ENV=linux-to-win-ok") arrived in PEB->ProcessParameters->Environment (+0x80)! */
        const uint16_t *env_w = *(const uint16_t * const *)(uintptr_t)(proc_params + 0x80);
        if (env_w == NULL || env_w[0] != 'R' || env_w[15] != '=' || env_w[16] != 'l') {
            return 19;
        }
    }

    /* 4. Emit PASS marker using relocated pointer + NtWriteFile via IAT */
    const char *msg = relocated_msg_ptr;
    uint32_t len = c_strlen(msg);
    IO_STATUS_BLOCK iosb = { 0, 0 };
    st = NtWriteFile(STDOUT_HANDLE, 0, NULL, NULL, &iosb, msg, len, NULL, NULL);
    if (st != STATUS_SUCCESS || iosb.Information != len) {
        return 5;
    }

    return STATUS_SUCCESS;
}

__attribute__((used)) static void win_main(void) {
    NTSTATUS status = run_win_tests();
    NtTerminateProcess(NT_CURRENT_PROCESS, status);
}

__attribute__((naked)) void _start(void) {
    __asm__ volatile (
        "andq $-16, %rsp\n\t"
        "subq $32, %rsp\n\t"
        "call win_main\n\t"
        "ud2\n\t"
    );
}
