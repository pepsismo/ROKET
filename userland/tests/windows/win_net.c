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

typedef struct {
    uint32_t fd_count;
    uint32_t _pad;
    SOCKET   fd_array[8];
} ws_fd_set_t;

typedef struct {
    int32_t tv_sec;
    int32_t tv_usec;
} ws_timeval_t;

__declspec(dllimport) int WSAStartup(uint16_t wVersionRequested, void *lpWSAData);
__declspec(dllimport) int WSACleanup(void);
__declspec(dllimport) SOCKET socket(int af, int type, int protocol);
__declspec(dllimport) int bind(SOCKET s, const void *name, int namelen);
__declspec(dllimport) int listen(SOCKET s, int backlog);
__declspec(dllimport) SOCKET accept(SOCKET s, void *addr, int *addrlen);
__declspec(dllimport) int select(int nfds, ws_fd_set_t *readfds, ws_fd_set_t *writefds, ws_fd_set_t *exceptfds, const ws_timeval_t *timeout);
__declspec(dllimport) int connect(SOCKET s, const void *name, int namelen);
__declspec(dllimport) int send(SOCKET s, const void *buf, int len, int flags);
__declspec(dllimport) int recv(SOCKET s, void *buf, int len, int flags);
__declspec(dllimport) int sendto(SOCKET s, const void *buf, int len, int flags, const void *to, int tolen);
__declspec(dllimport) int recvfrom(SOCKET s, void *buf, int len, int flags, void *from, int *fromlen);
__declspec(dllimport) int closesocket(SOCKET s);

__declspec(dllimport) HANDLE GetStdHandle(uint32_t nStdHandle);
__declspec(dllimport) const uint16_t *GetCommandLineW(void);
__declspec(dllimport) HANDLE CreateThread(void *lpAttr, uint64_t dwStackSize, uint32_t (*lpStart)(void *), void *lpParam, uint32_t dwFlags, uint32_t *lpTid);
__declspec(dllimport) uint32_t WaitForSingleObject(HANDLE hHandle, uint32_t dwMilliseconds);
__declspec(dllimport) int CloseHandle(HANDLE hObject);
__declspec(dllimport) int WriteFile(HANDLE hFile, const void *lpBuffer, uint32_t nBytes, uint32_t *lpWritten, void *lpOverlapped);
__declspec(dllimport) void ExitProcess(uint32_t uExitCode);

static uint16_t htons16(uint16_t v) {
    return (uint16_t)((v >> 8) | (v << 8));
}

static int cmdline_has_9090(const uint16_t *cmd) {
    if (!cmd) return 0;
    for (int i = 0; cmd[i] && cmd[i + 1] && cmd[i + 2] && cmd[i + 3]; i++) {
        if (cmd[i] == '9' && cmd[i + 1] == '0' && cmd[i + 2] == '9' && cmd[i + 3] == '0') {
            return 1;
        }
    }
    return 0;
}

static uint32_t ws2_loopback_client_thread(void *param) {
    uint16_t port = (uint16_t)(uintptr_t)param;
    SOCKET c = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    if (c == INVALID_SOCKET) return 1;
    sockaddr_in_t dst = { AF_INET, htons16(port), {127, 0, 0, 1}, {0} };
    if (connect(c, &dst, (int)sizeof(dst)) != 0) return 2;
    const char msg[] = "ws2-client-syn";
    if (send(c, msg, 14, 0) != 14) return 3;
    char rep[32] = {0};
    int n = recv(c, rep, (int)sizeof(rep), 0);
    if (n != 13 || rep[0] != 'w' || rep[12] != 'k') return 4;
    closesocket(c);
    return 0;
}

void win_net_main(void) {
    uint8_t wsa_buf[408];
    if (WSAStartup(0x0202, wsa_buf) != 0) ExitProcess(1);

    // Cross-ABI mode (`win_net.exe --client-9090`): connect to Linux ELF64 TCP server on 127.0.0.1:9090!
    if (cmdline_has_9090(GetCommandLineW())) {
        SOCKET c = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
        if (c == INVALID_SOCKET) ExitProcess(20);
        sockaddr_in_t lnx = { AF_INET, htons16(9090), {127, 0, 0, 1}, {0} };
        if (connect(c, &lnx, (int)sizeof(lnx)) != 0) ExitProcess(21);
        const char hello[] = "win32-to-linux-tcp";
        if (send(c, hello, 18, 0) != 18) ExitProcess(22);
        char reply[32] = {0};
        int rn = recv(c, reply, (int)sizeof(reply), 0);
        if (rn != 22 || reply[0] != 'r' || reply[21] != 'k') ExitProcess(23);
        closesocket(c);
        WSACleanup();
        ExitProcess(0);
    }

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

    // 4. Passive Winsock2 TCP Server: bind + listen + CreateThread client + accept on 127.0.0.1:9191
    SOCKET ls = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    if (ls == INVALID_SOCKET) ExitProcess(14);
    sockaddr_in_t srv_sa = { AF_INET, htons16(9191), {127, 0, 0, 1}, {0} };
    if (bind(ls, &srv_sa, (int)sizeof(srv_sa)) != 0) ExitProcess(15);
    if (listen(ls, 4) != 0) ExitProcess(16);

    /* Fase 4: ws2_32!select (@18) before client connects must return 0 with zero timeout */
    ws_fd_set_t rset = { 1, 0, { ls } };
    ws_timeval_t ztv = { 0, 0 };
    if (select(0, &rset, (void *)0, (void *)0, &ztv) != 0 || rset.fd_count != 0) ExitProcess(26);

    uint32_t cli_tid = 0;
    HANDLE th = CreateThread((void *)0, 0, ws2_loopback_client_thread, (void *)(uintptr_t)9191, 0, &cli_tid);
    if (!th) ExitProcess(17);

    /* Wait up to 2s via ws2_32!select until incoming client connection makes `ls` readable! */
    rset.fd_count = 1;
    rset.fd_array[0] = ls;
    ws_timeval_t wtv = { 2, 0 };
    if (select(0, &rset, (void *)0, (void *)0, &wtv) != 1 || rset.fd_count != 1 || rset.fd_array[0] != ls) {
        ExitProcess(27);
    }

    sockaddr_in_t peer_sa = {0};
    int peer_len = (int)sizeof(peer_sa);
    SOCKET cs = accept(ls, &peer_sa, &peer_len);
    if (cs == INVALID_SOCKET || peer_len != 16 || peer_sa.sin_addr[0] != 127) ExitProcess(18);

    char srx[32] = {0};
    if (recv(cs, srx, (int)sizeof(srx), 0) != 14 || srx[0] != 'w' || srx[11] != 's') ExitProcess(19);
    if (send(cs, "ws2-accept-ok", 13, 0) != 13) ExitProcess(24);
    closesocket(cs);
    closesocket(ls);

    if (WaitForSingleObject(th, 5000) != 0) ExitProcess(25);
    CloseHandle(th);

    WSACleanup();

    HANDLE stdout_h = GetStdHandle((uint32_t)-11);
    const char msg[] = "[TEST:win32-ws2] PASS (ws2_32.dll WSAStartup+UDP+ICMP+TCP-HTTP+listen+accept+select)\n";
    uint32_t written = 0;
    WriteFile(stdout_h, msg, (uint32_t)(sizeof(msg) - 1), &written, (void *)0);
    ExitProcess(0);
}

void _start(void) {
    win_net_main();
}
