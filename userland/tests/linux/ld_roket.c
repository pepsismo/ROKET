#include <stdint.h>
#include <stddef.h>

/* Minimal genuine SysV x86_64 ELF64 dynamic linker (/lib/ld-roket.so) */

typedef struct {
    uint32_t p_type;
    uint32_t p_flags;
    uint64_t p_offset;
    uint64_t p_vaddr;
    uint64_t p_paddr;
    uint64_t p_filesz;
    uint64_t p_memsz;
    uint64_t p_align;
} Elf64_Phdr;

typedef struct {
    uint8_t  e_ident[16];
    uint16_t e_type;
    uint16_t e_machine;
    uint32_t e_version;
    uint64_t e_entry;
    uint64_t e_phoff;
    uint64_t e_shoff;
    uint32_t e_flags;
    uint16_t e_ehsize;
    uint16_t e_phentsize;
    uint16_t e_phnum;
    uint16_t e_shentsize;
    uint16_t e_shnum;
    uint16_t e_shstrndx;
} Elf64_Ehdr;

typedef struct {
    int64_t  d_tag;
    uint64_t d_val;
} Elf64_Dyn;

typedef struct {
    uint32_t st_name;
    uint8_t  st_info;
    uint8_t  st_other;
    uint16_t st_shndx;
    uint64_t st_value;
    uint64_t st_size;
} Elf64_Sym;

typedef struct {
    uint64_t r_offset;
    uint64_t r_info;
    int64_t  r_addend;
} Elf64_Rela;

static inline long sc3(long nr, long a0, long a1, long a2) {
    long ret;
    __asm__ volatile ("syscall" : "=a"(ret) : "a"(nr), "D"(a0), "S"(a1), "d"(a2) : "rcx", "r11", "memory");
    return ret;
}

static inline long sc6(long nr, long a0, long a1, long a2, long a3, long a4, long a5) {
    long ret;
    register long r10 __asm__("r10") = a3;
    register long r8  __asm__("r8")  = a4;
    register long r9  __asm__("r9")  = a5;
    __asm__ volatile ("syscall" : "=a"(ret) : "a"(nr), "D"(a0), "S"(a1), "d"(a2), "r"(r10), "r"(r8), "r"(r9) : "rcx", "r11", "memory");
    return ret;
}

static __attribute__((noreturn)) void die(int code) {
    sc3(231, code, 0, 0);
    __builtin_unreachable();
}

static int str_eq(const char *a, const char *b) {
    size_t i = 0;
    while (a[i] && b[i]) {
        if (a[i] != b[i]) return 0;
        i++;
    }
    return a[i] == b[i];
}

typedef struct {
    uint64_t base;
    const Elf64_Sym *symtab;
    const char      *strtab;
    size_t           sym_limit;
} LoadedSo;

static uint64_t resolve_in_libs(const LoadedSo *libs, int nlibs, const char *name) {
    for (int l = 0; l < nlibs; l++) {
        for (size_t i = 1; i < libs[l].sym_limit; i++) {
            const Elf64_Sym *s = &libs[l].symtab[i];
            if (s->st_shndx != 0 && s->st_name != 0) {
                if (str_eq(libs[l].strtab + s->st_name, name)) {
                    return libs[l].base + s->st_value;
                }
            }
        }
    }
    return 0;
}

static void load_one_so(const char *soname, uint64_t lib_base, LoadedSo *out) {
    char path[128];
    long fd = -1;
    if (soname[0] == '/') {
        size_t p = 0;
        for (size_t i = 0; soname[i] && p + 1 < sizeof(path); i++) path[p++] = soname[i];
        path[p] = '\0';
        fd = sc6(257, -100, (long)(uintptr_t)path, 0, 0, 0, 0);
    } else {
        const char *dirs[3] = { "/lib/", "/usr/lib/", "/boot/" };
        for (int d = 0; d < 3 && fd < 0; d++) {
            size_t p = 0;
            for (size_t i = 0; dirs[d][i] && p + 1 < sizeof(path); i++) path[p++] = dirs[d][i];
            for (size_t i = 0; soname[i] && p + 1 < sizeof(path); i++) path[p++] = soname[i];
            path[p] = '\0';
            fd = sc6(257, -100, (long)(uintptr_t)path, 0, 0, 0, 0);
        }
    }
    if (fd < 0) die(80);

    uint8_t st[144];
    if (sc3(5, fd, (long)(uintptr_t)st, 0) != 0) die(81);
    int64_t fsize = *(int64_t *)(st + 48);
    if (fsize < 64 || fsize > 262144) die(82);

    long fbuf_addr = sc6(9, 0, (size_t)fsize, 3, 0x22, -1, 0);
    if (fbuf_addr <= 0) die(83);
    uint8_t *fbuf = (uint8_t *)(uintptr_t)fbuf_addr;
    long got = 0;
    while (got < fsize) {
        long n = sc3(0, fd, (long)(uintptr_t)(fbuf + got), fsize - got);
        if (n <= 0) break;
        got += n;
    }
    sc3(3, fd, 0, 0);
    if (got != fsize) die(84);

    const Elf64_Ehdr *eh = (const Elf64_Ehdr *)fbuf;
    const Elf64_Phdr *phs = (const Elf64_Phdr *)(fbuf + eh->e_phoff);
    uint64_t max_end = 0;
    const Elf64_Dyn *dyn = NULL;

    for (uint16_t i = 0; i < eh->e_phnum; i++) {
        if (phs[i].p_type == 1 && phs[i].p_memsz > 0) {
            uint64_t end = (phs[i].p_vaddr + phs[i].p_memsz + 0xFFFULL) & ~0xFFFULL;
            if (end > max_end) max_end = end;
        }
    }
    if (max_end == 0) die(85);

    /* Reserve & commit whole library span RW at lib_base (MAP_PRIVATE|MAP_FIXED|MAP_ANON = 0x32) */
    if (sc6(9, (long)lib_base, (long)max_end, 3, 0x32, -1, 0) != (long)lib_base) die(86);

    for (uint16_t i = 0; i < eh->e_phnum; i++) {
        if (phs[i].p_type == 1 && phs[i].p_filesz > 0) {
            uint8_t *dst = (uint8_t *)(uintptr_t)(lib_base + phs[i].p_vaddr);
            const uint8_t *src = fbuf + phs[i].p_offset;
            for (uint64_t b = 0; b < phs[i].p_filesz; b++) dst[b] = src[b];
        } else if (phs[i].p_type == 2) {
            dyn = (const Elf64_Dyn *)(uintptr_t)(lib_base + phs[i].p_vaddr);
        }
    }
    if (!dyn) die(87);

    uint64_t strtab_va = 0, symtab_va = 0, rela_va = 0, rela_sz = 0, syment = 24;
    for (size_t i = 0; dyn[i].d_tag != 0; i++) {
        uint64_t v = dyn[i].d_val;
        uint64_t va = (v < lib_base) ? (lib_base + v) : v;
        if (dyn[i].d_tag == 5) strtab_va = va;
        else if (dyn[i].d_tag == 6) symtab_va = va;
        else if (dyn[i].d_tag == 7) rela_va = va;
        else if (dyn[i].d_tag == 8) rela_sz = v;
        else if (dyn[i].d_tag == 11 && v > 0) syment = v;
    }

    if (rela_va && rela_sz) {
        const Elf64_Rela *relas = (const Elf64_Rela *)(uintptr_t)rela_va;
        size_t cnt = rela_sz / sizeof(Elf64_Rela);
        for (size_t r = 0; r < cnt; r++) {
            uint32_t rtype = (uint32_t)(relas[r].r_info & 0xFFFFFFFFULL);
            if (rtype == 8) { /* R_X86_64_RELATIVE */
                uint64_t *slot = (uint64_t *)(uintptr_t)(lib_base + relas[r].r_offset);
                *slot = (uint64_t)((int64_t)lib_base + relas[r].r_addend);
            }
        }
    }

    /* Enforce W^X on executable PT_LOAD segments via mprotect (10) */
    for (uint16_t i = 0; i < eh->e_phnum; i++) {
        if (phs[i].p_type == 1 && (phs[i].p_flags & 1)) {
            uint64_t pstart = (lib_base + phs[i].p_vaddr) & ~0xFFFULL;
            uint64_t pend = (lib_base + phs[i].p_vaddr + phs[i].p_memsz + 0xFFFULL) & ~0xFFFULL;
            if (sc3(10, (long)pstart, (long)(pend - pstart), 5) != 0) die(88);
        }
    }

    sc3(11, fbuf_addr, (long)fsize, 0);

    out->base = lib_base;
    out->symtab = (const Elf64_Sym *)(uintptr_t)symtab_va;
    out->strtab = (const char *)(uintptr_t)strtab_va;
    out->sym_limit = (strtab_va > symtab_va) ? ((strtab_va - symtab_va) / syment) : 64;
}

static void apply_app_relas(
    uint64_t app_bias,
    const Elf64_Rela *relas,
    size_t count,
    const Elf64_Sym *symtab,
    const char *strtab,
    const LoadedSo *libs,
    int nlibs
) {
    for (size_t i = 0; i < count; i++) {
        uint32_t rtype = (uint32_t)(relas[i].r_info & 0xFFFFFFFFULL);
        uint32_t sidx  = (uint32_t)(relas[i].r_info >> 32);
        if (rtype == 6 || rtype == 7 || rtype == 1) { /* GLOB_DAT, JUMP_SLOT, 64 */
            const char *name = strtab + symtab[sidx].st_name;
            uint64_t addr = resolve_in_libs(libs, nlibs, name);
            if (addr == 0 && symtab[sidx].st_shndx != 0) {
                addr = app_bias + symtab[sidx].st_value;
            }
            if (addr == 0) die(89);
            if (rtype == 1) addr = (uint64_t)((int64_t)addr + relas[i].r_addend);
            uint64_t *slot = (uint64_t *)(uintptr_t)(app_bias + relas[i].r_offset);
            *slot = addr;
        }
    }
}

__attribute__((used)) static uint64_t ld_main(uint64_t *sp) {
    uint64_t argc = sp[0];
    uint64_t *p = sp + 1 + argc + 1; /* skip argv + NULL */
    while (*p != 0) p++;             /* skip envp */
    p++;                             /* skip envp NULL -> auxv */

    uint64_t at_phdr = 0, at_phnum = 0, at_entry = 0;
    while (p[0] != 0) {
        if (p[0] == 3) at_phdr = p[1];
        else if (p[0] == 5) at_phnum = p[1];
        else if (p[0] == 9) at_entry = p[1];
        p += 2;
    }
    if (!at_phdr || !at_phnum || !at_entry) die(90);

    const Elf64_Phdr *phs = (const Elf64_Phdr *)(uintptr_t)at_phdr;
    uint64_t app_bias = 0;
    int found_bias = 0;
    for (uint64_t i = 0; i < at_phnum; i++) {
        if (phs[i].p_type == 6) { /* PT_PHDR */
            app_bias = at_phdr - phs[i].p_vaddr;
            found_bias = 1;
            break;
        }
    }
    if (!found_bias) {
        for (uint64_t i = 0; i < at_phnum; i++) {
            if (phs[i].p_type == 1 && phs[i].p_offset == 0) {
                app_bias = (at_phdr & ~0xFFFULL) - phs[i].p_vaddr;
                found_bias = 1;
                break;
            }
        }
    }

    const Elf64_Dyn *dyn = NULL;
    for (uint64_t i = 0; i < at_phnum; i++) {
        if (phs[i].p_type == 2) {
            dyn = (const Elf64_Dyn *)(uintptr_t)(app_bias + phs[i].p_vaddr);
            break;
        }
    }
    if (!dyn) return at_entry;

    uint64_t strtab_va = 0, symtab_va = 0;
    uint64_t rela_va = 0, rela_sz = 0, jmprel_va = 0, jmprel_sz = 0;
    for (size_t i = 0; dyn[i].d_tag != 0; i++) {
        uint64_t v = dyn[i].d_val;
        uint64_t va = (v < app_bias) ? (app_bias + v) : v;
        if (dyn[i].d_tag == 5) strtab_va = va;
        else if (dyn[i].d_tag == 6) symtab_va = va;
        else if (dyn[i].d_tag == 7) rela_va = va;
        else if (dyn[i].d_tag == 8) rela_sz = v;
        else if (dyn[i].d_tag == 23) jmprel_va = va;
        else if (dyn[i].d_tag == 2) jmprel_sz = v;
    }

    LoadedSo libs[4];
    int nlibs = 0;
    for (size_t i = 0; dyn[i].d_tag != 0 && nlibs < 4; i++) {
        if (dyn[i].d_tag == 1 && strtab_va) { /* DT_NEEDED */
            const char *soname = (const char *)(uintptr_t)(strtab_va + dyn[i].d_val);
            load_one_so(soname, 0x60000000ULL + (uint64_t)nlibs * 0x01000000ULL, &libs[nlibs]);
            nlibs++;
        }
    }

    const Elf64_Sym *symtab = (const Elf64_Sym *)(uintptr_t)symtab_va;
    const char *strtab = (const char *)(uintptr_t)strtab_va;
    if (rela_va && rela_sz) {
        apply_app_relas(app_bias, (const Elf64_Rela *)(uintptr_t)rela_va, rela_sz / sizeof(Elf64_Rela), symtab, strtab, libs, nlibs);
    }
    if (jmprel_va && jmprel_sz) {
        apply_app_relas(app_bias, (const Elf64_Rela *)(uintptr_t)jmprel_va, jmprel_sz / sizeof(Elf64_Rela), symtab, strtab, libs, nlibs);
    }

    return at_entry;
}

__attribute__((naked)) void _start(void) {
    __asm__ volatile (
        "movq %rsp, %rbx\n\t"
        "movq %rsp, %rdi\n\t"
        "andq $-16, %rsp\n\t"
        "call ld_main\n\t"
        "movq %rbx, %rsp\n\t"
        "xorl %edx, %edx\n\t"
        "jmp *%rax\n\t"
    );
}
