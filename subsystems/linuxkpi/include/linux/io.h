#ifndef _LINUX_IO_H
#define _LINUX_IO_H

#include <linux/types.h>

extern void __iomem *ioremap(u64 phys_addr, size_t size);
extern void iounmap(void __iomem *addr);

static inline u8 readb(const volatile void __iomem *addr) { return *(const volatile u8 *)addr; }
static inline u16 readw(const volatile void __iomem *addr) { return *(const volatile u16 *)addr; }
static inline u32 readl(const volatile void __iomem *addr) { return *(const volatile u32 *)addr; }
static inline u64 readq(const volatile void __iomem *addr) { return *(const volatile u64 *)addr; }

static inline void writeb(u8 v, volatile void __iomem *addr) { *(volatile u8 *)addr = v; }
static inline void writew(u16 v, volatile void __iomem *addr) { *(volatile u16 *)addr = v; }
static inline void writel(u32 v, volatile void __iomem *addr) { *(volatile u32 *)addr = v; }
static inline void writeq(u64 v, volatile void __iomem *addr) { *(volatile u64 *)addr = v; }

#endif
