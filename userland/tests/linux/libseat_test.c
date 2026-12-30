#define _POSIX_C_SOURCE 200809L
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/socket.h>
#include <unistd.h>
#include <libseat.h>

static int g_enabled = 0;

static void handle_enable_seat(struct libseat *seat, void *userdata) {
    (void)seat;
    *(int *)userdata = 1;
}

static void handle_disable_seat(struct libseat *seat, void *userdata) {
    (void)userdata;
    libseat_disable_seat(seat);
}

static const struct libseat_seat_listener g_listener = {
    .enable_seat = handle_enable_seat,
    .disable_seat = handle_disable_seat,
};

struct roket_ucred {
    int32_t pid;
    uint32_t uid;
    uint32_t gid;
};

int main(void) {
    /* 1. Verify SO_PEERCRED used by upstream seatd */
    int sv[2] = { -1, -1 };
    if (socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, sv) != 0) return 1;
    struct roket_ucred cred = {0};
    socklen_t clen = sizeof(cred);
    if (getsockopt(sv[0], SOL_SOCKET, SO_PEERCRED, &cred, &clen) != 0 || clen != 12 || cred.pid <= 0) {
        return 2;
    }
    close(sv[0]);
    close(sv[1]);

    /* 2. Open upstream libseat (0.9.3) noop backend */
    setenv("LIBSEAT_BACKEND", "noop", 1);
    struct libseat *seat = libseat_open_seat(&g_listener, &g_enabled);
    if (!seat) return 3;
    if (libseat_dispatch(seat, 0) < 0) return 4;
    if (!g_enabled) return 5;
    const char *name = libseat_seat_name(seat);
    if (!name || name[0] == '\0') return 6;
    if (libseat_close_seat(seat) != 0) return 7;

    printf("[TEST:upstream-libseat] PASS (refs/seatd-0.9.3+libseat.so.1+ld-musl)\n");
    fflush(stdout);
    return 0;
}
