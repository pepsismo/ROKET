#define _GNU_SOURCE
#include <errno.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <unistd.h>

#include <glib.h>
#include <xfconf/xfconf.h>

static volatile sig_atomic_t g_quit = 0;

static void handle_sig(int sig) {
    (void)sig;
    g_quit = 1;
}

static const char *env_or(const char *name, const char *fallback) {
    const char *v = getenv(name);
    return (v && v[0]) ? v : fallback;
}

static pid_t spawn_argv(const char *path, char *const argv[]) {
    pid_t pid = fork();
    if (pid < 0) {
        return -1;
    }
    if (pid == 0) {
        execv(path, argv);
        _exit(127);
    }
    return pid;
}

static void stop_child(pid_t *pid_ptr) {
    pid_t pid = *pid_ptr;
    if (pid <= 0) {
        return;
    }
    *pid_ptr = -1;

    int status = 0;
    if (waitpid(pid, &status, WNOHANG) == pid) {
        return;
    }

    kill(pid, SIGTERM);
    for (int i = 0; i < 20; i++) {
        if (waitpid(pid, &status, WNOHANG) == pid) {
            return;
        }
        usleep(50000);
    }

    kill(pid, SIGKILL);
    waitpid(pid, &status, 0);
}

static int wait_for_unix_socket(const char *path, pid_t *child_pid, int max_iters, useconds_t step_us) {
    for (int i = 0; i < max_iters && !g_quit; i++) {
        if (child_pid && *child_pid > 0) {
            int status = 0;
            if (waitpid(*child_pid, &status, WNOHANG) == *child_pid) {
                *child_pid = -1;
                fprintf(stderr, "roket-session: child exited early waiting for %s (status=%d)\n", path, status);
                return -2;
            }
        }
        int fd = socket(AF_UNIX, SOCK_STREAM, 0);
        if (fd >= 0) {
            struct sockaddr_un addr;
            memset(&addr, 0, sizeof(addr));
            addr.sun_family = AF_UNIX;
            strncpy(addr.sun_path, path, sizeof(addr.sun_path) - 1);
            if (connect(fd, (struct sockaddr *)&addr, sizeof(addr)) == 0) {
                close(fd);
                return 0;
            }
            close(fd);
        }
        usleep(step_us);
    }
    return -1;
}

static int mkdir_p_simple(const char *path) {
    char buf[512];
    size_t len = strlen(path);
    if (len == 0 || len >= sizeof(buf)) {
        return -1;
    }
    memcpy(buf, path, len + 1);
    for (char *p = buf + 1; *p; p++) {
        if (*p == '/') {
            *p = '\0';
            if (mkdir(buf, 0755) != 0 && errno != EEXIST) {
                return -1;
            }
            *p = '/';
        }
    }
    if (mkdir(buf, 0755) != 0 && errno != EEXIST) {
        return -1;
    }
    return 0;
}

int main(int argc, char **argv) {
    int test_mode = 0;
    int demo_mode = 0;

    for (int i = 1; i < argc; i++) {
        if (strcmp(argv[i], "--test") == 0) {
            test_mode = 1;
        } else if (strcmp(argv[i], "--demo") == 0) {
            demo_mode = 1;
        }
    }
    if (!test_mode && !demo_mode) {
        demo_mode = 1;
    }

    signal(SIGTERM, handle_sig);
    signal(SIGINT, handle_sig);

    const char *runtime_dir = env_or("XDG_RUNTIME_DIR", "/tmp");
    const char *config_home = env_or("XDG_CONFIG_HOME", "/tmp/roket-config");
    const char *dbus_bin = env_or("ROKET_DBUS_BIN", "/bin/dbus-daemon-upstream.elf");
    const char *dbus_conf = env_or("ROKET_DBUS_CONF", "/etc/dbus-1/roket-session.conf");
    const char *xfconfd_bin = env_or("ROKET_XFCONFD_BIN", "/usr/lib/xfce4/xfconf/xfconfd");
    const char *comp_bin = env_or("ROKET_COMPOSITOR_BIN", "/bin/roket-compositor.elf");
    const char *about_bin = env_or("ROKET_ABOUT_BIN", "/bin/xfce4-about.elf");

    char dbus_sock[512];
    char dbus_addr[544];
    char wayland_sock[512];
    char config_arg[544];
    snprintf(dbus_sock, sizeof(dbus_sock), "%s/roket-dbus-session", runtime_dir);
    snprintf(dbus_addr, sizeof(dbus_addr), "unix:path=%s", dbus_sock);
    snprintf(wayland_sock, sizeof(wayland_sock), "%s/wayland-0", runtime_dir);
    snprintf(config_arg, sizeof(config_arg), "--config-file=%s", dbus_conf);

    pid_t dbus_pid = -1;
    pid_t xfconfd_pid = -1;
    pid_t comp_pid = -1;
    pid_t about_pid = -1;
    int xfconf_inited = 0;
    int rc = 0;

    if (mkdir_p_simple(config_home) != 0) {
        fprintf(stderr, "roket-session: failed to create %s\n", config_home);
        return 1;
    }
    unlink(dbus_sock);

    char *dbus_argv[] = {
        (char *)dbus_bin,
        config_arg,
        "--nofork",
        "--nopidfile",
        NULL,
    };
    dbus_pid = spawn_argv(dbus_bin, dbus_argv);
    if (dbus_pid < 0) {
        fprintf(stderr, "roket-session: failed to spawn dbus-daemon (%s)\n", dbus_bin);
        return 2;
    }

    if (wait_for_unix_socket(dbus_sock, &dbus_pid, 100, 50000) != 0) {
        fprintf(stderr, "roket-session: timeout waiting for %s\n", dbus_sock);
        rc = 3;
        goto cleanup;
    }

    setenv("XDG_RUNTIME_DIR", runtime_dir, 1);
    setenv("XDG_CONFIG_HOME", config_home, 1);
    setenv("DBUS_SESSION_BUS_ADDRESS", dbus_addr, 1);
    setenv("GDK_BACKEND", "wayland", 1);
    setenv("XCURSOR_PATH", "/usr/share/icons", 1);
    setenv("XCURSOR_THEME", "default", 1);

    char *xfconfd_argv[] = { (char *)xfconfd_bin, NULL };
    xfconfd_pid = spawn_argv(xfconfd_bin, xfconfd_argv);
    if (xfconfd_pid < 0) {
        fprintf(stderr, "roket-session: failed to spawn xfconfd (%s)\n", xfconfd_bin);
        rc = 4;
        goto cleanup;
    }

    XfconfChannel *ch = NULL;
    for (int attempt = 0; attempt < 20 && !g_quit; attempt++) {
        if (xfconfd_pid > 0) {
            int status = 0;
            if (waitpid(xfconfd_pid, &status, WNOHANG) == xfconfd_pid) {
                xfconfd_pid = -1;
                fprintf(stderr, "roket-session: xfconfd exited early (status=%d)\n", status);
                rc = 5;
                goto cleanup;
            }
        }
        GError *err = NULL;
        if (!xfconf_inited) {
            if (!xfconf_init(&err)) {
                if (err) {
                    g_error_free(err);
                }
                usleep(100000);
                continue;
            }
            xfconf_inited = 1;
        }
        ch = xfconf_channel_get("roket-session");
        if (ch && xfconf_channel_set_string(ch, "/desktop/theme", "roket-dark")) {
            break;
        }
        ch = NULL;
        usleep(100000);
    }

    if (!ch) {
        fprintf(stderr, "roket-session: failed to connect to xfconfd via D-Bus\n");
        rc = 5;
        goto cleanup;
    }

    if (!xfconf_channel_set_int(ch, "/panel/height", 24)) {
        fprintf(stderr, "roket-session: xfconf_channel_set_int(/panel/height) failed\n");
        rc = 6;
        goto cleanup;
    }

    gchar *theme = xfconf_channel_get_string(ch, "/desktop/theme", "");
    gint panel_h = xfconf_channel_get_int(ch, "/panel/height", 0);
    int cfg_ok = (theme && strcmp(theme, "roket-dark") == 0 && panel_h == 24);
    g_free(theme);

    xfconf_shutdown();
    xfconf_inited = 0;

    if (!cfg_ok) {
        fprintf(stderr, "roket-session: xfconf roundtrip mismatch (panel_h=%d)\n", panel_h);
        rc = 7;
        goto cleanup;
    }

    if (test_mode) {
        char *comp_argv[] = { (char *)comp_bin, "--test", NULL };
        comp_pid = spawn_argv(comp_bin, comp_argv);
        if (comp_pid < 0) {
            fprintf(stderr, "roket-session: failed to spawn compositor (%s)\n", comp_bin);
            rc = 8;
            goto cleanup;
        }
        int status = 0;
        while (waitpid(comp_pid, &status, 0) < 0 && errno == EINTR) {
        }
        comp_pid = -1;
        if (!WIFEXITED(status) || WEXITSTATUS(status) != 0) {
            fprintf(stderr, "roket-session: compositor --test failed (status=%d)\n", status);
            rc = 9;
            goto cleanup;
        }
    } else {
        printf("[roket-session] D-Bus + xfconfd ready (theme=roket-dark, panel_h=24). Launching compositor...\n");
        fflush(stdout);

        char *comp_argv[] = { (char *)comp_bin, "--demo", NULL };
        comp_pid = spawn_argv(comp_bin, comp_argv);
        if (comp_pid < 0) {
            fprintf(stderr, "roket-session: failed to spawn compositor (%s)\n", comp_bin);
            rc = 8;
            goto cleanup;
        }

        if (wait_for_unix_socket(wayland_sock, &comp_pid, 60, 50000) == 0 && access(about_bin, X_OK) == 0) {
            setenv("WAYLAND_DISPLAY", "wayland-0", 1);
            char *about_argv[] = { (char *)about_bin, NULL };
            about_pid = spawn_argv(about_bin, about_argv);
        }

        int status = 0;
        while (!g_quit) {
            pid_t w = waitpid(comp_pid, &status, WNOHANG);
            if (w == comp_pid) {
                comp_pid = -1;
                break;
            }
            if (about_pid > 0 && waitpid(about_pid, NULL, WNOHANG) == about_pid) {
                about_pid = -1;
            }
            usleep(50000);
        }
    }

cleanup:
    if (xfconf_inited) {
        xfconf_shutdown();
        xfconf_inited = 0;
    }
    stop_child(&about_pid);
    stop_child(&comp_pid);
    stop_child(&xfconfd_pid);
    stop_child(&dbus_pid);
    unlink(dbus_sock);

    if (test_mode && rc == 0) {
        printf("[TEST:roket-session] PASS (dbus+xfconfd+wayland+panel+gtk3)\n");
        fflush(stdout);
    }
    return rc;
}
