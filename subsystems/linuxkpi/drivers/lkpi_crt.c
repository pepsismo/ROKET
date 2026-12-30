#include <stdarg.h>
#include <linux/printk.h>

static void buf_putc(char *buf, size_t cap, size_t *pos, char c) {
    if (*pos + 1 < cap) {
        buf[(*pos)++] = c;
    }
}

static void buf_puts(char *buf, size_t cap, size_t *pos, const char *s) {
    if (!s) s = "(null)";
    while (*s) buf_putc(buf, cap, pos, *s++);
}

static void buf_put_uint(char *buf, size_t cap, size_t *pos, u64 v, u32 base, int width) {
    static const char digits[] = "0123456789abcdef";
    char tmp[24];
    int len = 0;
    if (v == 0) {
        tmp[len++] = '0';
    } else {
        while (v > 0 && len < 24) {
            tmp[len++] = digits[v % base];
            v /= base;
        }
    }
    while (len < width && len < 24) {
        tmp[len++] = '0';
    }
    while (len > 0) {
        buf_putc(buf, cap, pos, tmp[--len]);
    }
}

int printk(const char *fmt, ...) {
    char buf[256];
    size_t pos = 0;
    va_list ap;
    va_start(ap, fmt);

    while (fmt && *fmt) {
        if (*fmt != '%') {
            buf_putc(buf, sizeof(buf), &pos, *fmt++);
            continue;
        }
        fmt++;
        int width = 0;
        if (*fmt == '0') {
            fmt++;
            while (*fmt >= '0' && *fmt <= '9') {
                width = width * 10 + (*fmt - '0');
                fmt++;
            }
        }
        int is_long = 0;
        if (*fmt == 'l') {
            is_long = 1;
            fmt++;
        }
        switch (*fmt) {
            case 's':
                buf_puts(buf, sizeof(buf), &pos, va_arg(ap, const char *));
                break;
            case 'd': {
                s64 v = is_long ? va_arg(ap, s64) : (s64)va_arg(ap, int);
                if (v < 0) {
                    buf_putc(buf, sizeof(buf), &pos, '-');
                    buf_put_uint(buf, sizeof(buf), &pos, (u64)(-v), 10, width);
                } else {
                    buf_put_uint(buf, sizeof(buf), &pos, (u64)v, 10, width);
                }
                break;
            }
            case 'u': {
                u64 v = is_long ? va_arg(ap, u64) : (u64)va_arg(ap, unsigned int);
                buf_put_uint(buf, sizeof(buf), &pos, v, 10, width);
                break;
            }
            case 'x': {
                u64 v = is_long ? va_arg(ap, u64) : (u64)va_arg(ap, unsigned int);
                buf_put_uint(buf, sizeof(buf), &pos, v, 16, width);
                break;
            }
            case 'p': {
                buf_puts(buf, sizeof(buf), &pos, "0x");
                buf_put_uint(buf, sizeof(buf), &pos, (u64)va_arg(ap, const void *), 16, 0);
                break;
            }
            case '%':
                buf_putc(buf, sizeof(buf), &pos, '%');
                break;
            default:
                buf_putc(buf, sizeof(buf), &pos, '?');
                break;
        }
        if (*fmt) fmt++;
    }

    va_end(ap);
    roket_lkpi_log_bytes(buf, pos);
    return (int)pos;
}
