#ifndef _LINUX_INTERRUPT_H
#define _LINUX_INTERRUPT_H

#include <linux/types.h>

typedef int irqreturn_t;
#define IRQ_NONE    0
#define IRQ_HANDLED 1
#define IRQF_SHARED 0x80U

typedef irqreturn_t (*irq_handler_t)(int irq, void *dev_id);

extern int request_irq(u32 irq, irq_handler_t handler, u64 flags, const char *name, void *dev_id);
extern void free_irq(u32 irq, void *dev_id);

#endif
