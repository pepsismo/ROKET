#ifndef _LINUX_FIRMWARE_H
#define _LINUX_FIRMWARE_H

#include <linux/types.h>

struct firmware {
    size_t size;
    const u8 *data;
};

extern int request_firmware(const struct firmware **fw, const char *name, void *dev);
extern void release_firmware(const struct firmware *fw);

#endif
