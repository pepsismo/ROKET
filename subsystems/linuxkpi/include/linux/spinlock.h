#ifndef _LINUX_SPINLOCK_H
#define _LINUX_SPINLOCK_H

#include <linux/types.h>

typedef struct {
    volatile u32 locked;
} spinlock_t;

struct mutex {
    volatile u32 locked;
};

extern void roket_lkpi_spin_init(spinlock_t *lock);
extern u64 roket_lkpi_spin_lock_irqsave(spinlock_t *lock);
extern void roket_lkpi_spin_unlock_irqrestore(spinlock_t *lock, u64 flags);

extern void roket_lkpi_mutex_init(struct mutex *m);
extern void roket_lkpi_mutex_lock(struct mutex *m);
extern void roket_lkpi_mutex_unlock(struct mutex *m);

#define spin_lock_init(lock) roket_lkpi_spin_init(lock)
#define spin_lock_irqsave(lock, flags) do { (flags) = roket_lkpi_spin_lock_irqsave(lock); } while (0)
#define spin_unlock_irqrestore(lock, flags) roket_lkpi_spin_unlock_irqrestore(lock, flags)

#define mutex_init(m)   roket_lkpi_mutex_init(m)
#define mutex_lock(m)   roket_lkpi_mutex_lock(m)
#define mutex_unlock(m) roket_lkpi_mutex_unlock(m)

#endif
