.intel_syntax noprefix

.section .rodata
msg:
    .ascii "[TEST:linux-elf] PASS (auxv+brk+mmap+tls+pid)\n"
msg_end:
    .equ msg_len, msg_end - msg

.section .text
.global _start
_start:
    # 1. Verify Linux initial stack: argc == 1
    mov rax, [rsp]
    cmp rax, 1
    jne fail_argc

    # Walk past argv (NULL-terminated) and envp (NULL-terminated) to auxv
    # and verify AT_PAGESZ (6) == 4096.
    lea rbx, [rsp + 8]
.Lskip_argv:
    mov rax, [rbx]
    add rbx, 8
    test rax, rax
    jnz .Lskip_argv
.Lskip_envp:
    mov rax, [rbx]
    add rbx, 8
    test rax, rax
    jnz .Lskip_envp
.Lfind_pagesz:
    mov rax, [rbx]
    test rax, rax
    jz fail_auxv
    cmp rax, 6
    je .Lcheck_pagesz
    add rbx, 16
    jmp .Lfind_pagesz
.Lcheck_pagesz:
    mov rax, [rbx + 8]
    cmp rax, 4096
    jne fail_auxv

    # 2. Test sys_brk (12): query current brk, grow by 4096, write & read back
    mov rax, 12
    xor rdi, rdi
    syscall
    test rax, rax
    jz fail_brk
    mov r12, rax

    mov rax, 12
    lea rdi, [r12 + 4096]
    syscall
    cmp rax, r12
    jbe fail_brk

    mov rcx, 0x1122334455667788
    mov [r12], rcx
    cmp [r12], rcx
    jne fail_brk

    # 3. Test sys_mmap (9) anonymous + sys_munmap (11)
    mov rax, 9
    xor rdi, rdi
    mov rsi, 4096
    mov rdx, 3
    mov r10, 0x22
    mov r8, -1
    xor r9, r9
    syscall
    test rax, rax
    js fail_mmap
    mov r13, rax

    mov rcx, 0xAABBCCDD11223344
    mov [r13], rcx
    cmp [r13], rcx
    jne fail_mmap

    mov rax, 11
    mov rdi, r13
    mov rsi, 4096
    syscall
    test rax, rax
    jnz fail_munmap

    # 4. Test arch_prctl(ARCH_SET_FS = 0x1002) and read fs:[0] in Ring 3
    mov r14, 0x55AA66BB77CC88DD
    mov [r12 + 64], r14
    mov rax, 158
    mov rdi, 0x1002
    lea rsi, [r12 + 64]
    syscall
    test rax, rax
    jnz fail_tls

    mov rax, qword ptr fs:[0]
    cmp rax, r14
    jne fail_tls

    # 5. Test sys_getpid (39) and sys_gettid (186)
    mov rax, 39
    syscall
    test rax, rax
    jle fail_pid

    mov rax, 186
    syscall
    test rax, rax
    jle fail_pid

    # 6. Write PASS marker to stdout (fd=1) and exit cleanly (0)
    mov rax, 1
    mov rdi, 1
    lea rsi, [rip + msg]
    mov rdx, msg_len
    syscall
    cmp rax, msg_len
    jne fail_write

    xor rdi, rdi
    jmp do_exit

fail_argc:
    mov rdi, 10
    jmp do_exit
fail_auxv:
    mov rdi, 11
    jmp do_exit
fail_brk:
    mov rdi, 12
    jmp do_exit
fail_mmap:
    mov rdi, 13
    jmp do_exit
fail_munmap:
    mov rdi, 14
    jmp do_exit
fail_tls:
    mov rdi, 15
    jmp do_exit
fail_pid:
    mov rdi, 16
    jmp do_exit
fail_write:
    mov rdi, 17

do_exit:
    mov rax, 231
    syscall
    ud2
