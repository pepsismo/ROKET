#include <stdint.h>
#include <stddef.h>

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

static __attribute__((noreturn)) void sys_exit(int code) {
    syscall3(231, code, 0, 0);
    __builtin_unreachable();
}

struct roket_fb_fix_screeninfo {
    char id[16];
    uint64_t smem_start;
    uint32_t smem_len;
    uint32_t type;
    uint32_t type_aux;
    uint32_t visual;
    uint16_t xpanstep;
    uint16_t ypanstep;
    uint16_t ywrapstep;
    uint16_t _pad0;
    uint32_t line_length;
    uint32_t _pad1;
    uint64_t mmio_start;
    uint32_t mmio_len;
    uint32_t accel;
    uint16_t capabilities;
    uint16_t reserved[2];
    uint16_t _pad2;
};

__attribute__((used)) static void fb_main(void) {
    // openat(AT_FDCWD, "/dev/fb0", O_RDWR = 2)
    long fd = syscall6(257, -100, (long)(uintptr_t)"/dev/fb0", 2, 0, 0, 0);
    if (fd < 0) sys_exit(1);

    // ioctl(fd, FBIOGET_VSCREENINFO = 0x4600, vinfo)
    uint32_t vinfo[40];
    if (syscall3(16, fd, 0x4600, (long)(uintptr_t)vinfo) != 0) sys_exit(2);
    uint32_t xres = vinfo[0];
    uint32_t yres = vinfo[1];
    uint32_t bpp  = vinfo[6];
    if (xres < 320 || yres < 200 || bpp != 32) sys_exit(3);

    // ioctl(fd, FBIOGET_FSCREENINFO = 0x4602, &finfo)
    struct roket_fb_fix_screeninfo finfo;
    if (syscall3(16, fd, 0x4602, (long)(uintptr_t)&finfo) != 0) sys_exit(4);
    if (finfo.smem_len != xres * yres * 4 || finfo.line_length != xres * 4 || finfo.visual != 2) {
        sys_exit(5);
    }

    // Zero-copy mmap(NULL, smem_len, PROT_READ | PROT_WRITE = 3, MAP_SHARED = 1, fd, 0)
    size_t map_len = (size_t)finfo.smem_len;
    long raw = syscall6(9, 0, (long)map_len, 3, 1, fd, 0);
    if (raw < 0 && raw >= -4095) sys_exit(6);
    volatile uint32_t *fb = (volatile uint32_t *)(uintptr_t)raw;

    // Render 160x80 Linux gradient panel directly into mapped physical framebuffer pages
    uint32_t x0 = xres - 180;
    uint32_t y0 = 36;
    for (uint32_t dy = 0; dy < 80; dy++) {
        for (uint32_t dx = 0; dx < 160; dx++) {
            uint32_t color;
            if (dy < 3 || dy >= 77 || dx < 3 || dx >= 157) {
                color = 0x0038BDF8; // Cyan border
            } else {
                uint32_t r = (dx * 255) / 160;
                uint32_t g = (dy * 255) / 80;
                uint32_t b = 180;
                color = (r << 16) | (g << 8) | b;
            }
            fb[(y0 + dy) * xres + (x0 + dx)] = color;
        }
    }

    // Verify zero-copy coherence: pread64(17) from `/dev/fb0` sees the exact pixel written via mmap!
    uint32_t probe = 0;
    long probe_off = (long)(((y0 + 1) * xres + (x0 + 1)) * 4);
    if (syscall6(17, fd, (long)(uintptr_t)&probe, 4, probe_off, 0, 0) != 4 || probe != 0x0038BDF8) {
        sys_exit(7);
    }

    // msync(fb, aligned_len, MS_SYNC = 4) -> triggers VirtIO-gpu 2D scanout flush
    size_t aligned_len = (map_len + 4095u) & ~4095u;
    if (syscall3(26, raw, (long)aligned_len, 4) != 0) sys_exit(8);

    // munmap(fb, aligned_len) -> unmaps borrowed frames without freeing them
    if (syscall3(11, raw, (long)aligned_len, 0) != 0) sys_exit(9);

    syscall3(3, fd, 0, 0);

    // Test `/dev/input/event0` (24-byte Linux `struct input_event` records)
    // openat(AT_FDCWD, "/dev/input/event0", O_RDWR | O_NONBLOCK = 0x802)
    long evfd = syscall6(257, -100, (long)(uintptr_t)"/dev/input/event0", 0x802, 0, 0, 0);
    if (evfd < 0) sys_exit(10);

    struct roket_input_event {
        int64_t  tv_sec;
        int64_t  tv_usec;
        uint16_t type;
        uint16_t code;
        int32_t  value;
    };
    struct roket_input_event rb[3];
    if (syscall3(0, evfd, (long)(uintptr_t)rb, sizeof(rb)) != -11 /* -EAGAIN */) sys_exit(11);

    struct roket_input_event evs[3] = {
        { 0, 0, 2 /* EV_REL */, 0 /* REL_X */, 12 },
        { 0, 0, 1 /* EV_KEY */, 0x110 /* BTN_LEFT */, 1 },
        { 0, 0, 0 /* EV_SYN */, 0 /* SYN_REPORT */, 0 },
    };
    if (syscall3(1, evfd, (long)(uintptr_t)evs, sizeof(evs)) != (long)sizeof(evs)) sys_exit(12);

    struct { int32_t fd; int16_t events; int16_t revents; } pfd = { (int32_t)evfd, 1 /* POLLIN */, 0 };
    if (syscall3(7, (long)(uintptr_t)&pfd, 1, 50) != 1 || (pfd.revents & 1) == 0) sys_exit(13);

    long got = syscall3(0, evfd, (long)(uintptr_t)rb, sizeof(rb));
    if (got != (long)sizeof(rb)) sys_exit(14);
    if (rb[0].type != 2 || rb[0].code != 0 || rb[0].value != 12) sys_exit(15);
    if (rb[1].type != 1 || rb[1].code != 0x110 || rb[1].value != 1) sys_exit(16);
    if (rb[2].type != 0 || rb[2].code != 0 || rb[2].value != 0) sys_exit(17);
    syscall3(3, evfd, 0, 0);

    const char msg[] = "[TEST:linux-fb0] PASS (dev-fb0+fscreeninfo+mmap-shared+msync+dev-input-event0)\n";
    syscall3(1, 1, (long)(uintptr_t)msg, (long)(sizeof(msg) - 1));
    sys_exit(0);
}

__attribute__((naked)) void _start(void) {
    __asm__ volatile (
        "andq $-16, %rsp\n\t"
        "call fb_main\n\t"
        "ud2\n\t"
    );
}
