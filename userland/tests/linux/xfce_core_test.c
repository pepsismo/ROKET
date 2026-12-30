#include <stdio.h>
#include <string.h>
#include <libxfce4util/libxfce4util.h>
#include <dbus/dbus.h>

int main(void) {
    /* 1. libxfce4util version + INI config (XfceRc) */
    const gchar *ver = xfce_version_string();
    if (!ver || ver[0] == '\0') return 1;

    XfceRc *rc = xfce_rc_simple_open("/tmp/xfce_test.rc", FALSE);
    if (!rc) return 2;
    xfce_rc_set_group(rc, "roket");
    xfce_rc_write_entry(rc, "desktop", "roket-xfce");
    xfce_rc_close(rc);

    rc = xfce_rc_simple_open("/tmp/xfce_test.rc", TRUE);
    if (!rc) return 3;
    xfce_rc_set_group(rc, "roket");
    const gchar *val = xfce_rc_read_entry(rc, "desktop", "");
    int ok = (val && strcmp(val, "roket-xfce") == 0);
    xfce_rc_close(rc);
    if (!ok) return 4;

    /* 2. libdbus-1 version + DBusMessage creation */
    int maj = 0, min = 0, mic = 0;
    dbus_get_version(&maj, &min, &mic);
    if (maj != 1) return 5;

    DBusMessage *msg = dbus_message_new_method_call(
        "org.xfce.Xfconf",
        "/org/xfce/Xfconf",
        "org.xfce.Xfconf",
        "GetProperty"
    );
    if (!msg) return 6;
    const char *iface = dbus_message_get_interface(msg);
    if (!iface || strcmp(iface, "org.xfce.Xfconf") != 0) {
        dbus_message_unref(msg);
        return 7;
    }
    dbus_message_unref(msg);

    printf("[TEST:upstream-xfce-core] PASS (refs/dbus+refs/libxfce4util+refs/xfconf+ld-musl)\n");
    fflush(stdout);
    return 0;
}
