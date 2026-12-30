#ifndef _LINUX_WORKQUEUE_H
#define _LINUX_WORKQUEUE_H

#include <linux/types.h>

struct work_struct {
    void (*func)(struct work_struct *work);
    volatile u32 pending;
};

#define INIT_WORK(_work, _func) do { \
    (_work)->func = (_func); \
    (_work)->pending = 0; \
} while (0)

extern bool roket_lkpi_schedule_work(struct work_struct *work);
extern bool roket_lkpi_flush_work(struct work_struct *work);

static inline bool schedule_work(struct work_struct *work) {
    return roket_lkpi_schedule_work(work);
}

static inline bool flush_work(struct work_struct *work) {
    return roket_lkpi_flush_work(work);
}

#endif
