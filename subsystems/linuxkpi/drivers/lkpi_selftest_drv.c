#include <linux/module.h>
#include <linux/pci.h>
#include <linux/slab.h>
#include <linux/dma-mapping.h>
#include <linux/spinlock.h>
#include <linux/delay.h>
#include <linux/workqueue.h>
#include <linux/firmware.h>

struct lkpi_selftest_priv {
    u32 magic;
    u32 work_ran;
    spinlock_t lock;
    struct mutex mtx;
    struct work_struct work;
};

static struct lkpi_selftest_priv *g_active_priv;
static int g_probed_ok;

static void selftest_work_cb(struct work_struct *w) {
    (void)w;
    if (g_active_priv) {
        g_active_priv->work_ran = 1;
    }
}

static int lkpi_selftest_probe(struct pci_dev *pdev, const struct pci_device_id *id) {
    (void)id;
    u16 vid = 0;
    u8 rev = 0;
    if (pci_read_config_word(pdev, PCI_VENDOR_ID_REG, &vid) != 0 || vid != pdev->vendor) {
        return -EIO;
    }
    if (pci_read_config_byte(pdev, 0x08, &rev) != 0) {
        return -EIO;
    }

    struct lkpi_selftest_priv *priv = kzalloc(sizeof(*priv), GFP_KERNEL);
    if (!priv) {
        return -ENOMEM;
    }
    priv->magic = 0x4C4B5049U; /* "LKPI" */
    g_active_priv = priv;

    pci_set_drvdata(pdev, priv);
    if (pci_get_drvdata(pdev) != priv) {
        kfree(priv);
        return -EIO;
    }

    spin_lock_init(&priv->lock);
    u64 flags = 0;
    spin_lock_irqsave(&priv->lock, flags);
    priv->magic ^= 0x1234U;
    spin_unlock_irqrestore(&priv->lock, flags);

    mutex_init(&priv->mtx);
    mutex_lock(&priv->mtx);
    priv->magic ^= 0x1234U;
    mutex_unlock(&priv->mtx);

    if (dma_set_mask_and_coherent(pdev, DMA_BIT_MASK(64)) != 0) {
        kfree(priv);
        return -EIO;
    }
    dma_addr_t dma_handle = 0;
    u32 *dma_buf = dma_alloc_coherent(pdev, 4096, &dma_handle, GFP_KERNEL);
    if (!dma_buf || dma_handle == 0) {
        kfree(priv);
        return -ENOMEM;
    }
    dma_buf[0] = 0xCAFEBABEU;
    if (dma_buf[0] != 0xCAFEBABEU) {
        dma_free_coherent(pdev, 4096, dma_buf, dma_handle);
        kfree(priv);
        return -EIO;
    }
    dma_free_coherent(pdev, 4096, dma_buf, dma_handle);

    u64 j0 = jiffies;
    udelay(50);
    (void)j0;

    INIT_WORK(&priv->work, selftest_work_cb);
    schedule_work(&priv->work);
    flush_work(&priv->work);
    if (!priv->work_ran) {
        kfree(priv);
        return -EIO;
    }

    const struct firmware *fw = NULL;
    int fw_rc = request_firmware(&fw, "nonexistent-lkpi-fw.bin", pdev);
    if (fw_rc != -ENOENT || fw != NULL) {
        if (fw) release_firmware(fw);
        kfree(priv);
        return -EIO;
    }

    g_probed_ok = 1;
    pr_info("[BOOT] LinuxKPI bound PCI %04x:%04x (rev=%02x, class=%06x)\n",
            pdev->vendor, pdev->device, rev, pdev->class_code);
    pr_info("[TEST:linuxkpi] PASS (c-pci-driver+kmalloc+dma+spinlock+workqueue+fw)\n");

    g_active_priv = NULL;
    kfree(priv);
    return 0;
}

static void lkpi_selftest_remove(struct pci_dev *pdev) {
    (void)pdev;
}

static const struct pci_device_id lkpi_selftest_ids[] = {
    { PCI_DEVICE_CLASS(0x060000U, 0xFFFF00U) },
    { 0 },
};

static struct pci_driver lkpi_selftest_driver = {
    .name = "roket_lkpi_selftest",
    .id_table = lkpi_selftest_ids,
    .probe = lkpi_selftest_probe,
    .remove = lkpi_selftest_remove,
};

int lkpi_selftest_init(void) {
    g_probed_ok = 0;
    int rc = pci_register_driver(&lkpi_selftest_driver);
    if (rc != 0) {
        return rc;
    }
    return g_probed_ok ? 0 : -ENODEV;
}

MODULE_LICENSE("Dual MIT/GPL");
MODULE_AUTHOR("roket");
MODULE_DESCRIPTION("LinuxKPI freestanding C PCI driver self-test");
