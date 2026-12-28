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

static inline darwin_ret_t bsd_call6(
    uint64_t nr,
    uint64_t a0,
    uint64_t a1,
    uint64_t a2,
    uint64_t a3,
    uint64_t a4,
    uint64_t a5
) {
    darwin_ret_t out;
    uint8_t cf = 0;
    register uint64_t r10 __asm__("r10") = a3;
    register uint64_t r8  __asm__("r8")  = a4;
    register uint64_t r9  __asm__("r9")  = a5;
    __asm__ volatile (
        "syscall\n\t"
        "setc %2"
        : "=a"(out.rax), "=d"(out.rdx), "=r"(cf)
        : "a"(BSD_SYSCALL(nr)), "D"(a0), "S"(a1), "d"(a2), "r"(r10), "r"(r8), "r"(r9)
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

__attribute__((used)) static void mac_c_main(uint64_t *initial_sp) {
    /* 0. Verify Darwin x86_64 initial stack: argc, argv, envp */
    uint64_t argc = initial_sp[0];
    const char **argv = (const char **)(initial_sp + 1);
    const char **envp = argv + argc + 1;
    if (argc < 1 || argv[0] == NULL || argv[0][0] == '\0') bsd_exit(20);
    if (envp[0] == NULL || envp[0][0] != 'P') bsd_exit(21); /* PATH=... */

    /* Pipeline stage 3 mode: `... | mac_app --pipe-verify` reads stdin until true EOF */
    if (argc >= 2 && argv[1] != NULL && argv[1][0] == '-' && argv[1][1] == '-'
        && argv[1][2] == 'p' && argv[1][7] == 'v') {
        char pbuf[128];
        uint64_t total = 0;
        while (total < sizeof(pbuf) - 1) {
            darwin_ret_t pr = bsd_call4(3, 0, (uint64_t)(uintptr_t)(pbuf + total), sizeof(pbuf) - 1 - total, 0);
            if (pr.err) bsd_exit(61);
            if (pr.rax == 0) break; /* true EOF from Win32 stage 2! */
            total += pr.rax;
        }
        while (total > 0 && (pbuf[total - 1] == '\n' || pbuf[total - 1] == '\r')) total--;
        const char want[] = "hello-from-linux+win32-pe";
        if (total != sizeof(want) - 1) bsd_exit(62);
        for (uint64_t i = 0; i < total; i++) {
            if (pbuf[i] != want[i]) bsd_exit(63);
        }
        const char ok_msg[] = "[TEST:cross-abi-pipe] PASS (linux->win32->macos: hello-from-linux+win32-pe+macos-macho)\n";
        bsd_call4(4, 1, (uint64_t)(uintptr_t)ok_msg, sizeof(ok_msg) - 1, 0);
        bsd_exit(0);
    }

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

    /* 7. Darwin VFS & directory suite on shared /c volume:
     *    mkdir(136), chdir(12), open+write, ftruncate(201), rename(128),
     *    dup(41), getdirentries64(344), access(33), unlink(10), rmdir(137) */
    (void)bsd_call4(10, (uint64_t)(uintptr_t)"/c/Temp/MacSuite/final.cfg", 0, 0, 0);
    (void)bsd_call4(137, (uint64_t)(uintptr_t)"/c/Temp/MacSuite", 0, 0, 0);
    r = bsd_call4(136, (uint64_t)(uintptr_t)"/c/Temp/MacSuite", 0755, 0, 0);
    if (r.err) bsd_exit(22);
    r = bsd_call4(12, (uint64_t)(uintptr_t)"/c/Temp/MacSuite", 0, 0, 0);
    if (r.err) bsd_exit(23);

    /* O_RDWR | O_CREAT | O_TRUNC on Darwin = 0x0002 | 0x0200 | 0x0400 = 0x0602 */
    darwin_ret_t sfd = bsd_call4(5, (uint64_t)(uintptr_t)"stage.cfg", 0x0602, 0644, 0);
    if (sfd.err) bsd_exit(24);
    const char raw_mac[] = "mac-hybrid-EXTRA-JUNK";
    r = bsd_call4(4, sfd.rax, (uint64_t)(uintptr_t)raw_mac, sizeof(raw_mac) - 1, 0);
    if (r.err) bsd_exit(25);
    r = bsd_call4(201, sfd.rax, 10, 0, 0); /* ftruncate -> "mac-hybrid" (10 bytes) */
    if (r.err) bsd_exit(26);
    bsd_call4(6, sfd.rax, 0, 0, 0);

    r = bsd_call4(128, (uint64_t)(uintptr_t)"stage.cfg", (uint64_t)(uintptr_t)"final.cfg", 0, 0);
    if (r.err) bsd_exit(27);
    r = bsd_call4(33, (uint64_t)(uintptr_t)"final.cfg", 0, 0, 0); /* access(F_OK) */
    if (r.err) bsd_exit(28);

    /* Enumerate "." with getdirentries64(344) and verify "final.cfg" (d_namlen == 9, d_type == 8) */
    darwin_ret_t dfd = bsd_call4(5, (uint64_t)(uintptr_t)".", 0, 0, 0);
    if (dfd.err) bsd_exit(29);
    darwin_ret_t dfd2 = bsd_call4(41, dfd.rax, 0, 0, 0); /* dup(41) */
    if (dfd2.err) bsd_exit(30);
    bsd_call4(6, dfd.rax, 0, 0, 0);

    uint8_t dbuf[256];
    uint64_t basep = 0;
    r = bsd_call4(344, dfd2.rax, (uint64_t)(uintptr_t)dbuf, sizeof(dbuf), (uint64_t)(uintptr_t)&basep);
    bsd_call4(6, dfd2.rax, 0, 0, 0);
    if (r.err || r.rax < 24) bsd_exit(31);
    uint16_t d_namlen = *(uint16_t *)(dbuf + 18);
    uint8_t  d_type   = dbuf[20];
    if (d_namlen != 9 || d_type != 8 || dbuf[21] != 'f' || dbuf[27] != 'c') bsd_exit(32);

    r = bsd_call4(10, (uint64_t)(uintptr_t)"final.cfg", 0, 0, 0); /* unlink */
    if (r.err) bsd_exit(33);
    r = bsd_call4(12, (uint64_t)(uintptr_t)"/", 0, 0, 0);
    if (r.err) bsd_exit(34);
    r = bsd_call4(137, (uint64_t)(uintptr_t)"/c/Temp/MacSuite", 0, 0, 0); /* rmdir */
    if (r.err) bsd_exit(35);

    /* 8. Fase 5: Darwin raw pipe(42 -> RAX=rfd, RDX=wfd), fcntl(92: F_DUPFD_CLOEXEC=67, F_SETFL O_NONBLOCK=4),
     *    forked pipe EOF + EPIPE(32), and ulock_wait(515) / ulock_wake(516)! */
    darwin_ret_t pp = bsd_call4(42, 0, 0, 0, 0);
    if (pp.err || pp.rax < 3 || pp.rdx < 3 || pp.rax == pp.rdx) bsd_exit(36);
    uint64_t prfd = pp.rax;
    uint64_t pwfd = pp.rdx;

    darwin_ret_t dhi = bsd_call4(92, prfd, 67, 14, 0); /* F_DUPFD_CLOEXEC >= 14 */
    if (dhi.err || dhi.rax < 14) bsd_exit(37);
    r = bsd_call4(92, dhi.rax, 1, 0, 0);               /* F_GETFD == FD_CLOEXEC(1) */
    if (r.err || r.rax != 1) bsd_exit(38);
    bsd_call4(6, dhi.rax, 0, 0, 0);

    r = bsd_call4(92, prfd, 4, 0x0004, 0);             /* F_SETFL(O_NONBLOCK=0x4) */
    if (r.err) bsd_exit(39);
    char mbuf[32];
    r = bsd_call4(3, prfd, (uint64_t)(uintptr_t)mbuf, sizeof(mbuf), 0);
    if (!r.err || r.rax != 35) bsd_exit(40);           /* EAGAIN = 35 on Darwin */
    r = bsd_call4(92, prfd, 4, 0, 0);                  /* restore blocking */
    if (r.err) bsd_exit(41);

    darwin_ret_t pfk = bsd_call4(2, 0, 0, 0, 0);
    if (pfk.err) bsd_exit(42);
    if (pfk.rdx == 1) {
        bsd_call4(6, prfd, 0, 0, 0);
        const char pm[] = "darwin-pipe-eof";
        bsd_call4(4, pwfd, (uint64_t)(uintptr_t)pm, 15, 0);
        bsd_call4(6, pwfd, 0, 0, 0);
        bsd_exit(0);
    }
    bsd_call4(6, pwfd, 0, 0, 0);
    r = bsd_call4(3, prfd, (uint64_t)(uintptr_t)mbuf, sizeof(mbuf), 0);
    if (r.err || r.rax != 15 || mbuf[0] != 'd' || mbuf[14] != 'f') bsd_exit(43);
    r = bsd_call4(3, prfd, (uint64_t)(uintptr_t)mbuf, sizeof(mbuf), 0);
    if (r.err || r.rax != 0) bsd_exit(44);             /* true EOF! */
    bsd_call4(6, prfd, 0, 0, 0);
    int32_t pw_status = -1;
    r = bsd_call4(7, pfk.rax, (uint64_t)(uintptr_t)&pw_status, 0, 0);
    if (r.err || ((pw_status >> 8) & 0xFF) != 0) bsd_exit(45);

    darwin_ret_t bp = bsd_call4(42, 0, 0, 0, 0);
    if (bp.err) bsd_exit(46);
    bsd_call4(6, bp.rax, 0, 0, 0);
    r = bsd_call4(4, bp.rdx, (uint64_t)(uintptr_t)"x", 1, 0);
    if (!r.err || r.rax != 32) bsd_exit(47);           /* EPIPE = 32 */
    bsd_call4(6, bp.rdx, 0, 0, 0);

    /* ulock_wait(515) & ulock_wake(516) */
    uint32_t ulock_word = 0x4242U;
    r = bsd_call4(515, 1, (uint64_t)(uintptr_t)&ulock_word, 0x9999U, 0);     /* mismatch -> 0, CF=0 */
    if (r.err || r.rax != 0) bsd_exit(48);
    r = bsd_call4(515, 1, (uint64_t)(uintptr_t)&ulock_word, 0x4242U, 15000); /* 15 ms -> ETIMEDOUT=60 */
    if (!r.err || r.rax != 60) bsd_exit(49);
    r = bsd_call4(516, 1, (uint64_t)(uintptr_t)&ulock_word, 0, 0);           /* 0 waiters -> ENOENT=2 */
    if (!r.err || r.rax != 2) bsd_exit(50);

    /* Etapa 2: Darwin pread(153)/pwrite(154) + file-backed mmap(197, MAP_SHARED=1) + msync(65, MS_SYNC=0x10)! */
    darwin_ret_t mfd = bsd_call4(5, (uint64_t)(uintptr_t)"/tmp/macos_mmap.bin", 0x0602 /* O_RDWR|O_CREAT|O_TRUNC */, 0644, 0);
    if (mfd.err) bsd_exit(51);
    r = bsd_call4(4, mfd.rax, (uint64_t)(uintptr_t)"darwin-mmap-base", 16, 0);
    if (r.err || r.rax != 16) bsd_exit(52);
    r = bsd_call4(199, mfd.rax, 3, 0 /* SEEK_SET */, 0);
    if (r.err || r.rax != 3) bsd_exit(53);
    r = bsd_call4(154, mfd.rax, (uint64_t)(uintptr_t)"SYNC", 4, 12); /* pwrite at 12 without moving cursor 3! */
    if (r.err || r.rax != 4) bsd_exit(54);
    if (bsd_call4(199, mfd.rax, 0, 1 /* SEEK_CUR */, 0).rax != 3) bsd_exit(55);

    darwin_ret_t fmap = bsd_call6(197, 0, 4096, 3 /* PROT_READ|PROT_WRITE */, 1 /* MAP_SHARED */, mfd.rax, 0);
    if (fmap.err || fmap.rax == 0) bsd_exit(56);
    bsd_call4(6, mfd.rax, 0, 0, 0); /* close FD before mutation + msync */
    uint8_t *mp = (uint8_t *)(uintptr_t)fmap.rax;
    if (mp[0] != 'd' || mp[12] != 'S' || mp[15] != 'C') bsd_exit(57);
    mp[0] = 'X';
    mp[1] = 'N';
    mp[2] = 'U';
    r = bsd_call4(65, fmap.rax, 4096, 0x0010 /* MS_SYNC */, 0);
    if (r.err) bsd_exit(58);
    r = bsd_call4(73, fmap.rax, 4096, 0, 0);
    if (r.err) bsd_exit(59);

    darwin_ret_t vfd = bsd_call4(5, (uint64_t)(uintptr_t)"/tmp/macos_mmap.bin", 0, 0, 0);
    if (vfd.err) bsd_exit(60);
    char check4[4] = {0};
    r = bsd_call4(153, vfd.rax, (uint64_t)(uintptr_t)check4, 4, 0); /* pread(153) */
    bsd_call4(6, vfd.rax, 0, 0, 0);
    if (r.err || r.rax != 4 || check4[0] != 'X' || check4[1] != 'N' || check4[2] != 'U') bsd_exit(61);

    /* Etapa 5: Darwin BSD passive TCP server: socket(97) + bind(104) + listen(106) + fork(2) + accept(30) on 127.0.0.1:9292! */
    darwin_ret_t lsrv = bsd_call4(97, 2 /* AF_INET */, 1 /* SOCK_STREAM */, 6 /* IPPROTO_TCP */, 0);
    if (lsrv.err) bsd_exit(62);
    uint8_t d_srv_sa[16] = { 16, 2, (uint8_t)(9292 >> 8), (uint8_t)(9292 & 0xFF), 127, 0, 0, 1, 0,0,0,0,0,0,0,0 };
    r = bsd_call4(104, lsrv.rax, (uint64_t)(uintptr_t)d_srv_sa, 16, 0);
    if (r.err) bsd_exit(63);
    r = bsd_call4(106, lsrv.rax, 4, 0, 0); /* listen(106) */
    if (r.err) bsd_exit(64);

    darwin_ret_t tfk = bsd_call4(2, 0, 0, 0, 0);
    if (tfk.err) bsd_exit(65);
    if (tfk.rdx == 1) {
        bsd_call4(6, lsrv.rax, 0, 0, 0);
        darwin_ret_t tcli = bsd_call4(97, 2, 1, 6, 0);
        if (tcli.err) bsd_exit(1);
        if (bsd_call4(98, tcli.rax, (uint64_t)(uintptr_t)d_srv_sa, 16, 0).err) bsd_exit(2);
        const char cm[] = "xnu-client-syn";
        if (bsd_call4(4, tcli.rax, (uint64_t)(uintptr_t)cm, 14, 0).rax != 14) bsd_exit(3);
        char cr[32] = {0};
        darwin_ret_t cn = bsd_call4(3, tcli.rax, (uint64_t)(uintptr_t)cr, sizeof(cr), 0);
        if (cn.err || cn.rax != 13 || cr[0] != 'x' || cr[12] != 'k') bsd_exit(4);
        bsd_call4(6, tcli.rax, 0, 0, 0);
        bsd_exit(0);
    }

    uint8_t d_peer_sa[16] = {0};
    uint32_t d_peer_len = 16;
    darwin_ret_t afd = bsd_call4(30, lsrv.rax, (uint64_t)(uintptr_t)d_peer_sa, (uint64_t)(uintptr_t)&d_peer_len, 0);
    if (afd.err || d_peer_len != 16 || d_peer_sa[0] != 16 || d_peer_sa[1] != 2 || d_peer_sa[4] != 127) bsd_exit(66);
    char srx[32] = {0};
    r = bsd_call4(3, afd.rax, (uint64_t)(uintptr_t)srx, sizeof(srx), 0);
    if (r.err || r.rax != 14 || srx[0] != 'x' || srx[11] != 's') bsd_exit(67);
    r = bsd_call4(4, afd.rax, (uint64_t)(uintptr_t)"xnu-accept-ok", 13, 0);
    if (r.err || r.rax != 13) bsd_exit(68);
    bsd_call4(6, afd.rax, 0, 0, 0);
    bsd_call4(6, lsrv.rax, 0, 0, 0);
    int32_t tw_st = -1;
    r = bsd_call4(7, tfk.rax, (uint64_t)(uintptr_t)&tw_st, 0, 0);
    if (r.err || ((tw_st >> 8) & 0xFF) != 0) bsd_exit(69);

    /* Fase 4: Darwin kqueue(362) + kevent(363: EVFILT_READ=-1 & EVFILT_USER=-10 NOTE_TRIGGER) + select(93)! */
    darwin_ret_t kq = bsd_call4(362, 0, 0, 0, 0);
    if (kq.err || kq.rax < 3) bsd_exit(70);
    darwin_ret_t kpipe = bsd_call4(42, 0, 0, 0, 0);
    if (kpipe.err) bsd_exit(71);

    struct __attribute__((packed)) darwin_kevent {
        uint64_t ident;
        int16_t  filter;
        uint16_t flags;
        uint32_t fflags;
        int64_t  data;
        uint64_t udata;
    };
    struct darwin_kevent chg[2] = {
        { kpipe.rax, -1 /* EVFILT_READ */, 0x0021 /* EV_ADD | EV_CLEAR */, 0, 0, 0xABCD1111ULL },
        { 42ULL,    -10 /* EVFILT_USER */, 0x0021 /* EV_ADD | EV_CLEAR */, 0, 0, 0xABCD2222ULL },
    };
    int64_t zero_ts[2] = { 0, 0 };
    struct darwin_kevent ev_out[2];
    r = bsd_call6(363, kq.rax, (uint64_t)(uintptr_t)chg, 2, (uint64_t)(uintptr_t)ev_out, 2, (uint64_t)(uintptr_t)zero_ts);
    if (r.err || r.rax != 0) bsd_exit(72);

    /* Write to pipe + fire EVFILT_USER via NOTE_TRIGGER (0x01000000) */
    bsd_call4(4, kpipe.rdx, (uint64_t)(uintptr_t)"kq!", 3, 0);
    struct darwin_kevent trig = { 42ULL, -10, 0, 0x01000000U /* NOTE_TRIGGER */, 0, 0xABCD2222ULL };
    r = bsd_call6(363, kq.rax, (uint64_t)(uintptr_t)&trig, 1, 0, 0, (uint64_t)(uintptr_t)zero_ts);
    if (r.err) bsd_exit(73);

    r = bsd_call6(363, kq.rax, 0, 0, (uint64_t)(uintptr_t)ev_out, 2, (uint64_t)(uintptr_t)zero_ts);
    if (r.err || r.rax != 2) bsd_exit(74);
    if (ev_out[0].udata != 0xABCD1111ULL || ev_out[1].udata != 0xABCD2222ULL) bsd_exit(75);

    /* BSD select(93) on kpipe.rax */
    uint64_t sel_rfds[2] = { 0, 0 };
    sel_rfds[kpipe.rax / 64] |= (1ULL << (kpipe.rax % 64));
    int64_t zero_tv[2] = { 0, 0 };
    r = bsd_call6(93, kpipe.rax + 1, (uint64_t)(uintptr_t)sel_rfds, 0, 0, (uint64_t)(uintptr_t)zero_tv, 0);
    if (r.err || r.rax != 1 || (sel_rfds[kpipe.rax / 64] & (1ULL << (kpipe.rax % 64))) == 0) bsd_exit(76);

    bsd_call4(6, kpipe.rax, 0, 0, 0);
    bsd_call4(6, kpipe.rdx, 0, 0, 0);
    bsd_call4(6, kq.rax, 0, 0, 0);

    const char msg[] = "[TEST:macos-c] PASS (c-macho64+dylib+kqueue+select+file-mmap+pread+pipe-eof+fcntl+ulock+tcp-listen-accept+fork-exec-linux)\n";
    bsd_call4(4, 1, (uint64_t)(uintptr_t)msg, sizeof(msg) - 1, 0);
    bsd_exit(0);
}

__attribute__((naked)) void _start(void) {
    __asm__ volatile (
        "movq %rsp, %rdi\n\t"
        "andq $-16, %rsp\n\t"
        "call mac_c_main\n\t"
        "ud2\n\t"
    );
}
