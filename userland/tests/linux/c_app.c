#include <stdint.h>
#include <stddef.h>

struct iovec {
    const void *iov_base;
    size_t iov_len;
};

static inline long syscall3(long nr, long a0, long a1, long a2) {
    long ret;
    __asm__ volatile (
        "syscall"
        : "=a"(ret)
        : "a"(nr), "D"(a0), "S"(a1), "d"(a2)
        : "rcx", "r11", "memory"
    );
    return ret;
}

static inline long syscall6(long nr, long a0, long a1, long a2, long a3, long a4, long a5) {
    long ret;
    register long r10 __asm__("r10") = a3;
    register long r8  __asm__("r8")  = a4;
    register long r9  __asm__("r9")  = a5;
    __asm__ volatile (
        "syscall"
        : "=a"(ret)
        : "a"(nr), "D"(a0), "S"(a1), "d"(a2), "r"(r10), "r"(r8), "r"(r9)
        : "rcx", "r11", "memory"
    );
    return ret;
}

static __attribute__((noreturn)) void sys_exit_group(int code) {
    syscall3(231, code, 0, 0);
    __builtin_unreachable();
}

static size_t c_strlen(const char *s) {
    size_t n = 0;
    while (s[n] != '\0') {
        n++;
    }
    return n;
}

/* Demand-paged 96 KiB stack test:
 * Touches 24 x 4 KiB pages on the Ring 3 stack (faulting ~20+ pages via #PF)
 * and reads directly from VFS into an untouched deep stack page (uaccess fault-in). */
static __attribute__((noinline)) int test_demand_stack_96k(void) {
    uint8_t deep_probe[16];
    volatile uint8_t big_stack[96 * 1024];

    /* First test kernel copy_to_user (`read`) directly into an untouched page ~56 KiB down the stack! */
    long fd = syscall6(257, -100, (long)(uintptr_t)"/etc/os-release", 0, 0, 0, 0);
    if (fd < 3) return 101;
    long n = syscall3(0, fd, (long)(uintptr_t)&big_stack[4096 * 10], 16);
    syscall3(3, fd, 0, 0);
    for (int i = 0; i < 16; i++) deep_probe[i] = big_stack[4096 * 10 + i];
    if (n < 5 || deep_probe[0] != 'N') return 102;

    /* Stride across all 24 pages of the 96 KiB stack buffer downward and upward */
    for (size_t off = 0; off < sizeof(big_stack); off += 4096) {
        big_stack[off] = (uint8_t)((off >> 12) ^ 0xA5U);
        big_stack[off + 4095] = (uint8_t)((off >> 12) ^ 0x5AU);
    }
    uint32_t acc = 0;
    for (size_t off = 0; off < sizeof(big_stack); off += 4096) {
        uint8_t e0 = (uint8_t)((off >> 12) ^ 0xA5U);
        uint8_t e1 = (uint8_t)((off >> 12) ^ 0x5AU);
        if (big_stack[off] != e0 || big_stack[off + 4095] != e1) {
            return 103;
        }
        acc += big_stack[off];
    }
    return (acc != 0) ? 0 : 104;
}

/* Raw Linux x86_64 `clone(56)` thread launcher:
 * Places `(fn, arg)` at the top of `child_stack_top` (16-byte aligned), invokes
 * `SYS_clone (56)` with `(RDI=flags, RSI=newsp, RDX=ptid, R10=ctid, R8=tls)`,
 * runs `fn(arg)` in the child, and terminates ONLY the child thread via `SYS_exit (60)`. */
static long roket_clone_thread(
    int (*fn)(void *),
    void *arg,
    void *child_stack_top,
    uint64_t flags,
    int32_t *parent_tid,
    int32_t *child_tid,
    uint64_t tls
) {
    uint64_t *sp = (uint64_t *)((uintptr_t)child_stack_top & ~15ULL);
    *(--sp) = (uint64_t)(uintptr_t)arg;
    *(--sp) = (uint64_t)(uintptr_t)fn;

    long ret;
    register int32_t *r10_ctid __asm__("r10") = child_tid;
    register uint64_t r8_tls   __asm__("r8")  = tls;
    __asm__ volatile (
        "movl $56, %%eax\n\t"
        "syscall\n\t"
        "testq %%rax, %%rax\n\t"
        "jnz 1f\n\t"
        "xorl %%ebp, %%ebp\n\t"
        "popq %%rax\n\t"
        "popq %%rdi\n\t"
        "call *%%rax\n\t"
        "movl %%eax, %%edi\n\t"
        "movl $60, %%eax\n\t"
        "syscall\n\t"
        "ud2\n\t"
        "1:\n\t"
        : "=a"(ret)
        : "D"(flags), "S"(sp), "d"(parent_tid), "r"(r10_ctid), "r"(r8_tls)
        : "rcx", "r11", "memory"
    );
    return ret;
}

static volatile int g_sigusr1_seen = 0;
static volatile int g_sigsegv_recovered = 0;

__attribute__((naked)) static void roket_sigrestorer(void) {
    __asm__ volatile (
        "movl $15, %eax\n\t"
        "syscall\n\t"
        "ud2\n\t"
    );
}

static void sigusr1_handler(int sig, void *si_raw, void *uc_raw) {
    (void)si_raw;
    (void)uc_raw;
    if (sig == 10) {
        g_sigusr1_seen = 10;
    }
}

static void sigsegv_recover_handler(int sig, void *si_raw, void *uc_raw) {
    uint8_t *si = (uint8_t *)si_raw;
    uint8_t *uc = (uint8_t *)uc_raw;
    uint64_t fault_addr = *(uint64_t *)(si + 16);
    if (sig == 11 && fault_addr == 0xDEAD0000ULL) {
        /* Advance saved REG_RIP (index 16 in uc_mcontext @ uc + 40) past 6-byte `movl $1, (%rax)` */
        uint64_t *rip_slot = (uint64_t *)(uc + 40 + 16 * 8);
        *rip_slot += 6;
        g_sigsegv_recovered = 1;
    }
}

struct roket_k_sigaction {
    uint64_t sa_handler;
    uint64_t sa_flags;
    uint64_t sa_restorer;
    uint64_t sa_mask;
};

struct linux_thread_arg {
    uint64_t self_tls_ptr;
    uint64_t expected_tls_magic;
    long main_pid;
    volatile uint32_t *shared_counter;
    volatile int32_t *own_ctid;
    volatile int32_t error_code;
};

static int linux_worker_fn(void *raw) {
    struct linux_thread_arg *ctx = (struct linux_thread_arg *)raw;
    /* Verify per-thread FS_BASE (`%fs:0`) matches `self_tls_ptr` configured by CLONE_SETTLS! */
    uint64_t fs0 = 0;
    uint64_t fs8 = 0;
    __asm__ volatile (
        "movq %%fs:0, %0\n\t"
        "movq %%fs:8, %1\n\t"
        : "=r"(fs0), "=r"(fs8)
    );
    if (fs0 != ctx->self_tls_ptr || fs8 != ctx->expected_tls_magic) {
        ctx->error_code = 1;
        return 1;
    }
    long pid = syscall3(39, 0, 0, 0);  /* SYS_getpid */
    long tid = syscall3(186, 0, 0, 0); /* SYS_gettid */
    if (pid != ctx->main_pid || tid == ctx->main_pid || tid != (long)(*ctx->own_ctid)) {
        ctx->error_code = 2;
        return 2;
    }
    for (int i = 0; i < 1000; i++) {
        __atomic_fetch_add(ctx->shared_counter, 1U, __ATOMIC_SEQ_CST);
        if (i == 500) {
            int64_t brief[2] = { 0, 5000000 }; /* 5 ms sleep to interleave both threads */
            syscall3(35, (long)(uintptr_t)brief, 0, 0);
        }
    }
    return 0;
}

static int run_c_tests(void) {
    /* 1. Verify SSE2 floating-point arithmetic + XMM7 preservation across Ring 3 timer preemption */
    volatile double a = 1.5;
    volatile double b = 4.0;
    volatile double c = 36.0;
    double res = (a * b) + c;
    if ((int)res != 42) {
        return 1;
    }

    uint64_t xmm_in = 0x13572468ACE0BDF1ULL;
    uint64_t xmm_out = 0;
    __asm__ volatile (
        "movq %1, %%xmm7\n\t"
        "movq $40000000, %%rcx\n\t"
        "1:\n\t"
        "decq %%rcx\n\t"
        "jnz 1b\n\t"
        "movq %%xmm7, %0\n\t"
        : "=r"(xmm_out)
        : "r"(xmm_in)
        : "rcx", "xmm7"
    );
    if (xmm_out != xmm_in) {
        return 10;
    }

    /* 2. Allocate 4 KiB via sys_mmap(MAP_PRIVATE | MAP_ANONYMOUS), compute checksum, munmap */
    long mapped = syscall6(9, 0, 4096, 3, 0x22, -1, 0);
    if (mapped <= 0) {
        return 2;
    }

    uint64_t *arr = (uint64_t *)(uintptr_t)mapped;
    uint64_t sum = 0;
    for (uint64_t i = 0; i < 256; i++) {
        arr[i] = i * 3 + 1;
    }
    for (uint64_t i = 0; i < 256; i++) {
        sum += arr[i];
    }
    /* sum_{i=0..255} (3i + 1) = 3 * (255*256/2) + 256 = 97920 + 256 = 98176 */
    if (sum != 98176) {
        return 3;
    }

    /* Test mprotect (10): downgrade RW page to PROT_READ (1) and read back */
    if (syscall3(10, mapped, 4096, 1) != 0) {
        return 24;
    }
    if (arr[0] != 1) {
        return 25;
    }

    if (syscall3(11, mapped, 4096, 0) != 0) {
        return 4;
    }

    /* 3. Open and read /boot/limine/limine.conf from shared FAT32 VFS via openat/read/close */
    const char *cfg_path = "/boot/limine/limine.conf";
    long fd = syscall6(257, -100, (long)(uintptr_t)cfg_path, 0, 0, 0, 0);
    if (fd < 3) {
        return 6;
    }
    char fbuf[128];
    long nread = syscall3(0, fd, (long)(uintptr_t)fbuf, sizeof(fbuf));
    if (nread <= 0) {
        return 7;
    }
    int found_roket = 0;
    for (long i = 0; i + 5 <= nread; i++) {
        if (fbuf[i] == 'r' && fbuf[i + 1] == 'o' && fbuf[i + 2] == 'k'
            && fbuf[i + 3] == 'e' && fbuf[i + 4] == 't') {
            found_roket = 1;
            break;
        }
    }
    if (!found_roket) {
        return 8;
    }

    /* 3b. Test fstat (5) + lseek (8) on open file descriptor */
    uint8_t statbuf[144];
    if (syscall3(5, fd, (long)(uintptr_t)statbuf, 0) != 0) {
        return 11;
    }
    int64_t st_size = *(int64_t *)(statbuf + 48);
    if (st_size != nread) {
        return 12;
    }
    if (syscall3(8, fd, 0, 0) != 0) { /* SEEK_SET(0) */
        return 13;
    }
    if (syscall3(8, fd, 0, 2) != st_size) { /* SEEK_END(0) */
        return 14;
    }
    if (syscall3(3, fd, 0, 0) != 0) {
        return 9;
    }

    /* 3c. Test uname (63), getcwd (79), clock_gettime (228), getrandom (318) */
    char uts[390];
    if (syscall3(63, (long)(uintptr_t)uts, 0, 0) != 0) {
        return 15;
    }
    if (uts[0] != 'L' || uts[1] != 'i' || uts[2] != 'n') {
        return 16;
    }
    char cwd[16];
    if (syscall3(79, (long)(uintptr_t)cwd, sizeof(cwd), 0) < 2 || cwd[0] != '/') {
        return 17;
    }
    int64_t ts[2] = { -1, -1 };
    if (syscall3(228, 1, (long)(uintptr_t)ts, 0) != 0 || (ts[0] == 0 && ts[1] == 0)) {
        return 18;
    }
    uint64_t rnd = 0;
    if (syscall3(318, (long)(uintptr_t)&rnd, sizeof(rnd), 0) != 8 || rnd == 0) {
        return 19;
    }

    /* 3c2. Test libc startup syscalls: ioctl (16), newfstatat (262), set_robust_list (273), prlimit64 (302) */
    /* TCGETS on stdout (console): valid termios (36-byte kernel struct). */
    uint8_t tio[36];
    if (syscall3(16, 1, 0x5401, (long)(uintptr_t)tio) != 0) {
        return 28;
    }
    /* TIOCGWINSZ: non-zero rows/cols. */
    uint16_t wsz[4] = { 0, 0, 0, 0 };
    if (syscall3(16, 1, 0x5413, (long)(uintptr_t)wsz) != 0 || wsz[0] == 0 || wsz[1] == 0) {
        return 28;
    }
    /* TCGETS with NULL arg must fault (-EFAULT), like a real kernel. */
    if (syscall3(16, 1, 0x5401, 0) != -14) { /* -EFAULT */
        return 28;
    }
    /* TCSETS round-trip: raw then cooked restore. */
    {
        uint8_t raw_tio[36] = {0};
        /* c_lflag at offset 12: clear ICANON(0x2)|ECHO(0x8) => raw. */
        raw_tio[12] = 0;
        if (syscall3(16, 1, 0x5402, (long)(uintptr_t)raw_tio) != 0) {
            return 28;
        }
        uint8_t chk[36];
        if (syscall3(16, 1, 0x5401, (long)(uintptr_t)chk) != 0) {
            return 28;
        }
        if ((chk[12] & 0x2) != 0 || (chk[12] & 0x8) != 0) {
            return 28; /* ICANON|ECHO must be clear in raw mode */
        }
        uint8_t cooked_tio[36] = {0};
        cooked_tio[12] = 0x2 | 0x8; /* ICANON|ECHO */
        if (syscall3(16, 1, 0x5402, (long)(uintptr_t)cooked_tio) != 0) {
            return 28;
        }
    }
    uint8_t st2[144];
    if (syscall6(262, -100, (long)(uintptr_t)cfg_path, (long)(uintptr_t)st2, 0, 0, 0) != 0) {
        return 29;
    }
    if (syscall3(273, 0, 24, 0) != 0) {
        return 30;
    }
    uint64_t rlim[2] = { 0, 0 };
    if (syscall6(302, 0, 7, 0, (long)(uintptr_t)rlim, 0, 0) != 0 || rlim[0] != 256) {
        return 31;
    }

    /* 3d. Test pipe2 (293) + dup2 (33) */
    int32_t pfds[2] = { -1, -1 };
    if (syscall3(293, (long)(uintptr_t)pfds, 0, 0) != 0) {
        return 20;
    }
    if (syscall3(33, pfds[1], 10, 0) != 10) {
        return 21;
    }
    if (syscall3(1, 10, (long)(uintptr_t)"pipeok", 6) != 6) {
        return 22;
    }
    char pbuf[8];
    if (syscall3(0, pfds[0], (long)(uintptr_t)pbuf, 6) != 6 || pbuf[0] != 'p' || pbuf[5] != 'k') {
        return 23;
    }
    syscall3(3, pfds[0], 0, 0);
    syscall3(3, pfds[1], 0, 0);
    syscall3(3, 10, 0, 0);

    /* 3e. Verify DevFs (/dev/null, /dev/zero), TmpFs (/tmp/shared.txt) and /c/Temp/HYBRID.TXT,
     * then fork + execve Windows to read both Z:\tmp\shared.txt and C:\Temp\HYBRID.TXT! */
    long nfd = syscall6(257, -100, (long)(uintptr_t)"/dev/null", 2, 0, 0, 0);
    if (nfd < 3) return 56;
    char zbuf[8] = { 1, 2, 3, 4, 5, 6, 7, 8 };
    if (syscall3(1, nfd, (long)(uintptr_t)zbuf, 8) != 8) return 57;
    if (syscall3(0, nfd, (long)(uintptr_t)zbuf, 8) != 0) return 58;
    syscall3(3, nfd, 0, 0);

    long zfd = syscall6(257, -100, (long)(uintptr_t)"/dev/zero", 0, 0, 0, 0);
    if (zfd < 3) return 59;
    if (syscall3(0, zfd, (long)(uintptr_t)zbuf, 8) != 8 || zbuf[0] != 0 || zbuf[7] != 0) return 60;
    syscall3(3, zfd, 0, 0);

    const char *shared_path = "/tmp/shared.txt";
    const char *shared_msg = "from-linux-to-win";
    long sfd = syscall6(257, -100, (long)(uintptr_t)shared_path, 0x241, 0644, 0, 0);
    if (sfd < 3) {
        return 32;
    }
    if (syscall3(1, sfd, (long)(uintptr_t)shared_msg, 17) != 17) {
        return 33;
    }
    syscall3(3, sfd, 0, 0);

    const char *c_hyb_path = "/c/Temp/HYBRID.TXT";
    const char *c_hyb_msg = "unix-c-drive-sync";
    long cfd = syscall6(257, -100, (long)(uintptr_t)c_hyb_path, 0x241, 0644, 0, 0);
    if (cfd < 3) return 61;
    if (syscall3(1, cfd, (long)(uintptr_t)c_hyb_msg, 17) != 17) return 62;
    syscall3(3, cfd, 0, 0);

    /* Test VFAT LFN creation + ftruncate(77) + renameat2(316, RENAME_NOREPLACE=1) + rename(82) + truncate(76) */
    const char *lfn_stage = "/c/Temp/linux_installer_stage.json.tmp";
    const char *lfn_final = "/c/Temp/linux_installer_config.json";
    long lfd = syscall6(257, -100, (long)(uintptr_t)lfn_stage, 0x242, 0644, 0, 0); /* O_RDWR|O_CREAT|O_TRUNC */
    if (lfd < 3) return 63;
    if (syscall3(1, lfd, (long)(uintptr_t)"roket-lfn-ok-TRAILING-JUNK", 26) != 26) return 64;
    if (syscall3(77, lfd, 12, 0) != 0) return 65; /* ftruncate -> "roket-lfn-ok" (12 bytes) */
    syscall3(3, lfd, 0, 0);

    /* renameat2 with RENAME_NOREPLACE(1) onto existing HYBRID.TXT must fail with -EEXIST (-17) */
    if (syscall6(316, -100, (long)(uintptr_t)lfn_stage, -100, (long)(uintptr_t)c_hyb_path, 1, 0) != -17) {
        return 66;
    }
    /* Atomic POSIX rename(82) to final VFAT LFN filename */
    if (syscall3(82, (long)(uintptr_t)lfn_stage, (long)(uintptr_t)lfn_final, 0) != 0) return 67;
    uint8_t lfn_st[144];
    if (syscall3(4, (long)(uintptr_t)lfn_final, (long)(uintptr_t)lfn_st, 0) != 0) return 68;
    if (*(int64_t *)(lfn_st + 48) != 12) return 69;
    /* truncate(76) by path extending to 16 bytes, then back to 12 bytes */
    if (syscall3(76, (long)(uintptr_t)lfn_final, 16, 0) != 0) return 70;
    if (syscall3(4, (long)(uintptr_t)lfn_final, (long)(uintptr_t)lfn_st, 0) != 0 || *(int64_t *)(lfn_st + 48) != 16) return 71;
    if (syscall3(76, (long)(uintptr_t)lfn_final, 12, 0) != 0) return 72;

    /* Test traditional POSIX dup(32), mkdir(83), unlink(87 -> -EISDIR), rmdir(84 -> -ENOTDIR) */
    if (syscall3(83, (long)(uintptr_t)"/tmp/linux_dir_ops", 0755, 0) != 0) return 73;
    if (syscall3(87, (long)(uintptr_t)"/tmp/linux_dir_ops", 0, 0) != -21) return 74; /* -EISDIR */
    if (syscall3(84, (long)(uintptr_t)shared_path, 0, 0) != -20) return 75;          /* -ENOTDIR */
    if (syscall3(84, (long)(uintptr_t)"/tmp/linux_dir_ops", 0, 0) != 0) return 76;

    long ro_fd = syscall6(257, -100, (long)(uintptr_t)shared_path, 0, 0, 0, 0);
    if (ro_fd < 3) return 77;
    long dup_fd = syscall3(32, ro_fd, 0, 0);
    if (dup_fd < 3 || dup_fd == ro_fd) return 78;
    syscall3(3, ro_fd, 0, 0);
    char dbuf[8];
    if (syscall3(0, dup_fd, (long)(uintptr_t)dbuf, 4) != 4 || dbuf[0] != 'f') return 79;
    syscall3(3, dup_fd, 0, 0);

    /* Cross-personality hybrid test: Linux fork() -> child execve("/c/Windows/System32/hello_win.exe", "--hybrid", envp) */
    long child_pid = syscall3(57, 0, 0, 0);
    if (child_pid < 0) {
        return 26;
    }
    if (child_pid == 0) {
        const char *win_path = "/c/Windows/System32/hello_win.exe";
        const char *win_argv[3] = { win_path, "--hybrid", NULL };
        const char *win_envp[2] = { "ROKET_CROSS_ENV=linux-to-win-ok", NULL };
        syscall3(59, (long)(uintptr_t)win_path, (long)(uintptr_t)win_argv, (long)(uintptr_t)win_envp);
        sys_exit_group(99);
    }
    int32_t wstatus = -1;
    long waited = syscall6(61, child_pid, (long)(uintptr_t)&wstatus, 0, 0, 0, 0);
    if (waited != child_pid || ((wstatus >> 8) & 0xFF) != 0) {
        return 27;
    }

    /* 3e. Deeper POSIX syscalls: stat(4), access(21), nanosleep(35), poll(7), signals(13/14/62) */
    uint8_t dir_st[144];
    if (syscall3(4, (long)(uintptr_t)"/boot", (long)(uintptr_t)dir_st, 0) != 0) {
        return 40;
    }
    uint32_t dir_mode = *(uint32_t *)(dir_st + 24);
    if ((dir_mode & 0170000) != 0040000) { /* S_IFDIR */
        return 41;
    }
    if (syscall3(21, (long)(uintptr_t)"/etc/os-release", 0, 0) != 0) {
        return 42;
    }
    if (syscall3(21, (long)(uintptr_t)"/boot/does_not_exist.xyz", 0, 0) >= 0) {
        return 43;
    }

    /* nanosleep 15 ms and verify CLOCK_MONOTONIC advances */
    int64_t ts_before[2] = {0, 0};
    int64_t ts_after[2] = {0, 0};
    int64_t sleep_req[2] = {0, 15000000};
    if (syscall3(228, 1, (long)(uintptr_t)ts_before, 0) != 0) return 44;
    if (syscall3(35, (long)(uintptr_t)sleep_req, 0, 0) != 0) return 45;
    if (syscall3(228, 1, (long)(uintptr_t)ts_after, 0) != 0) return 46;
    int64_t ns0 = ts_before[0] * 1000000000LL + ts_before[1];
    int64_t ns1 = ts_after[0] * 1000000000LL + ts_after[1];
    if (ns1 <= ns0) return 47;

    /* pipe2 + poll(POLLIN|POLLOUT) */
    int32_t pipe_fds[2] = {-1, -1};
    if (syscall3(293, (long)(uintptr_t)pipe_fds, 0, 0) != 0) return 48;
    struct { int32_t fd; int16_t events; int16_t revents; } poll_items[2] = {
        { pipe_fds[0], 1, 0 }, /* POLLIN on empty read end -> not ready */
        { pipe_fds[1], 4, 0 }, /* POLLOUT on write end -> ready */
    };
    if (syscall3(7, (long)(uintptr_t)poll_items, 2, 0) != 1 || poll_items[1].revents != 4) return 49;
    if (syscall3(1, pipe_fds[1], (long)(uintptr_t)"ok", 2) != 2) return 50;
    if (syscall3(7, (long)(uintptr_t)poll_items, 1, 0) != 1 || poll_items[0].revents != 1) return 51;
    syscall3(3, pipe_fds[0], 0, 0);
    syscall3(3, pipe_fds[1], 0, 0);

    /* rt_sigprocmask(14), rt_sigaction(13), kill(getpid(), 0) */
    uint64_t mask_set = (1ULL << 13); /* SIGPIPE */
    uint64_t mask_old = 0;
    if (syscall6(14, 0, (long)(uintptr_t)&mask_set, 0, 8, 0, 0) != 0) return 52;
    if (syscall6(14, 0, 0, (long)(uintptr_t)&mask_old, 8, 0, 0) != 0 || mask_old != mask_set) return 53;
    if (syscall6(13, 15, 0, 0, 8, 0, 0) != 0) return 54; /* SIGTERM query */
    long my_pid = syscall3(39, 0, 0, 0);
    if (syscall3(62, my_pid, 0, 0) != 0) return 55;

    /* 3f. Fase 5: pipe(22), dup3(292), fcntl(72: F_GETFD/F_SETFD/F_DUPFD_CLOEXEC/F_GETFL/F_SETFL),
     *     blocking pipe across fork() with true EOF + -EPIPE, and futex(202)! */
    int32_t p5[2] = { -1, -1 };
    if (syscall3(22, (long)(uintptr_t)p5, 0, 0) != 0) return 80; /* SYS_pipe(22) */
    if (syscall3(292, p5[0], p5[0], 0) != -22) return 81;         /* dup3(old==new) -> -EINVAL */
    if (syscall3(72, p5[0], 1, 0) != 0) return 82;                /* F_GETFD == 0 */
    if (syscall3(72, p5[0], 2, 1) != 0) return 83;                /* F_SETFD(FD_CLOEXEC) */
    if (syscall3(72, p5[0], 1, 0) != 1) return 84;                /* F_GETFD == 1 */
    long hi_fd = syscall3(72, p5[0], 1030, 14);                   /* F_DUPFD_CLOEXEC >= 14 */
    if (hi_fd < 14 || syscall3(72, hi_fd, 1, 0) != 1) return 85;
    syscall3(3, hi_fd, 0, 0);

    /* F_SETFL(O_NONBLOCK=0x800) -> empty read returns -EAGAIN (-11), then restore blocking */
    if (syscall3(72, p5[0], 4, 0x800) != 0) return 86;
    if ((syscall3(72, p5[0], 3, 0) & 0x800) == 0) return 87;
    char ebuf[32];
    if (syscall3(0, p5[0], (long)(uintptr_t)ebuf, sizeof(ebuf)) != -11) return 88;
    if (syscall3(72, p5[0], 4, 0) != 0) return 89;

    /* Fork writer that sleeps 15 ms before writing, forcing parent to block in read() and then observe EOF(0) */
    long p_child = syscall3(57, 0, 0, 0);
    if (p_child < 0) return 90;
    if (p_child == 0) {
        syscall3(3, p5[0], 0, 0);
        int64_t nap[2] = { 0, 15000000 };
        syscall3(35, (long)(uintptr_t)nap, 0, 0);
        syscall3(1, p5[1], (long)(uintptr_t)"linux-blk-pipe", 14);
        syscall3(3, p5[1], 0, 0);
        sys_exit_group(0);
    }
    syscall3(3, p5[1], 0, 0);
    long got = syscall3(0, p5[0], (long)(uintptr_t)ebuf, sizeof(ebuf));
    if (got != 14 || ebuf[0] != 'l' || ebuf[13] != 'e') return 91;
    if (syscall3(0, p5[0], (long)(uintptr_t)ebuf, sizeof(ebuf)) != 0) return 92; /* true EOF! */
    syscall3(3, p5[0], 0, 0);
    int32_t pw_st = -1;
    if (syscall6(61, p_child, (long)(uintptr_t)&pw_st, 0, 0, 0, 0) != p_child) return 93;

    /* Closed reader end must immediately deliver -EPIPE (-32) on write */
    int32_t bp[2] = { -1, -1 };
    if (syscall3(22, (long)(uintptr_t)bp, 0, 0) != 0) return 94;
    syscall3(3, bp[0], 0, 0);
    if (syscall3(1, bp[1], (long)(uintptr_t)"x", 1) != -32) return 95;
    syscall3(3, bp[1], 0, 0);

    /* futex(202): FUTEX_WAIT_PRIVATE(128) mismatch -> -EAGAIN(-11), timeout -> -ETIMEDOUT(-110), WAKE(129) -> 0 */
    uint32_t fword = 77;
    if (syscall6(202, (long)(uintptr_t)&fword, 128, 78, 0, 0, 0) != -11) return 96;
    int64_t ftimeout[2] = { 0, 15000000 };
    if (syscall6(202, (long)(uintptr_t)&fword, 128, 77, (long)(uintptr_t)ftimeout, 0, 0) != -110) return 97;
    if (syscall6(202, (long)(uintptr_t)&fword, 129, 1, 0, 0, 0) != 0) return 98;

    /* 3g. Etapa 1: 96 KiB demand-paged stack (#PF + uaccess) & real multi-threading via clone(56)! */
    int stack_rc = test_demand_stack_96k();
    if (stack_rc != 0) return stack_rc;

    void *tstack_mem = (void *)(uintptr_t)syscall6(9, 0, 2 * 32768, 3 /* PROT_READ|PROT_WRITE */, 0x22 /* MAP_PRIVATE|MAP_ANONYMOUS */, -1, 0);
    if ((intptr_t)tstack_mem <= 0) return 105;

    uint64_t tls_block0[2] = { 0, 0x1111222233334444ULL };
    uint64_t tls_block1[2] = { 0, 0x5555666677778888ULL };
    tls_block0[0] = (uint64_t)(uintptr_t)&tls_block0[0];
    tls_block1[0] = (uint64_t)(uintptr_t)&tls_block1[0];

    volatile uint32_t shared_counter = 0;
    int32_t ptids[2] = { 0, 0 };
    int32_t ctids[2] = { -1, -1 };
    struct linux_thread_arg targs[2] = {
        { tls_block0[0], tls_block0[1], my_pid, &shared_counter, &ctids[0], 0 },
        { tls_block1[0], tls_block1[1], my_pid, &shared_counter, &ctids[1], 0 },
    };

    /* CLONE_VM|CLONE_FS|CLONE_FILES|CLONE_SIGHAND|CLONE_THREAD|CLONE_SYSVSEM|
     * CLONE_SETTLS|CLONE_PARENT_SETTID|CLONE_CHILD_CLEARTID|CLONE_CHILD_SETTID */
    const uint64_t clone_thread_flags =
        0x00000100ULL | 0x00000200ULL | 0x00000400ULL | 0x00000800ULL |
        0x00010000ULL | 0x00040000ULL | 0x00080000ULL | 0x00100000ULL |
        0x00200000ULL | 0x01000000ULL;

    long tid0 = roket_clone_thread(
        linux_worker_fn,
        &targs[0],
        (uint8_t *)tstack_mem + 32768,
        clone_thread_flags,
        &ptids[0],
        &ctids[0],
        tls_block0[0]
    );
    long tid1 = roket_clone_thread(
        linux_worker_fn,
        &targs[1],
        (uint8_t *)tstack_mem + 65536,
        clone_thread_flags,
        &ptids[1],
        &ctids[1],
        tls_block1[0]
    );
    if (tid0 <= 0 || tid1 <= 0 || tid0 == tid1 || ptids[0] != tid0 || ptids[1] != tid1) {
        return 106;
    }

    /* Join both threads via futex(FUTEX_WAIT=0) on `ctids[i]`, woken by kernel `CLONE_CHILD_CLEARTID` on SYS_exit(60)! */
    for (int i = 0; i < 2; i++) {
        int32_t cur;
        while ((cur = __atomic_load_n(&ctids[i], __ATOMIC_ACQUIRE)) != 0) {
            syscall6(202, (long)(uintptr_t)&ctids[i], 0 /* FUTEX_WAIT */, (uint32_t)cur, 0, 0, 0);
        }
    }
    if (targs[0].error_code != 0 || targs[1].error_code != 0) return 107;
    if (__atomic_load_n(&shared_counter, __ATOMIC_SEQ_CST) != 2000U) return 108;
    /* Exited worker TID must now report -ESRCH (-3) on tgkill(234, pid, tid, 0) */
    if (syscall3(234, my_pid, tid0, 0) != -3) return 109;
    if (syscall3(11, (long)(uintptr_t)tstack_mem, 2 * 32768, 0) != 0) return 110;

    /* 3h. Etapa 2: pread64(17)/pwrite64(18), file-backed mmap(MAP_PRIVATE & MAP_SHARED)+msync(26), and mremap(25)! */
    const char *mm_path = "/c/Temp/mmap_etapa2.bin";
    long mfd = syscall6(257, -100, (long)(uintptr_t)mm_path, 0x242 /* O_RDWR|O_CREAT|O_TRUNC */, 0644, 0, 0);
    if (mfd < 3) return 111;
    if (syscall3(1, mfd, (long)(uintptr_t)"0123456789abcdef", 16) != 16) return 112;
    /* Set stream cursor to 5, then perform pwrite64(18) at offset 10 and pread64(17) at offset 8 -> cursor MUST remain 5! */
    if (syscall3(8, mfd, 5, 0 /* SEEK_SET */) != 5) return 113;
    if (syscall6(18, mfd, (long)(uintptr_t)"ABCDEF", 6, 10, 0, 0) != 6) return 114;
    char pr_buf[8] = {0};
    if (syscall6(17, mfd, (long)(uintptr_t)pr_buf, 8, 8, 0, 0) != 8) return 115;
    if (pr_buf[0] != '8' || pr_buf[1] != '9' || pr_buf[2] != 'A' || pr_buf[7] != 'F') return 116;
    if (syscall3(8, mfd, 0, 1 /* SEEK_CUR */) != 5) return 117;

    /* pread64 on a pipe must return -ESPIPE (-29) */
    int32_t esp_p[2] = {-1, -1};
    if (syscall3(22, (long)(uintptr_t)esp_p, 0, 0) != 0) return 118;
    if (syscall6(17, esp_p[0], (long)(uintptr_t)pr_buf, 4, 0, 0, 0) != -29) return 119;
    syscall3(3, esp_p[0], 0, 0);
    syscall3(3, esp_p[1], 0, 0);

    /* MAP_PRIVATE (0x02): mutate mapped memory -> disk file must remain "0123456789ABCDEF" */
    uint8_t *priv_map = (uint8_t *)(uintptr_t)syscall6(9, 0, 4096, 3 /* RW */, 0x02 /* MAP_PRIVATE */, mfd, 0);
    if ((intptr_t)priv_map <= 0 || priv_map[0] != '0' || priv_map[10] != 'A') return 120;
    priv_map[0] = 'Z';
    if (syscall3(11, (long)(uintptr_t)priv_map, 4096, 0) != 0) return 121;
    if (syscall6(17, mfd, (long)(uintptr_t)pr_buf, 4, 0, 0, 0) != 4 || pr_buf[0] != '0') return 122;

    /* MAP_SHARED (0x01): close(mfd) immediately after mmap, mutate memory, msync(MS_SYNC=4), munmap -> persisted to FAT32! */
    uint8_t *sh_map = (uint8_t *)(uintptr_t)syscall6(9, 0, 4096, 3 /* RW */, 0x01 /* MAP_SHARED */, mfd, 0);
    if ((intptr_t)sh_map <= 0) return 123;
    syscall3(3, mfd, 0, 0); /* close FD while view is still active! */
    sh_map[0] = 'L';
    sh_map[1] = 'N';
    sh_map[2] = 'X';
    if (syscall3(26, (long)(uintptr_t)sh_map, 4096, 4 /* MS_SYNC */) != 0) return 124;
    if (syscall3(11, (long)(uintptr_t)sh_map, 4096, 0) != 0) return 125;

    long vfd = syscall6(257, -100, (long)(uintptr_t)mm_path, 0, 0, 0, 0);
    if (vfd < 3) return 126;
    if (syscall6(17, vfd, (long)(uintptr_t)pr_buf, 4, 0, 0, 0) != 4
        || pr_buf[0] != 'L' || pr_buf[1] != 'N' || pr_buf[2] != 'X' || pr_buf[3] != '3') {
        return 127;
    }
    syscall3(3, vfd, 0, 0);

    /* mremap(25, MREMAP_MAYMOVE=1): grow 4 KiB -> 32 KiB, verify data preserved, shrink -> 8 KiB, munmap */
    uint8_t *rm = (uint8_t *)(uintptr_t)syscall6(9, 0, 4096, 3, 0x22, -1, 0);
    if ((intptr_t)rm <= 0) return 128;
    rm[0] = 0xDE;
    rm[4095] = 0xAD;
    /* Place a blocker right after `rm` so mremap MUST relocate via MREMAP_MAYMOVE! */
    uint8_t *blk = (uint8_t *)(uintptr_t)syscall6(9, (long)(uintptr_t)(rm + 4096), 4096, 3, 0x22, -1, 0);
    uint8_t *rm2 = (uint8_t *)(uintptr_t)syscall6(25, (long)(uintptr_t)rm, 4096, 32768, 1 /* MREMAP_MAYMOVE */, 0, 0);
    if ((intptr_t)rm2 <= 0 || rm2[0] != 0xDE || rm2[4095] != 0xAD) return 129;
    rm2[32767] = 0xBE;
    uint8_t *rm3 = (uint8_t *)(uintptr_t)syscall6(25, (long)(uintptr_t)rm2, 32768, 8192, 0, 0, 0);
    if (rm3 != rm2 || rm3[0] != 0xDE || rm3[4095] != 0xAD) return 130;
    if (syscall3(11, (long)(uintptr_t)rm3, 8192, 0) != 0) return 131;
    if ((intptr_t)blk > 0) syscall3(11, (long)(uintptr_t)blk, 4096, 0);

    /* 3i. Fase 1: rt_sigaction(13) + kill(62, SIGUSR1=10) + synchronous #PF SIGSEGV(11) ucontext recovery + rt_sigreturn(15) + child Ring 3 fault isolation! */
    struct roket_k_sigaction sa_usr1 = {
        (uint64_t)(uintptr_t)sigusr1_handler,
        0x04000004ULL, /* SA_RESTORER | SA_SIGINFO */
        (uint64_t)(uintptr_t)roket_sigrestorer,
        0
    };
    if (syscall6(13, 10 /* SIGUSR1 */, (long)(uintptr_t)&sa_usr1, 0, 8, 0, 0) != 0) return 132;
    g_sigusr1_seen = 0;
    if (syscall3(62, my_pid, 10, 0) != 0 || g_sigusr1_seen != 10) return 133;

    /* Install SIGSEGV(11) SA_SIGINFO handler, fault on unmapped 0xDEAD0000, advance RIP by 6 bytes in ucontext, and resume via rt_sigreturn(15)! */
    struct roket_k_sigaction sa_segv = {
        (uint64_t)(uintptr_t)sigsegv_recover_handler,
        0x04000004ULL,
        (uint64_t)(uintptr_t)roket_sigrestorer,
        0
    };
    if (syscall6(13, 11 /* SIGSEGV */, (long)(uintptr_t)&sa_segv, 0, 8, 0, 0) != 0) return 134;
    g_sigsegv_recovered = 0;
    uint64_t bad_ptr = 0xDEAD0000ULL;
    uint64_t rcx_guard = 0x1122334455667788ULL;
    __asm__ volatile (
        ".byte 0xc7, 0x00, 0x01, 0x00, 0x00, 0x00\n\t" /* movl $1, (%rax) -- 6 bytes */
        : "+c"(rcx_guard)
        : "a"(bad_ptr)
        : "memory"
    );
    if (g_sigsegv_recovered != 1 || rcx_guard != 0x1122334455667788ULL) return 135;

    /* Reset SIGSEGV to SIG_DFL(0), fork a child that crashes in Ring 3, and verify kernel isolates it & wait4 reports WTERMSIG == 11! */
    struct roket_k_sigaction sa_dfl = { 0, 0, 0, 0 };
    if (syscall6(13, 11, (long)(uintptr_t)&sa_dfl, 0, 8, 0, 0) != 0) return 136;
    long crash_pid = syscall3(57, 0, 0, 0);
    if (crash_pid < 0) return 137;
    if (crash_pid == 0) {
        volatile uint32_t *unmapped = (volatile uint32_t *)(uintptr_t)0x12340000ULL;
        *unmapped = 0xBAD0DEADU;
        syscall3(231, 99, 0, 0);
    }
    int crash_wst = 0;
    if (syscall3(61, crash_pid, (long)(uintptr_t)&crash_wst, 0) != crash_pid) return 138;
    if ((crash_wst & 0x7F) != 11) return 139; /* WTERMSIG == SIGSEGV(11) */

    /* 3j. Fase 2: Copy-on-Write fork() isolation across 128 KiB (32 pages) + PROT_READ->mprotect(PROT_WRITE) post-fork unsharing! */
    uint8_t *cow_buf = (uint8_t *)(uintptr_t)syscall6(9, 0, 32 * 4096, 3 /* RW */, 0x22 /* ANON|PRIV */, -1, 0);
    uint8_t *ro_page = (uint8_t *)(uintptr_t)syscall6(9, 0, 4096, 3 /* RW */, 0x22, -1, 0);
    if ((intptr_t)cow_buf <= 0 || (intptr_t)ro_page <= 0) return 140;
    for (int p = 0; p < 32; p++) {
        cow_buf[p * 4096] = (uint8_t)(0x40 + p);
    }
    ro_page[0] = 0x77;
    if (syscall3(10 /* mprotect */, (long)(uintptr_t)ro_page, 4096, 1 /* PROT_READ */) != 0) return 141;

    long cow_pid = syscall3(57, 0, 0, 0);
    if (cow_pid < 0) return 142;
    if (cow_pid == 0) {
        /* Mutate even CoW pages in child; verify odd untouched pages match parent */
        for (int p = 0; p < 32; p++) {
            if (cow_buf[p * 4096] != (uint8_t)(0x40 + p)) syscall3(231, 143, 0, 0);
            if ((p & 1) == 0) {
                cow_buf[p * 4096] = (uint8_t)(0xA0 + p);
            }
        }
        /* Upgrade shared read-only page to RW in child via mprotect and write: must NOT corrupt parent! */
        if (syscall3(10, (long)(uintptr_t)ro_page, 4096, 3 /* PROT_READ|PROT_WRITE */) != 0) {
            syscall3(231, 144, 0, 0);
        }
        ro_page[0] = 0x99;
        for (int p = 0; p < 32; p += 2) {
            if (cow_buf[p * 4096] != (uint8_t)(0xA0 + p)) syscall3(231, 145, 0, 0);
        }
        syscall3(231, 0, 0, 0);
    }
    int cow_wst = 0;
    if (syscall3(61, cow_pid, (long)(uintptr_t)&cow_wst, 0) != cow_pid || cow_wst != 0) return 146;
    /* Parent must still observe all 32 original page values AND untouched read-only 0x77! */
    for (int p = 0; p < 32; p++) {
        if (cow_buf[p * 4096] != (uint8_t)(0x40 + p)) return 147;
    }
    /* Now parent writes to its remaining CoW pages (exercising refcount==1 in-place upgrade!) */
    for (int p = 0; p < 32; p++) {
        cow_buf[p * 4096] = (uint8_t)(0x10 + p);
    }
    if (ro_page[0] != 0x77) return 148;
    syscall3(11, (long)(uintptr_t)cow_buf, 32 * 4096, 0);
    syscall3(11, (long)(uintptr_t)ro_page, 4096, 0);

    /* 4. Emit PASS marker using sys_writev (syscall 20) */
    const char *p0 = "[TEST:linux-c] ";
    const char *p1 = "PASS";
    const char *p2 = " (gcc+sse2+pf-stack96k+cow-fork+signals+fault-isolation+clone-threads+file-mmap+mremap+fork-exec-win)\n";
    struct iovec iov[3] = {
        { p0, c_strlen(p0) },
        { p1, c_strlen(p1) },
        { p2, c_strlen(p2) },
    };
    long expected = (long)(iov[0].iov_len + iov[1].iov_len + iov[2].iov_len);
    long written = syscall3(20, 1, (long)(uintptr_t)iov, 3);
    if (written != expected) {
        return 5;
    }

    return 0;
}

__attribute__((used)) static void c_main(void) {
    int status = run_c_tests();
    sys_exit_group(status);
}

__attribute__((naked)) void _start(void) {
    __asm__ volatile (
        "andq $-16, %rsp\n\t"
        "call c_main\n\t"
        "ud2\n\t"
    );
}
