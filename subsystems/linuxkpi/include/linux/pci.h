#ifndef _LINUX_PCI_H
#define _LINUX_PCI_H

#include <linux/types.h>

#define PCI_ANY_ID (~0U)
#define PCI_VENDOR_ID_REG  0x00
#define PCI_DEVICE_ID_REG  0x02

#define PCI_DEVICE(vend, dev) \
    .vendor = (vend), .device = (dev), \
    .subvendor = PCI_ANY_ID, .subdevice = PCI_ANY_ID

#define PCI_DEVICE_CLASS(dev_class, dev_class_mask) \
    .vendor = PCI_ANY_ID, .device = PCI_ANY_ID, \
    .subvendor = PCI_ANY_ID, .subdevice = PCI_ANY_ID, \
    .class = (dev_class), .class_mask = (dev_class_mask)

struct pci_device_id {
    u32 vendor, device;
    u32 subvendor, subdevice;
    u32 class, class_mask;
    size_t driver_data;
};

struct pci_dev {
    u16 vendor;
    u16 device;
    u8 bus_num;
    u8 slot_num;
    u8 func_num;
    u8 irq;
    u32 class_code;
    void *driver_data;
    u64 bar_start[6];
    u64 bar_len[6];
};

struct pci_driver {
    const char *name;
    const struct pci_device_id *id_table;
    int (*probe)(struct pci_dev *dev, const struct pci_device_id *id);
    void (*remove)(struct pci_dev *dev);
};

extern int pci_register_driver(struct pci_driver *drv);
extern void pci_unregister_driver(struct pci_driver *drv);
extern int pci_enable_device(struct pci_dev *dev);
extern void pci_disable_device(struct pci_dev *dev);
extern void pci_set_master(struct pci_dev *dev);
extern u64 pci_resource_start(struct pci_dev *dev, int bar);
extern u64 pci_resource_len(struct pci_dev *dev, int bar);
extern void __iomem *pci_iomap(struct pci_dev *dev, int bar, size_t maxlen);
extern void pci_iounmap(struct pci_dev *dev, void __iomem *addr);
extern int pci_read_config_byte(struct pci_dev *dev, int where, u8 *val);
extern int pci_read_config_word(struct pci_dev *dev, int where, u16 *val);
extern int pci_read_config_dword(struct pci_dev *dev, int where, u32 *val);
extern int pci_write_config_byte(struct pci_dev *dev, int where, u8 val);
extern int pci_write_config_word(struct pci_dev *dev, int where, u16 val);
extern int pci_write_config_dword(struct pci_dev *dev, int where, u32 val);
extern void pci_set_drvdata(struct pci_dev *dev, void *data);
extern void *pci_get_drvdata(struct pci_dev *dev);

#endif
