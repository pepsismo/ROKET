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

    // Draw a 160x80 Linux gradient panel in the top-right corner via lseek + write
    uint32_t x0 = xres - 180;
    uint32_t y0 = 36;
    uint32_t row_buf[160];
    for (uint32_t dy = 0; dy < 80; dy++) {
        for (uint32_t dx = 0; dx < 160; dx++) {
            if (dy < 3 || dy >= 77 || dx < 3 || dx >= 157) {
                row_buf[dx] = 0x0038BDF8; // Cyan border
            } else {
                uint32_t r = (dx * 255) / 160;
                uint32_t g = (dy * 255) / 80;
                uint32_t b = 180;
                row_buf[dx] = (r << 16) | (g << 8) | b;
            }
        }
        long off = (long)(((y0 + dy) * xres + x0) * 4);
        if (syscall3(8, fd, off, 0) != off) sys_exit(4);
        if (syscall3(1, fd, (long)(uintptr_t)row_buf, (long)sizeof(row_buf)) != (long)sizeof(row_buf)) {
            sys_exit(5);
        }
    }

    syscall3(3, fd, 0, 0);
    const char msg[] = "[TEST:linux-fb0] PASS (dev-fb0+ioctl+render)\n";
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
