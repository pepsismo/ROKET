#ifndef _LINUX_DMA_MAPPING_H
#define _LINUX_DMA_MAPPING_H

#include <linux/types.h>

#define DMA_BIT_MASK(n) (((n) == 64) ? ~0ULL : ((1ULL << (n)) - 1ULL))

extern void *dma_alloc_coherent(void *dev, size_t size, dma_addr_t *dma_handle, gfp_t gfp);
extern void dma_free_coherent(void *dev, size_t size, void *cpu_addr, dma_addr_t dma_handle);
extern int dma_set_mask_and_coherent(void *dev, u64 mask);

#endif
