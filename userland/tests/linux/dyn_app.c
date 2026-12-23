#include <stdint.h>

extern uint64_t roket_so_compute(uint64_t x, uint64_t y);

static inline long sc3(long nr, long a0, long a1, long a2) {
    long ret;
    __asm__ volatile ("syscall" : "=a"(ret) : "a"(nr), "D"(a0), "S"(a1), "d"(a2) : "rcx", "r11", "memory");
    return ret;
}

__attribute__((used)) static void dyn_main(void) {
    /* Call roket_so_compute(21, 21) inside dynamically linked libroket.so -> 1000 + 210 + 21 = 1231 */
    if (roket_so_compute(21, 21) != 1231ULL) {
        sc3(231, 1, 0, 0);
    }
    const char msg[] = "[TEST:linux-dyn] PASS (PT_INTERP+ld-roket.so+libroket.so+PLT/GOT)\n";
    sc3(1, 1, (long)(uintptr_t)msg, (long)(sizeof(msg) - 1));
    sc3(231, 0, 0, 0);
}

__attribute__((naked)) void _start(void) {
    __asm__ volatile (
        "andq $-16, %rsp\n\t"
        "call dyn_main\n\t"
        "ud2\n\t"
    );
}
