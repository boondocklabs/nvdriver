/* Host fixtures for the actual PCI adapter source; no physical device access. */
#include <stdint.h>
#include <stdbool.h>
#include <stdlib.h>
#include <stddef.h>
#include <string.h>
#include <limits.h>
#include <errno.h>
#include <assert.h>
typedef uint16_t u16;
typedef uint32_t u32;
typedef uint64_t u64;
typedef uint64_t resource_size_t;
#define __iomem
#define GFP_KERNEL 0
#define IORESOURCE_MEM 0x200
#define IORESOURCE_UNSET 0x20000000UL
#define PCI_COMMAND 0x04
#define PCI_COMMAND_MEMORY 0x02
#define PCI_COMMAND_MASTER 0x04
#define PCI_EXP_DEVSTA 0x0a
#define PCI_EXP_DEVSTA_TRPND 0x20
#define U16_MAX UINT16_MAX
#define PCI_BASE_CLASS_DISPLAY 3
#define PCIBIOS_SUCCESSFUL 0
#define PCI_DEVFN(slot,function) (((slot)<<3)|(function))
#define DMA_BIT_MASK(bits) ((bits)==64?UINT64_MAX:((1ULL<<(bits))-1))
#define READ_ONCE(v) (v)
#define WRITE_ONCE(v,n) ((v)=(n))
#define container_of(ptr,type,field) ((type*)((char*)(ptr)-offsetof(type,field)))
#ifndef KERNEL_VERSION
#define KERNEL_VERSION(a,b,c) (((a) << 16) + ((b) << 8) + (c))
#endif
#ifndef LINUX_VERSION_CODE
#define LINUX_VERSION_CODE KERNEL_VERSION(6, 18, 0)
#endif
#ifndef IS_ENABLED
#define NV_RS_ARG_PLACEHOLDER_1 0,
#define NV_RS_TAKE_SECOND(a, b, ...) b
#define NV_RS_IS_ENABLED_2(x) NV_RS_TAKE_SECOND(x 1, 0)
#define NV_RS_IS_ENABLED_1(x) NV_RS_IS_ENABLED_2(NV_RS_ARG_PLACEHOLDER_##x)
#define IS_ENABLED(option) NV_RS_IS_ENABLED_1(option)
#endif
static unsigned int fixture_pci_module_refs;
#define THIS_MODULE NULL
#define __module_get(m) ((void)(m), ++fixture_pci_module_refs)
#define module_put(m) do { (void)(m); assert(fixture_pci_module_refs); --fixture_pci_module_refs; } while (0)
struct mutex {int placeholder;};
#define DEFINE_MUTEX(name) struct mutex name = {0}
static void mutex_init(struct mutex*m){(void)m;}
static void mutex_lock(struct mutex*m){(void)m;}
static void mutex_unlock(struct mutex*m){(void)m;}
typedef struct { bool held; } raw_spinlock_t;
#define raw_spin_lock_init(lock) ((lock)->held = false)
#define raw_spin_lock_irqsave(lock, flags) do { \
    assert(!(lock)->held); (lock)->held = true; (flags) = 1; \
} while (0)
#define raw_spin_unlock_irqrestore(lock, flags) do { \
    assert((lock)->held && (flags) == 1); (lock)->held = false; \
} while (0)
struct kref {unsigned int count;};
static void kref_init(struct kref*k){k->count=1;}
static bool kref_get_unless_zero(struct kref*k){if(!k->count)return false;k->count++;return true;}
static void kref_put(struct kref*k,void(*release)(struct kref*)){assert(k->count);if(!--k->count)release(k);}
struct device {u64 mask,stream;bool locked;};
static inline bool device_trylock(struct device *d)
{ if (d->locked) return false; d->locked = true; return true; }
static inline void device_unlock(struct device *d)
{ assert(d->locked); d->locked = false; }
struct pci_driver {const char *name;};
struct pci_dev {struct pci_driver *driver;unsigned int vendor,class,domain,bus,slot,function;struct device dev;int references,enables,region,mappings;bool disconnected,master;resource_size_t start,length;unsigned long flags;
bool pcie, pending_timeout;
int command_read_error, device_status_read_error;
u16 device_status;
};
static int fail_at,allocations,warnings;
static struct pci_dev *current,*lookup_device;
static unsigned int lookup_calls,lookup_gets,lookup_puts,mmio_reads,mmio_writes;
#ifndef NV_RS_PCI_MOCK_MMIO_DWORDS
#define NV_RS_PCI_MOCK_MMIO_DWORDS 1024
#endif
static u32 mmio[NV_RS_PCI_MOCK_MMIO_DWORDS],config_space[1024];
static unsigned int config_reads;
static int config_read_error;
#define WARN_ON_ONCE(v) ((v)?(++warnings,true):false)
/* Kernel log lines: counted, not printed. */
static int dev_infos,dev_warns;
#define dev_info(d,...) ((void)(d),++dev_infos)
#define dev_warn(d,...) ((void)(d),++dev_warns)
static void *kzalloc(size_t n,int flags){(void)flags;if(fail_at==1)return NULL;void*p=calloc(1,n);if(p)allocations++;return p;}
static void kfree(void*p){if(p){allocations--;free(p);}}
static struct pci_dev*pci_dev_get(struct pci_dev*p){p->references++;return p;}
static void pci_dev_put(struct pci_dev*p){assert(p->references>1);p->references--;if(p==lookup_device)lookup_puts++;}
static struct pci_dev*pci_get_domain_bus_and_slot(int domain,unsigned int bus,unsigned int devfn){
 assert(domain>=0&&bus<=255&&devfn<=255);lookup_calls++;
 if(!lookup_device || lookup_device->domain!=(unsigned int)domain || lookup_device->bus!=bus || PCI_DEVFN(lookup_device->slot,lookup_device->function)!=devfn)return NULL;
 lookup_gets++;return pci_dev_get(lookup_device);
}
static int pci_read_config_dword(struct pci_dev*p,unsigned int offset,u32*value){
 assert(p==lookup_device&&offset<=0xffc&&!(offset&3));config_reads++;
 *value=config_read_error?UINT32_MAX:config_space[offset/4];return config_read_error;
}
static unsigned long pci_resource_flags(struct pci_dev*p,int bar){(void)bar;return p->flags;}
static resource_size_t pci_resource_start(struct pci_dev*p,int bar){(void)bar;return p->start;}
static resource_size_t pci_resource_len(struct pci_dev*p,int bar){(void)bar;return p->length;}
static int pci_enable_device_mem(struct pci_dev*p){if(fail_at==2)return -EIO;p->enables++;return 0;}
static void pci_disable_device(struct pci_dev*p){assert(p->enables);p->enables--;}
static int pci_request_region(struct pci_dev*p,int bar,const char*name){(void)bar;(void)name;if(fail_at==3||p->region)return -EBUSY;p->region=1;return 0;}
static void pci_release_region(struct pci_dev*p,int bar){(void)bar;assert(p->region);p->region=0;}
static void*pci_iomap(struct pci_dev*p,int bar,int length){(void)bar;(void)length;if(fail_at==4)return NULL;p->mappings++;return mmio;}
/* A partial mapping of one BAR; the mock has a single window. */
static void*pci_iomap_range(struct pci_dev*p,int bar,unsigned long offset,unsigned long length){(void)offset;return pci_iomap(p,bar,(int)length);}
static void pci_iounmap(struct pci_dev*p,void*mem){assert(mem==mmio&&p->mappings);p->mappings--;}
static int dma_set_mask_and_coherent(struct device*d,u64 mask){if(fail_at==5)return -EIO;d->mask=mask;d->stream=mask;return 0;}
/* `mask` is the coherent mask, `stream` the streaming one. */
static int dma_set_mask(struct device*d,u64 mask){if(fail_at==6)return -EIO;d->stream=mask;return 0;}
#define U32_MAX UINT32_MAX
/* The device's max DMA segment size (the mock maps no scatterlists). */
static void dma_set_max_seg_size(struct device*d,unsigned int size){(void)d;(void)size;}
static u64 dma_get_mask(struct device*d){return d->stream;}
static bool pci_dev_is_disconnected(struct pci_dev*p){return p->disconnected;}
static void pci_set_master(struct pci_dev*p){p->master=true;}
static void pci_clear_master(struct pci_dev*p){p->master=false;}
static bool pci_is_pcie(struct pci_dev *p)
{
    return p->pcie;
}
static int pci_read_config_word(struct pci_dev *p, int where, u16 *value)
{
    assert(where == PCI_COMMAND);
    *value = p->master ? PCI_COMMAND_MASTER : 0;
    return p->command_read_error;
}
static int pci_wait_for_pending_transaction(struct pci_dev *p)
{
    return !p->pending_timeout;
}
static int pcie_capability_read_word(struct pci_dev *p, int where, u16 *value)
{
    assert(where == PCI_EXP_DEVSTA);
    *value = p->device_status;
    return p->device_status_read_error;
}
#ifdef NV_RS_PCI_MOCK_FALCON
static u32 nv_rs_fixture_mmio_read(const u32 *address);
#endif
static u32 readl(const void *address)
{
    mmio_reads++;
    assert(address >= (void *)mmio && (const char *)address < (const char *)mmio + sizeof mmio);
#ifdef NV_RS_PCI_MOCK_FALCON
    return nv_rs_fixture_mmio_read(address);
#else
    return *(const u32 *)address;
#endif
}
static void writel(u32 value,void*address){mmio_writes++;assert(address>=(void*)mmio&&(char*)address<(char*)mmio+sizeof mmio);*(u32*)address=value;}
static inline void writel_relaxed(u32 value, void *address) { writel(value, address); }
static inline void iounmap(void *addr) { (void)addr; }
static inline void wmb(void) {}
