#ifndef _LINUX_PRINTK_H
#define _LINUX_PRINTK_H

#include <linux/types.h>

extern void roket_lkpi_log_bytes(const char *ptr, size_t len);
extern int printk(const char *fmt, ...);

#define KERN_INFO ""
#define KERN_WARN ""
#define KERN_ERR  ""

#define pr_info(fmt, ...) printk(fmt, ##__VA_ARGS__)
#define pr_warn(fmt, ...) printk(fmt, ##__VA_ARGS__)
#define pr_err(fmt, ...)  printk(fmt, ##__VA_ARGS__)
#define dev_info(dev, fmt, ...) ((void)(dev), printk(fmt, ##__VA_ARGS__))
#define dev_err(dev, fmt, ...)  ((void)(dev), printk(fmt, ##__VA_ARGS__))

#endif
