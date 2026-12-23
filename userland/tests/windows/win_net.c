#include <stdint.h>

typedef uint64_t SOCKET;
typedef void *HANDLE;

#define INVALID_SOCKET ((SOCKET)(~0ULL))
#define AF_INET        2
#define SOCK_STREAM    1
#define SOCK_DGRAM     2
#define IPPROTO_ICMP   1
#define IPPROTO_TCP    6
#define IPPROTO_UDP    17

typedef struct {
    int16_t  sin_family;
    uint16_t sin_port;
    uint8_t  sin_addr[4];
    uint8_t  sin_zero[8];
} sockaddr_in_t;

__declspec(dllimport) int WSAStartup(uint16_t wVersionRequested, void *lpWSAData);
__declspec(dllimport) int WSACleanup(void);
__declspec(dllimport) SOCKET socket(int af, int type, int protocol);
__declspec(dllimport) int bind(SOCKET s, const void *name, int namelen);
__declspec(dllimport) int connect(SOCKET s, const void *name, int namelen);
__declspec(dllimport) int send(SOCKET s, const void *buf, int len, int flags);
__declspec(dllimport) int recv(SOCKET s, void *buf, int len, int flags);
__declspec(dllimport) int sendto(SOCKET s, const void *buf, int len, int flags, const void *to, int tolen);
__declspec(dllimport) int recvfrom(SOCKET s, void *buf, int len, int flags, void *from, int *fromlen);
__declspec(dllimport) int closesocket(SOCKET s);

__declspec(dllimport) HANDLE GetStdHandle(uint32_t nStdHandle);
__declspec(dllimport) int WriteFile(HANDLE hFile, const void *lpBuffer, uint32_t nBytes, uint32_t *lpWritten, void *lpOverlapped);
__declspec(dllimport) void ExitProcess(uint32_t uExitCode);

static uint16_t htons16(uint16_t v) {
    return (uint16_t)((v >> 8) | (v << 8));
}

void win_net_main(void) {
    uint8_t wsa_buf[408];
    if (WSAStartup(0x0202, wsa_buf) != 0) ExitProcess(1);

    // 1. UDP socket + bind test
    SOCKET u = socket(AF_INET, SOCK_DGRAM, IPPROTO_UDP);
    if (u == INVALID_SOCKET) ExitProcess(2);

    sockaddr_in_t local_sa = { AF_INET, htons16(54321), {10, 0, 2, 15}, {0} };
    if (bind(u, &local_sa, (int)sizeof(local_sa)) != 0) ExitProcess(3);
    if (closesocket(u) != 0) ExitProcess(4);

    // 2. ICMP datagram echo round-trip against QEMU SLIRP gateway 10.0.2.2
    SOCKET ic = socket(AF_INET, SOCK_DGRAM, IPPROTO_ICMP);
    if (ic == INVALID_SOCKET) ExitProcess(5);

    sockaddr_in_t gw_sa = { AF_INET, 0, {10, 0, 2, 2}, {0} };
    uint8_t echo_req[16] = { 8, 0, 0, 0, 0, 0, 0, 7, 'w', 's', '2', '_', 'p', 'i', 'n', 'g' };
    if (sendto(ic, echo_req, (int)sizeof(echo_req), 0, &gw_sa, (int)sizeof(gw_sa)) != (int)sizeof(echo_req)) {
        ExitProcess(6);
    }

    uint8_t echo_rep[64];
    sockaddr_in_t from_sa = {0};
    int from_len = (int)sizeof(from_sa);
    int n = recvfrom(ic, echo_rep, (int)sizeof(echo_rep), 0, &from_sa, &from_len);
    if (n < 16 || echo_rep[0] != 0 || echo_rep[7] != 7 || from_sa.sin_addr[0] != 10) {
        ExitProcess(7);
    }

    if (closesocket(ic) != 0) ExitProcess(8);

    // 3. TCP SOCK_STREAM connect + send + recv HTTP/1.0 GET against 10.0.2.100:80
    SOCKET ts = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    if (ts == INVALID_SOCKET) ExitProcess(9);
    sockaddr_in_t http_sa = { AF_INET, htons16(80), {10, 0, 2, 100}, {0} };
    if (connect(ts, &http_sa, (int)sizeof(http_sa)) != 0) ExitProcess(10);
    const char http_req[] = "GET / HTTP/1.0\r\n\r\n";
    if (send(ts, http_req, (int)(sizeof(http_req) - 1), 0) != (int)(sizeof(http_req) - 1)) ExitProcess(11);
    char http_rep[128];
    int hn = recv(ts, http_rep, (int)sizeof(http_rep), 0);
    if (hn < 12 || http_rep[0] != 'H' || http_rep[9] != '2') ExitProcess(12);
    if (closesocket(ts) != 0) ExitProcess(13);

    WSACleanup();

    HANDLE stdout_h = GetStdHandle((uint32_t)-11);
    const char msg[] = "[TEST:win32-ws2] PASS (ws2_32.dll WSAStartup+UDP+ICMP+TCP-HTTP)\n";
    uint32_t written = 0;
    WriteFile(stdout_h, msg, (uint32_t)(sizeof(msg) - 1), &written, (void *)0);
    ExitProcess(0);
}

void _start(void) {
    win_net_main();
}
