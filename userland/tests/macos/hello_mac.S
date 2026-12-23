.intel_syntax noprefix
.section .text
.global _start

_start:
    # Reserve 64 bytes on stack for VFS read buffer (keep 16-byte alignment)
    sub rsp, 64

    # 1. BSD getpid() -> 0x2000014
    mov rax, 0x2000014
    syscall
    jc .fail_pid
    test rax, rax
    jz .fail_pid

    # 2. BSD mmap(0, 4096, PROT_READ|PROT_WRITE=3, MAP_PRIVATE|MAP_ANON=0x1002, -1, 0) -> 0x20000C5
    mov rax, 0x20000C5
    xor rdi, rdi
    mov rsi, 4096
    mov rdx, 3
    mov r10, 0x1002
    mov r8, -1
    xor r9, r9
    syscall
    jc .fail_mmap
    mov r12, rax

    # Write & verify magic value in mapped anonymous page
    mov dword ptr [r12], 0x4D414330
    cmp dword ptr [r12], 0x4D414330
    jne .fail_mmap

    # 3. BSD munmap(r12, 4096) -> 0x2000049
    mov rax, 0x2000049
    mov rdi, r12
    mov rsi, 4096
    syscall
    jc .fail_munmap

    # 4. BSD open("/boot/limine/limine.conf", O_RDONLY=0, 0) -> 0x2000005
    mov rax, 0x2000005
    lea rdi, [rip + path_limine]
    xor rsi, rsi
    xor rdx, rdx
    syscall
    jc .fail_open
    mov r13, rax

    # 5. BSD read(fd, rsp, 16) -> 0x2000003
    mov rax, 0x2000003
    mov rdi, r13
    mov rsi, rsp
    mov rdx, 16
    syscall
    jc .fail_read
    cmp rax, 7
    jl .fail_read
    cmp byte ptr [rsp], 't'
    jne .fail_read

    # 6. BSD close(fd) -> 0x2000006
    mov rax, 0x2000006
    mov rdi, r13
    syscall
    jc .fail_close

    # 7. BSD socket(AF_INET=2, SOCK_DGRAM=2, IPPROTO_ICMP=1) -> 0x2000061 (97)
    mov rax, 0x2000061
    mov rdi, 2
    mov rsi, 2
    mov rdx, 1
    syscall
    jc .fail_sock
    mov r14, rax

    # 8. BSD sendto(s, icmp_req, 16, 0, &darwin_sa, 16) -> 0x2000085 (133)
    mov rax, 0x2000085
    mov rdi, r14
    lea rsi, [rip + icmp_req]
    mov rdx, 16
    xor r10, r10
    lea r8, [rip + darwin_gw_sa]
    mov r9, 16
    syscall
    jc .fail_sock

    # 9. BSD recvfrom(s, rsp, 32, 0, 0, 0) -> 0x200001D (29)
    mov rax, 0x200001D
    mov rdi, r14
    mov rsi, rsp
    mov rdx, 32
    xor r10, r10
    xor r8, r8
    xor r9, r9
    syscall
    jc .fail_sock
    cmp rax, 16
    jl .fail_sock
    cmp byte ptr [rsp], 0
    jne .fail_sock

    # Close socket
    mov rax, 0x2000006
    mov rdi, r14
    syscall
    jc .fail_sock

    # 10. BSD write(1, msg_pass, msg_pass_len) -> 0x2000004
    mov rax, 0x2000004
    mov rdi, 1
    lea rsi, [rip + msg_pass]
    mov rdx, msg_pass_end - msg_pass
    syscall

    # 11. BSD exit(0) -> 0x2000001
    mov rax, 0x2000001
    xor rdi, rdi
    syscall
    ud2

.fail_pid:
    mov rdi, 1
    jmp .fail_exit
.fail_mmap:
    mov rdi, 2
    jmp .fail_exit
.fail_munmap:
    mov rdi, 3
    jmp .fail_exit
.fail_open:
    mov rdi, 4
    jmp .fail_exit
.fail_read:
    mov rdi, 5
    jmp .fail_exit
.fail_close:
    mov rdi, 6
    jmp .fail_exit
.fail_sock:
    mov rdi, 7
.fail_exit:
    mov rax, 0x2000001
    syscall
    ud2

path_limine:
    .asciz "/boot/limine/limine.conf"

darwin_gw_sa:
    .byte 16, 2, 0, 0, 10, 0, 2, 2
    .quad 0

icmp_req:
    .byte 8, 0, 0, 0, 0, 0, 0, 9
    .ascii "mac_ping"

msg_pass:
    .ascii "[TEST:macos-macho] PASS (macho64+bsd-syscalls+mmap+vfs+sockets)\n"
msg_pass_end:
