#include <stdint.h>
#include <stddef.h>

#define BSD_SYSCALL(nr) (0x2000000ULL | (uint64_t)(nr))

/* Mutable __DATA and zero-initialized .bss globals to test multi-segment Mach-O W^X */
static uint64_t g_data_magic = 0xCAFEBABE12345678ULL;
static uint64_t g_bss_counter;

/* Non-lazy symbol pointer (__DATA,__got) bound via LC_LOAD_DYLIB -> /boot/libroket.dylib! */
__attribute__((section(".macho_got"), used))
uint64_t (* volatile __got_roket_dylib_compute)(uint64_t, uint64_t) = 0;

typedef struct {
    uint64_t rax;
    uint64_t rdx;
    int      err;
} darwin_ret_t;

static inline darwin_ret_t bsd_call4(uint64_t nr, uint64_t a0, uint64_t a1, uint64_t a2, uint64_t a3) {
    darwin_ret_t out;
    uint8_t cf = 0;
    register uint64_t r10 __asm__("r10") = a3;
    __asm__ volatile (
        "syscall\n\t"
        "setc %2"
        : "=a"(out.rax), "=d"(out.rdx), "=r"(cf)
        : "a"(BSD_SYSCALL(nr)), "D"(a0), "S"(a1), "d"(a2), "r"(r10)
        : "rcx", "r11", "memory"
    );
    out.err = (int)cf;
    return out;
}

static __attribute__((noreturn)) void bsd_exit(int code) {
    bsd_call4(1, (uint64_t)code, 0, 0, 0);
    __builtin_unreachable();
}

/* Darwin struct stat64 (144 bytes, xnu/bsd/sys/stat.h) */
typedef struct {
    int32_t  st_dev;
    uint16_t st_mode;
    uint16_t st_nlink;
    uint64_t st_ino;
    uint32_t st_uid;
    uint32_t st_gid;
    int32_t  st_rdev;
    uint32_t _pad0;
    uint8_t  st_times[64];
    int64_t  st_size;
    int64_t  st_blocks;
    int32_t  st_blksize;
    uint32_t st_flags;
    uint32_t st_gen;
    int32_t  st_lspare;
    int64_t  st_qspare[2];
} darwin_stat64_t;

__attribute__((used)) static void mac_c_main(void) {
    /* 1. Verify __DATA and .bss segments are writable and properly initialized */
    if (g_data_magic != 0xCAFEBABE12345678ULL || g_bss_counter != 0) bsd_exit(1);
    g_data_magic ^= 0x1111111111111111ULL;
    g_bss_counter = 42;
    if (g_bss_counter != 42) bsd_exit(2);

    /* 2. stat64(338) on directory "/boot" and file "/boot/limine/limine.conf" */
    darwin_stat64_t st;
    darwin_ret_t r = bsd_call4(338, (uint64_t)(uintptr_t)"/boot", (uint64_t)(uintptr_t)&st, 0, 0);
    if (r.err || (st.st_mode & 0170000) != 0040000) bsd_exit(3); /* S_IFDIR */

    r = bsd_call4(338, (uint64_t)(uintptr_t)"/boot/limine/limine.conf", (uint64_t)(uintptr_t)&st, 0, 0);
    if (r.err || (st.st_mode & 0170000) != 0100000 || st.st_size < 20) bsd_exit(4);
    int64_t expected_size = st.st_size;

    /* 3. open(5) + fstat64(339) + lseek(199) + read(3) + close(6) */
    darwin_ret_t fd_r = bsd_call4(5, (uint64_t)(uintptr_t)"/boot/limine/limine.conf", 0, 0, 0);
    if (fd_r.err) bsd_exit(5);
    uint64_t fd = fd_r.rax;

    darwin_stat64_t fst;
    r = bsd_call4(339, fd, (uint64_t)(uintptr_t)&fst, 0, 0);
    if (r.err || fst.st_size != expected_size) bsd_exit(6);

    /* SEEK_END (2) -> file size, then SEEK_SET (0) to offset 9 ("0\nserial:") */
    r = bsd_call4(199, fd, 0, 2, 0);
    if (r.err || (int64_t)r.rax != expected_size) bsd_exit(7);
    r = bsd_call4(199, fd, 9, 0, 0);
    if (r.err || r.rax != 9) bsd_exit(8);

    char snippet[8];
    r = bsd_call4(3, fd, (uint64_t)(uintptr_t)snippet, sizeof(snippet), 0);
    if (r.err || r.rax < 4 || snippet[0] != '0') bsd_exit(9);
    bsd_call4(6, fd, 0, 0, 0);

    /* 4. Darwin fork(2) (verifying RDX == 1 in child!) + cross-ABI execve(59) + wait4(7) */
    darwin_ret_t fk = bsd_call4(2, 0, 0, 0, 0);
    if (fk.err) bsd_exit(10);
    if (fk.rdx == 1) {
        /* Child process: launch /bin/hello.elf (Linux ELF64) from a macOS Mach-O process! */
        const char *child_path = "/bin/hello.elf";
        const char *child_argv[2] = { child_path, NULL };
        bsd_call4(59, (uint64_t)(uintptr_t)child_path, (uint64_t)(uintptr_t)child_argv, 0, 0);
        bsd_exit(99);
    }
    if (fk.rax == 0) bsd_exit(11);
    int32_t wstatus = -1;
    r = bsd_call4(7, fk.rax, (uint64_t)(uintptr_t)&wstatus, 0, 0);
    if (r.err || r.rax != fk.rax || ((wstatus >> 8) & 0xFF) != 0) bsd_exit(12);

    /* 5. Darwin BSD TCP SOCK_STREAM(1) connect(98) + write(4) + read(3) to 10.0.2.100:80 */
    darwin_ret_t ts = bsd_call4(97, 2, 1, 6, 0); /* AF_INET=2, SOCK_STREAM=1, IPPROTO_TCP=6 */
    if (ts.err) bsd_exit(13);
    uint8_t http_sa[16] = { 16, 2, 0, 80, 10, 0, 2, 100, 0,0,0,0,0,0,0,0 };
    r = bsd_call4(98, ts.rax, (uint64_t)(uintptr_t)http_sa, 16, 0);
    if (r.err) bsd_exit(14);
    const char req[] = "GET / HTTP/1.0\r\n\r\n";
    r = bsd_call4(4, ts.rax, (uint64_t)(uintptr_t)req, sizeof(req) - 1, 0);
    if (r.err) bsd_exit(15);
    char http_rx[96];
    r = bsd_call4(3, ts.rax, (uint64_t)(uintptr_t)http_rx, sizeof(http_rx), 0);
    if (r.err || r.rax < 12 || http_rx[0] != 'H' || http_rx[9] != '2') bsd_exit(16);
    bsd_call4(6, ts.rax, 0, 0, 0);

    /* 6. Invoke dynamically linked /boot/libroket.dylib function via __DATA,__got! */
    if (__got_roket_dylib_compute == NULL || __got_roket_dylib_compute(7, 8) != 7708ULL) {
        bsd_exit(17);
    }

    const char msg[] = "[TEST:macos-c] PASS (c-macho64+dylib+data-bss+stat64+lseek+tcp-http+fork-exec-linux)\n";
    bsd_call4(4, 1, (uint64_t)(uintptr_t)msg, sizeof(msg) - 1, 0);
    bsd_exit(0);
}

__attribute__((naked)) void _start(void) {
    __asm__ volatile (
        "andq $-16, %rsp\n\t"
        "call mac_c_main\n\t"
        "ud2\n\t"
    );
}
