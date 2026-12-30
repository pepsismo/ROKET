#ifndef _LINUX_DELAY_H
#define _LINUX_DELAY_H

#include <linux/types.h>

#define HZ 100

extern u64 roket_lkpi_jiffies(void);
#define jiffies roket_lkpi_jiffies()

extern void udelay(u64 usecs);
extern void mdelay(u64 msecs);
extern void msleep(u32 msecs);

#endif
