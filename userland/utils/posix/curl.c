#include <stdint.h>
#include <stddef.h>

#define AF_INET     2
#define SOCK_STREAM 1
#define SOCK_DGRAM  2
#define IPPROTO_TCP 6
#define IPPROTO_UDP 17

struct sockaddr_in {
    uint16_t sin_family;
    uint16_t sin_port;
    uint8_t  sin_addr[4];
    uint8_t  sin_zero[8];
};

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

static __attribute__((noreturn)) void sys_exit(int code) {
    sc3(231, code, 0, 0);
    __builtin_unreachable();
}

static size_t s_len(const char *s) {
    size_t n = 0;
    while (s[n]) n++;
    return n;
}

static void write_all(int fd, const char *buf, size_t n) {
    size_t off = 0;
    while (off < n) {
        long w = sc3(1, fd, (long)(uintptr_t)(buf + off), (long)(n - off));
        if (w <= 0) break;
        off += (size_t)w;
    }
}

static void puts_fd(int fd, const char *s) {
    write_all(fd, s, s_len(s));
}

static uint16_t htons16(uint16_t v) {
    return (uint16_t)((v >> 8) | (v << 8));
}

static int parse_ipv4(const char *s, uint8_t out[4]) {
    int octet = 0;
    int val = 0;
    int digits = 0;
    for (size_t i = 0; ; i++) {
        char c = s[i];
        if (c >= '0' && c <= '9') {
            val = val * 10 + (c - '0');
            if (val > 255) return -1;
            digits++;
        } else if (c == '.' || c == '\0') {
            if (digits == 0 || octet >= 4) return -1;
            out[octet++] = (uint8_t)val;
            val = 0;
            digits = 0;
            if (c == '\0') break;
        } else {
            return -1;
        }
    }
    return octet == 4 ? 0 : -1;
}

static int resolve_dns_a(const char *name, uint8_t out_ip[4]) {
    long fd = sc3(41, AF_INET, SOCK_DGRAM, IPPROTO_UDP);
    if (fd < 0) return -1;

    uint8_t pkt[256];
    for (size_t i = 0; i < sizeof(pkt); i++) pkt[i] = 0;
    pkt[0] = 0x12; pkt[1] = 0x34; /* txid */
    pkt[2] = 0x01; pkt[3] = 0x00; /* RD=1 */
    pkt[5] = 0x01;                /* QDCOUNT=1 */
    size_t pos = 12;
    const char *p = name;
    while (*p) {
        size_t l = 0;
        while (p[l] && p[l] != '.') l++;
        if (l == 0 || l > 63 || pos + 1 + l >= 200) {
            sc3(3, fd, 0, 0);
            return -1;
        }
        pkt[pos++] = (uint8_t)l;
        for (size_t k = 0; k < l; k++) pkt[pos++] = (uint8_t)p[k];
        p += l;
        if (*p == '.') p++;
    }
    pkt[pos++] = 0;
    pkt[pos++] = 0; pkt[pos++] = 1; /* QTYPE=A */
    pkt[pos++] = 0; pkt[pos++] = 1; /* QCLASS=IN */

    struct sockaddr_in dst = {0};
    dst.sin_family = AF_INET;
    dst.sin_port = htons16(53);
    dst.sin_addr[0] = 10; dst.sin_addr[1] = 0; dst.sin_addr[2] = 2; dst.sin_addr[3] = 3;

    if (sc6(44, fd, (long)(uintptr_t)pkt, (long)pos, 0, (long)(uintptr_t)&dst, sizeof(dst)) < 0) {
        sc3(3, fd, 0, 0);
        return -1;
    }

    uint8_t resp[512];
    long rlen = sc6(45, fd, (long)(uintptr_t)resp, sizeof(resp), 0, 0, 0);
    sc3(3, fd, 0, 0);
    if (rlen < 12) return -1;
    uint16_t ancount = (uint16_t)((resp[6] << 8) | resp[7]);
    if (ancount == 0) return -1;

    size_t off = pos;
    for (uint16_t a = 0; a < ancount && off + 12 <= (size_t)rlen; a++) {
        if ((resp[off] & 0xC0) == 0xC0) {
            off += 2;
        } else {
            while (off < (size_t)rlen && resp[off] != 0) off += 1 + resp[off];
            off++;
        }
        if (off + 10 > (size_t)rlen) break;
        uint16_t rtype = (uint16_t)((resp[off] << 8) | resp[off + 1]);
        uint16_t rdlen = (uint16_t)((resp[off + 8] << 8) | resp[off + 9]);
        off += 10;
        if (rtype == 1 && rdlen == 4 && off + 4 <= (size_t)rlen) {
            out_ip[0] = resp[off];
            out_ip[1] = resp[off + 1];
            out_ip[2] = resp[off + 2];
            out_ip[3] = resp[off + 3];
            return 0;
        }
        off += rdlen;
    }
    return -1;
}

__attribute__((used)) static void curl_main(uint64_t *sp) {
    uint64_t argc = sp[0];
    char **argv = (char **)(sp + 1);

    int include_hdrs = 0;
    int head_only = 0;
    uint64_t idx = 1;
    while (idx < argc && argv[idx][0] == '-') {
        if (argv[idx][1] == 'i' && argv[idx][2] == '\0') {
            include_hdrs = 1;
        } else if (argv[idx][1] == 'I' && argv[idx][2] == '\0') {
            head_only = 1;
        }
        idx++;
    }
    if (idx >= argc) {
        puts_fd(2, "usage: curl [-i|-I] http://<host>[:port][path]\n");
        sys_exit(2);
    }

    const char *url = argv[idx];
    const char pfx[] = "http://";
    for (size_t i = 0; i < 7; i++) {
        if (url[i] != pfx[i]) {
            puts_fd(2, "curl: only http:// URLs are supported\n");
            sys_exit(2);
        }
    }
    const char *hp = url + 7;
    char host[128];
    size_t hlen = 0;
    while (hp[hlen] && hp[hlen] != ':' && hp[hlen] != '/' && hlen + 1 < sizeof(host)) {
        host[hlen] = hp[hlen];
        hlen++;
    }
    host[hlen] = '\0';
    const char *rest = hp + hlen;

    uint16_t port = 80;
    if (*rest == ':') {
        rest++;
        uint32_t pv = 0;
        while (*rest >= '0' && *rest <= '9') {
            pv = pv * 10u + (uint32_t)(*rest - '0');
            rest++;
        }
        if (pv > 0 && pv <= 65535) port = (uint16_t)pv;
    }
    const char *path = (*rest == '/') ? rest : "/";

    uint8_t ip[4];
    if (parse_ipv4(host, ip) != 0) {
        if (resolve_dns_a(host, ip) != 0) {
            puts_fd(2, "curl: failed to resolve host\n");
            sys_exit(6);
        }
    }

    long fd = sc3(41, AF_INET, SOCK_STREAM, IPPROTO_TCP);
    if (fd < 0) sys_exit(7);

    struct sockaddr_in dst = {0};
    dst.sin_family = AF_INET;
    dst.sin_port = htons16(port);
    dst.sin_addr[0] = ip[0];
    dst.sin_addr[1] = ip[1];
    dst.sin_addr[2] = ip[2];
    dst.sin_addr[3] = ip[3];

    if (sc3(42, fd, (long)(uintptr_t)&dst, sizeof(dst)) < 0) {
        sc3(3, fd, 0, 0);
        puts_fd(2, "curl: connect failed\n");
        sys_exit(7);
    }

    char req[384];
    size_t r = 0;
    const char p1[] = "GET ";
    for (size_t i = 0; p1[i] && r + 1 < sizeof(req); i++) req[r++] = p1[i];
    for (size_t i = 0; path[i] && r + 1 < sizeof(req); i++) req[r++] = path[i];
    const char p2[] = " HTTP/1.1\r\nHost: ";
    for (size_t i = 0; p2[i] && r + 1 < sizeof(req); i++) req[r++] = p2[i];
    for (size_t i = 0; host[i] && r + 1 < sizeof(req); i++) req[r++] = host[i];
    const char p3[] = "\r\nUser-Agent: roket-curl/0.1\r\nConnection: close\r\n\r\n";
    for (size_t i = 0; p3[i] && r + 1 < sizeof(req); i++) req[r++] = p3[i];
    write_all((int)fd, req, r);

    char resp[2048];
    size_t total = 0;
    while (total < sizeof(resp)) {
        long n = sc3(0, fd, (long)(uintptr_t)(resp + total), (long)(sizeof(resp) - total));
        if (n <= 0) break;
        total += (size_t)n;
    }
    sc3(3, fd, 0, 0);

    if (total == 0) {
        puts_fd(2, "curl: empty reply\n");
        sys_exit(52);
    }

    size_t split = total;
    for (size_t i = 0; i + 4 <= total; i++) {
        if (resp[i] == '\r' && resp[i + 1] == '\n' && resp[i + 2] == '\r' && resp[i + 3] == '\n') {
            split = i + 4;
            break;
        }
    }

    if (include_hdrs) {
        write_all(1, resp, total);
    } else if (head_only) {
        write_all(1, resp, split);
    } else if (split < total) {
        write_all(1, resp + split, total - split);
    } else {
        write_all(1, resp, total);
    }
    sys_exit(0);
}

__attribute__((naked)) void _start(void) {
    __asm__ volatile (
        "movq %rsp, %rdi\n\t"
        "andq $-16, %rsp\n\t"
        "call curl_main\n\t"
        "ud2\n\t"
    );
}
