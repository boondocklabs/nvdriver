// SPDX-License-Identifier: MIT
/* Guest-only exercise of production Linux adapters, not an NVIDIA HAL. */
#include <linux/module.h>
#include <linux/pci.h>
#include <linux/page_ref.h>
#include <linux/completion.h>
#include <linux/delay.h>
#include <linux/jiffies.h>
#include <linux/iommu.h>
#include <linux/mm.h>
#include <linux/mman.h>
#include <linux/uaccess.h>
#include <linux/slab.h>
#include <linux/mm.h>
#include <linux/kthread.h>
#include <linux/fs.h>
#include <linux/file.h>
#include <linux/fdtable.h>
#include <linux/interrupt.h>
#include <linux/string.h>
#include <linux/dma-buf.h>
#include <linux/err.h>
#include "rmapi_node.h"
#include "registry_adapter.h"
#include "pci_adapter.h"
#include "dma_adapter.h"
#include "irq_adapter.h"
#include "thread_adapter.h"
#include "scheduling_adapter.h"
#include "hwmon_adapter.h"
#include "gpu_owner.h"
#include "event_work_adapter.h"
#include "system_memory_bridge.h"
#include "rom_fw_test.h"
#include "rom_acpi_adapter.h"
#include <linux/acpi.h>
#include "fault_word_test.h"
#include "uvm_node.h"
#include "nv_rs_kms_abi.h"
#include "dmabuf_p2p.h"
#include <linux/version.h>
#if LINUX_VERSION_CODE >= KERNEL_VERSION(6, 12, 0)
#include <linux/unaligned.h>
#else
#include <asm/unaligned.h>
#endif
extern int nv_rs_modeset_dma_alloc(u32 gpu_id, u64 size,
                                  struct nv_rs_modeset_dma_buf *out);
extern void nv_rs_modeset_dma_free(struct nv_rs_modeset_dma_buf *buf);
void *nv_rs_uvm_kvzalloc(size_t size);
void nv_rs_uvm_kvfree(void *ptr);
extern void nv_rs_uvm_dma_lock_init(void);
extern void nv_rs_uvm_drain_cpu_dma_ht(void);
extern u64 nv_rs_uvm_cpu_to_dma(u32 gpu_id, void *cpu);
extern u64 nv_rs_uvm_cpu_to_phys(void *cpu);
extern int nv_rs_uvm_alloc_pt_page(u64 *phys, void **cpu);
extern void nv_rs_uvm_free_pt_page(void *cpu);
extern void nv_rs_uvm_write32(void *cpu, u32 offset, u32 value);
extern void nv_rs_uvm_write64(void *cpu, u32 offset, u64 value);
extern struct page *nv_rs_uvm_dma_page_get(void *cpu);
extern void nv_rs_uvm_dma_page_put(struct page *page);
extern void nv_rs_uvm_unmap_cpu_dma(void *cpu);
extern int nv_rs_uvm_alloc_pt_page_for_dev(void *, u64 *, void **);
extern void nv_rs_uvm_free_pt_page_for_dev(void *, void *, u64);
extern int nv_rs_uvm_alloc_fault_ring(u32, u64 *, void **, void **, u32 *);
extern void nv_rs_uvm_free_fault_ring(void *, void *, u64);
extern size_t vm_rust_backing_size(void);
extern size_t vm_rust_backing_align(void);
extern int vm_rust_backing(struct nv_rs_pci *, void *, size_t);
extern size_t vm_gpu_lease_size(void);
extern int vm_gpu_lease_acquire(void *, void *);
extern bool vm_gpu_lease_ready(void *);
extern void vm_gpu_lease_drop(void *);
extern size_t vm_gpu_registers_size(void);
extern int vm_gpu_registers_acquire(void *,void *);
extern int vm_gpu_registers_read(void *,u32,u32 *);
extern int vm_gpu_registers_write(void *,u32,u32);
extern void vm_gpu_registers_drop(void *);
extern size_t vm_gpu_locked_size(void);
extern int vm_gpu_locked_acquire(void *,void *);
extern int vm_cold_msi_config(void *,u32);
extern int vm_gpu_locked_read(void *,u32,u32 *);
extern int vm_gpu_locked_write(void *,u32,u32);
extern void vm_gpu_locked_drop(void *);
extern int vm_gpu_waited_acquire(void *);
extern int vm_host_services(void);
extern int vm_thread_state(void);
extern int vm_rom_cpu_test(void);
extern int vm_nano_timer(void *);
extern int vm_os_event(void *);
extern int vm_device_software(void *, struct nv_rs_pci *);
extern int vm_first_open_cpu_state(void *);
int vm_pci_power_usage(struct nv_rs_pci *pci)
{
#ifdef CONFIG_PM
    return atomic_read(&nv_rs_pci_device(pci)->power.usage_count);
#else
    return 0;
#endif
}
extern int vm_software_manager_init(void);
extern void nv_rs_software_manager_lock_init(void);
extern bool nv_rs_clock_store_process_context(void);
extern void *nv_rs_clock_store_alloc(size_t bytes);
extern int nv_rs_clock_store_free(void *buffer);
extern int vm_software_manager_shutdown(void);
extern size_t vm_nano_size(void);
extern int vm_nano_hold(void *,void *);
extern int vm_nano_removed(void *);
extern int vm_gpu_registry_probe(void *,struct nv_rs_gpu_key *,u32,u32,u32,u32,u64,u64);
extern int vm_gpu_registry_removed(const struct nv_rs_gpu_key *);
int vm_nano_call_irqoff(void *timer,int (*call)(void *))
{
 unsigned long flags;int result;
 local_irq_save(flags);result=call(timer);local_irq_restore(flags);
 return result;
}
extern int vm_host_irq_services(void);
extern void vm_gpu_fail_closes(unsigned int);
struct test_device {struct nv_rs_pci *pci;struct completion interrupt;bool producer_enabled;bool fail_mask;bool fail_unmask;bool irq_thread_context_valid;};
extern int vm_native_memory(void *,struct nv_rs_pci *);
static unsigned int native_memory_checks,os_event_checks,device_software_checks;
static unsigned int checks;
static unsigned int gpu_cleanup_retries;
static unsigned int gpu_register_checks;
static unsigned int gpu_operation_checks;
static unsigned int dma_poll_reads;
static unsigned int host_os_checks,host_irq_checks,thread_state_checks,nano_timer_checks,rom_cpu_checks,gpu_registry_checks,gpu_registry_cleanup_retries;
static bool passed;
static unsigned int irq_allowed = NV_RS_IRQ_MSI;
module_param(irq_allowed, uint, 0400);
#define CHECK(x) do { if (!(x)) panic("NV_RS_VM_FAIL line %d",__LINE__); checks++; } while(0)
#define REGISTER_CHECK(x) do { CHECK(x); gpu_register_checks++; } while(0)
#define OPERATION_CHECK(x) do { CHECK(x); gpu_operation_checks++; } while(0)
struct removal_work {struct nv_rs_gpu_owner *owner;struct completion done;};
struct acquisition_work {void *state;struct completion done;int result;};
static int acquire_owner_thread(void *opaque)
{
 struct acquisition_work *work=opaque;
 work->result=vm_gpu_waited_acquire(work->state);
 complete(&work->done);
 return 0;
}
static int remove_owner_thread(void *opaque)
{
 struct removal_work *work=opaque;
 nv_rs_gpu_owner_remove(work->owner);
 complete(&work->done);
 return 0;
}
static int open_fixture_node(const char *name)
{
 struct file *file=filp_open(name,O_RDONLY,0);
 if (IS_ERR(file)) return PTR_ERR(file);
 filp_close(file,NULL);
 return 0;
}
int vm_verify_open_irq(struct nv_rs_pci *pci, u32 mode)
{
 struct pci_dev *pdev=to_pci_dev(nv_rs_pci_device(pci));
 if (mode!=irq_allowed || !irq_has_action(pdev->irq)) return -EIO;
 if (pdev->msi_enabled!=(mode==NV_RS_IRQ_MSI)) return -EIO;
 return 0;
}
static void gpu_lifetime(struct nv_rs_pci *pci)
{
 struct nv_rs_gpu_owner *owner;void *state,*lease,*sysmem,*registers,*locked,*rejected,*nano;unsigned int retry_before;u32 value;int nano_result;
 struct removal_work removal;struct task_struct *remover;unsigned long deadline,flags;int error;
 struct acquisition_work acquisition;struct task_struct *acquirer;
 struct nv_rs_gpu_owner *duplicate=NULL;struct nv_rs_gpu_key registry_key;int registry_result;unsigned int probe_retry_before;
 u32 initialized=0,request[12]={1,2,3,0x3e};u8 params[128]={0};
 char node[64];
 struct pci_dev *pdev=to_pci_dev(nv_rs_pci_device(pci));
 bool line_action;
 unsigned int irq_before;
 struct nv_rs_sysmem_config config={1,2,3,32,4096,U64_MAX,4096,4096,0,0,0,0};
 /* Synthetic identity tests Rust lifetime policy on EDU, not NVIDIA support.
  * This preparation does not issue GPU register writes or publish readiness. */
 struct nv_rs_probe_info info={0x10de,0x1db5,0x10de,0,0x140000a1,0,0x14000000};
 CHECK(!nv_rs_gpu_owner_queue_init());
 CHECK(nv_rs_pci_get(pci));
 CHECK(!nv_rs_gpu_owner_create(pci,&info,&owner));
 CHECK(nv_rs_gpu_owner_pending()==1);
 state=nv_rs_gpu_owner_state(owner);
 CHECK(vm_gpu_lease_size()>0&&vm_gpu_lease_size()<1024);
 lease=kzalloc(vm_gpu_lease_size(),GFP_KERNEL);CHECK(lease!=NULL);
 CHECK(!vm_gpu_lease_acquire(state,lease));CHECK(!vm_gpu_lease_ready(lease));
 {
 struct pci_dev *pdev=to_pci_dev(nv_rs_pci_device(pci));
 registry_result=vm_gpu_registry_probe(lease,&registry_key,(u32)pci_domain_nr(pdev->bus),pdev->bus->number,PCI_SLOT(pdev->devfn),PCI_FUNC(pdev->devfn),pci_resource_start(pdev,0),pci_resource_len(pdev,0));CHECK(registry_result==14);gpu_registry_checks=registry_result;
 }
 native_memory_checks=vm_native_memory(lease,pci);CHECK(native_memory_checks==24);
 /* A failed duplicate probe must not consume the caller's existing PCI lease. */
 CHECK(nv_rs_pci_get(pci));
 probe_retry_before=nv_rs_gpu_owner_retries();vm_gpu_fail_closes(1);
 CHECK(nv_rs_gpu_owner_create(pci,&info,&duplicate)==-EEXIST);
 CHECK(duplicate==NULL);CHECK(nv_rs_gpu_owner_pending()==2);
 nv_rs_pci_put(pci); /* Failure returned our newly acquired caller reference. */
 deadline=jiffies+HZ;
 while(nv_rs_gpu_owner_pending()!=1 && time_before(jiffies,deadline))msleep(1);
 CHECK(nv_rs_gpu_owner_pending()==1);
 gpu_registry_cleanup_retries=nv_rs_gpu_owner_retries()-probe_retry_before;
 nano_result=vm_nano_timer(lease);CHECK(nano_result==23);nano_timer_checks=nano_result;
 os_event_checks=vm_os_event(lease);CHECK(os_event_checks==32);
 CHECK(vm_first_open_cpu_state(lease)==0);
 CHECK(!nv_rs_gpu_owner_register_open(owner));
 snprintf(node,sizeof(node),"/dev/nvidia-rs-%s",dev_name(nv_rs_pci_device(pci)));
 error=vm_pci_power_usage(pci);
 irq_before=pdev->irq;
 line_action=irq_has_action(irq_before);
 CHECK(open_fixture_node(node)==-EOPNOTSUPP);
 CHECK(!pdev->msi_enabled && !pdev->msix_enabled && pdev->irq==irq_before &&
       irq_has_action(irq_before)==line_action);
 CHECK(vm_pci_power_usage(pci)==error);
 CHECK(vm_first_open_cpu_state(lease)==1);
 CHECK(open_fixture_node(node)==-EOPNOTSUPP);
 CHECK(!pdev->msi_enabled && !pdev->msix_enabled && pdev->irq==irq_before &&
       irq_has_action(irq_before)==line_action);
 CHECK(vm_pci_power_usage(pci)==error);
 device_software_checks=vm_device_software(lease,pci);CHECK(device_software_checks==16);
 CHECK(vm_nano_size()>0 && vm_nano_size()<1024);
 nano=kzalloc(vm_nano_size(),GFP_KERNEL);CHECK(nano!=NULL);
 CHECK(!vm_nano_hold(lease,nano));
 REGISTER_CHECK(vm_gpu_registers_size()>0&&vm_gpu_registers_size()<1024);
 registers=kzalloc(vm_gpu_registers_size(),GFP_KERNEL);REGISTER_CHECK(registers!=NULL);
 REGISTER_CHECK(!vm_gpu_registers_acquire(lease,registers));
 /* Only EDU's documented value-inversion test register, never NVIDIA MMIO. */
 REGISTER_CHECK(!vm_gpu_registers_write(registers,4,0x01020304));
 REGISTER_CHECK(!vm_gpu_registers_read(registers,4,&value));REGISTER_CHECK(value==~0x01020304U);
 OPERATION_CHECK(vm_gpu_locked_size()>0&&vm_gpu_locked_size()<1024);
 locked=kzalloc(vm_gpu_locked_size(),GFP_KERNEL);OPERATION_CHECK(locked!=NULL);
 rejected=kzalloc(vm_gpu_locked_size(),GFP_KERNEL);OPERATION_CHECK(rejected!=NULL);
 OPERATION_CHECK(!vm_gpu_locked_acquire(lease,locked));
 CHECK(!vm_cold_msi_config(locked,irq_allowed==NV_RS_IRQ_MSI));
 OPERATION_CHECK(!vm_gpu_locked_write(locked,4,0x11223344));
 OPERATION_CHECK(!vm_gpu_locked_read(locked,4,&value));OPERATION_CHECK(value==~0x11223344U);
 local_irq_save(flags);error=vm_gpu_locked_acquire(lease,rejected);local_irq_restore(flags);
 OPERATION_CHECK(error==-EWOULDBLOCK);
 CHECK(nv_rs_gpu_close(state)==-EBUSY);
 CHECK(nv_rs_sysmem_state_size()>0&&nv_rs_sysmem_state_size()<65536);
 sysmem=kzalloc(nv_rs_sysmem_state_size(),GFP_KERNEL);CHECK(sysmem!=NULL);
 CHECK(IS_ALIGNED((unsigned long)sysmem,nv_rs_sysmem_state_align()));
 CHECK(!nv_rs_sysmem_prepare(pci,state,&config,sysmem,&initialized));CHECK(initialized==1);
 /* NVOS64: params pointer16, rights pointer24, paramsSize32, status40. */
 put_unaligned_le64((u64)params,&request[4]);request[8]=128;
 CHECK(nv_rs_sysmem_allocate(sysmem,request,48,params,128)==0x40);CHECK(request[10]==0x40);
 acquisition.state=state;acquisition.result=999;init_completion(&acquisition.done);
 acquirer=kthread_create(acquire_owner_thread,&acquisition,"nv_rs_acquire_test");OPERATION_CHECK(!IS_ERR(acquirer));
 get_task_struct(acquirer);wake_up_process(acquirer);
 deadline=jiffies+HZ;
 while(nv_rs_gpu_owner_waiters(owner)!=1&&time_before(jiffies,deadline))msleep(1);
 OPERATION_CHECK(nv_rs_gpu_owner_waiters(owner)==1);
 OPERATION_CHECK(!completion_done(&acquisition.done));
 removal.owner=owner;init_completion(&removal.done);
 remover=kthread_create(remove_owner_thread,&removal,"nv_rs_remove_test");OPERATION_CHECK(!IS_ERR(remover));
 get_task_struct(remover);wake_up_process(remover);
 deadline=jiffies+HZ;
 while(nv_rs_gpu_owner_waiters(owner)!=2&&time_before(jiffies,deadline))msleep(1);
 OPERATION_CHECK(nv_rs_gpu_owner_waiters(owner)==2);
 OPERATION_CHECK(!completion_done(&removal.done));
 OPERATION_CHECK(vm_gpu_locked_acquire(lease,rejected)==-ENODEV);
 OPERATION_CHECK(vm_gpu_locked_read(locked,4,&value)==-ENODEV);
 REGISTER_CHECK(vm_gpu_registers_read(registers,4,&value)==-ENODEV);
 REGISTER_CHECK(vm_gpu_registers_write(registers,4,0)==-ENODEV);
 /* Prove the Rust removed gate, before C PCI removal has blocked access. */
 REGISTER_CHECK(!nv_rs_pci_read32(pci,0,&value));
 vm_gpu_locked_drop(locked);kfree(locked);kfree(rejected);
 OPERATION_CHECK(wait_for_completion_timeout(&removal.done,HZ)!=0);
 OPERATION_CHECK(!kthread_stop(remover));put_task_struct(remover);
 OPERATION_CHECK(wait_for_completion_timeout(&acquisition.done,HZ)!=0);
 OPERATION_CHECK(acquisition.result==-ENODEV);
 OPERATION_CHECK(!kthread_stop(acquirer));put_task_struct(acquirer);
 OPERATION_CHECK(nv_rs_pci_read32(pci,0,&value)==-ENODEV);
 registry_result=vm_gpu_registry_removed(&registry_key);CHECK(registry_result==2);gpu_registry_checks+=registry_result;
 CHECK(open_fixture_node(node)==-ENOENT);
 CHECK(nv_rs_gpu_owner_pending()==1);CHECK(!vm_gpu_lease_ready(lease));
 CHECK(nv_rs_gpu_close(state)==-EBUSY);
 CHECK(nv_rs_sysmem_allocate(sysmem,request,48,params,128)==0x40);
 CHECK(!nv_rs_sysmem_close(sysmem));kfree(sysmem);
 retry_before=nv_rs_gpu_owner_retries();vm_gpu_fail_closes(1);
 vm_gpu_lease_drop(lease);kfree(lease); /* Register owner still retains state. */
 REGISTER_CHECK(nv_rs_gpu_owner_pending()==1);
 REGISTER_CHECK(nv_rs_gpu_owner_retries()==retry_before);
 vm_gpu_registers_drop(registers);kfree(registers); /* Nano owner still pins GPU storage. */
 CHECK(nv_rs_gpu_owner_pending()==1);
 CHECK(nv_rs_gpu_owner_retries()==retry_before);
 nano_result=vm_nano_removed(nano);CHECK(nano_result==6);nano_timer_checks+=nano_result;kfree(nano);
 CHECK(nv_rs_gpu_owner_retries()>retry_before);
 /* Deliberately destroy without polling the pending retry first. Shutdown
  * must wait for delayed-timer owners and then join their finishing worker. */
 nv_rs_gpu_owner_queue_destroy();
 CHECK(nv_rs_gpu_owner_pending()==0);
 gpu_cleanup_retries=nv_rs_gpu_owner_retries()-retry_before;
}
/* Compare the production bits to Linux predicates before restoring each state. */
static bool scheduling_context_matches(void)
{
    u32 expected = (in_hardirq() ? 1 : 0) | (in_interrupt() ? 2 : 0) |
                   (irqs_disabled() ? 4 : 0) | (in_atomic() ? 8 : 0);

    return nv_rs_os_context() == expected;
}

static bool scheduling_context_transitions(void)
{
    unsigned long irq_flags;
    bool process, irq_disabled, bh_disabled, preempt_disabled;

    process = scheduling_context_matches();
    local_irq_save(irq_flags);
    irq_disabled = scheduling_context_matches();
    local_irq_restore(irq_flags);
    local_bh_disable();
    bh_disabled = scheduling_context_matches();
    local_bh_enable();
    preempt_disable();
    preempt_disabled = scheduling_context_matches();
    preempt_enable();

    return process && irq_disabled && bh_disabled && preempt_disabled;
}

static bool pci_metadata_matches(struct pci_dev *pdev, struct nv_rs_pci *lease)
{
    u32 domain = pci_domain_nr(pdev->bus), bus = pdev->bus->number;
    u32 slot = PCI_SLOT(pdev->devfn), fn = PCI_FUNC(pdev->devfn);
    u32 value;
    u64 mapped, physical, bytes;
    bool present;
    int usage, elevated;

    if (nv_rs_pci_bar0_info(lease, &mapped, &physical, &bytes) || !mapped ||
        physical != pci_resource_start(pdev, 0) || bytes != pci_resource_len(pdev, 0))
        return false;
    if (nv_rs_pci_read_config32(lease, domain, bus, slot, fn, 0, &value) ||
        value != ((u32)pdev->device << 16 | pdev->vendor))
        return false;
    if (nv_rs_pci_function_present(lease, domain, bus, slot, fn, &present) || !present)
        return false;
    if (nv_rs_pci_function_present(lease, domain, bus, 32, fn, &present) != -EINVAL ||
        present)
        return false;
    if (nv_rs_pci_read_config32(lease, domain, bus, slot, fn, 0x1000, &value) != -ERANGE ||
        value)
        return false;

    usage = vm_pci_power_usage(lease);
    nv_rs_pci_pm_resume_enter(lease);
    if (nv_rs_pci_power_get(lease)) {
        nv_rs_pci_pm_resume_leave(lease);
        return false;
    }
    elevated = vm_pci_power_usage(lease);
    nv_rs_pci_power_put(lease);
    nv_rs_pci_pm_resume_leave(lease);
#ifdef CONFIG_PM
    if (elevated != usage + 1)
        return false;
#else
    if (elevated != usage)
        return false;
#endif
    return vm_pci_power_usage(lease) == usage;
}

static int mask(void *opaque)
{
 struct test_device *t=opaque;u32 busy,pending;int e;
 if (t->fail_mask) return -EIO;
 e=nv_rs_pci_read32(t->pci,0x98,&busy);if(e)return e;
 if(busy&1)return -EBUSY; /* All EDU producers belong to this test thread. */
 WRITE_ONCE(t->producer_enabled,false);
 e=nv_rs_pci_read32(t->pci,0x24,&pending);if(e)return e;
 return nv_rs_pci_write32(t->pci,0x64,pending);
}
static int unmask(void *opaque)
{
 struct test_device *t=opaque;
 WRITE_ONCE(t->producer_enabled,true);
 return t->fail_unmask ? -EAGAIN : 0;
}
static unsigned int top(void *opaque,unsigned int vector)
{
 struct test_device*t=opaque;u32 pending;struct nv_rs_thread_context context;
 if(vector||nv_rs_pci_read32_irq(t->pci,0x24,&pending)||!pending)return NV_RS_IRQ_NONE;
 if(nv_rs_pci_write32_irq(t->pci,0x64,pending))return NV_RS_IRQ_NONE;
 WRITE_ONCE(t->irq_thread_context_valid,
     !nv_rs_thread_current(&context) && context.thread_id==0 && context.in_interrupt==1);
 if(!scheduling_context_matches() || vm_host_irq_services()!=4)panic("NV_RS_VM_FAIL host OS IRQ services");
 host_irq_checks+=4;
 complete(&t->interrupt);return NV_RS_IRQ_HANDLED;
}
static void thread(void *opaque,unsigned int vector){(void)opaque;(void)vector;}
static void transfer(struct test_device*t,u64 source,u64 destination,u32 bytes,u32 command)
{
 unsigned long deadline=jiffies+3*HZ;u32 busy;int error;
 CHECK(READ_ONCE(t->producer_enabled));reinit_completion(&t->interrupt);
 CHECK(!nv_rs_pci_write32(t->pci,0x80,(u32)source));CHECK(!nv_rs_pci_write32(t->pci,0x84,(u32)(source>>32)));
 CHECK(!nv_rs_pci_write32(t->pci,0x88,(u32)destination));CHECK(!nv_rs_pci_write32(t->pci,0x8c,(u32)(destination>>32)));
 CHECK(!nv_rs_pci_write32(t->pci,0x90,bytes));CHECK(!nv_rs_pci_write32(t->pci,0x94,0));
 CHECK(!nv_rs_pci_write32(t->pci,0x98,command|4));
 /* Check every read, count the assertion once per transfer. Poll iterations
  * depend on scheduling and are separate evidence rather than test coverage. */
 do {error=nv_rs_pci_read32(t->pci,0x98,&busy);if(error)panic("NV_RS_VM_FAIL DMA status read");dma_poll_reads++;if(!(busy&1))break;msleep(5);}while(time_before(jiffies,deadline));
 CHECK(!error);
 CHECK(!(busy&1));CHECK(wait_for_completion_timeout(&t->interrupt,HZ)!=0);
}
static void registry_native_check(void)
{
 static const char value_string[] = { 'a', 0, 'b' };
 struct nv_rs_registry *registry = NULL;
 u32 status, value, bytes;
 char buffer[3];

 CHECK(!nv_rs_registry_open(&registry) && registry);
 CHECK(!nv_rs_registry_read(registry, "Probe", &status, &value) && !status && value == 0x13);
 CHECK(!nv_rs_registry_read(registry, "DUP", &status, &value) && !status && value == 2);
 CHECK(!nv_rs_registry_read(registry, "Bad", &status, &value) && status == 0xffff && value == 2);
 CHECK(!nv_rs_registry_write(registry, true, "Raw", 3, value_string, sizeof(value_string)));
 bytes = 2;
 buffer[0] = 1;
 CHECK(!nv_rs_registry_read_string(registry, "Raw", &status, buffer, &bytes) &&
       status == 0x3a && !bytes && !buffer[0]);
 bytes = sizeof(buffer);
 CHECK(!nv_rs_registry_read_string(registry, "RAW", &status, buffer, &bytes) &&
       !status && bytes == sizeof(buffer) && !memcmp(buffer, value_string, sizeof(buffer)));
 CHECK(!nv_rs_registry_close(registry));
}

struct gsp_test_pci_info {
 u64 bar[6], bar_len[6];
 u32 io_bars;
 u16 vendor, device, subsystem_vendor, subsystem_device;
 u8 revision, flr_supported, bar0_64b, behind_bridge;
 u32 dev_id;
 u64 max_user_va, page_size;
 u32 domain, link_cap;
 u8 is_passthru, padding[7];
};
extern int nv_rs_ga10x_pci_info(struct nv_rs_pci *, struct gsp_test_pci_info *);
extern int nv_rs_ga10x_cfg_read32(struct nv_rs_pci *, u32, u32 *);
extern void nv_rs_ga10x_fill_acpi_sysinfo(struct nv_rs_pci *, u8 *, u32);
extern u64 nv_rs_os_cpu_clock(u32);
extern bool nv_rs_ga10x_route_trace(void);

static noinline void gsp_services_check(struct nv_rs_pci *pci, struct pci_dev *pdev)
{
 struct gsp_test_pci_info info;
 u32 id;
 u8 image[0x3a8];

 CHECK(nv_rs_ga10x_route_trace());
 CHECK(!nv_rs_ga10x_pci_info(pci, &info));
 CHECK(info.vendor == pdev->vendor && info.device == pdev->device &&
       info.dev_id == pci_dev_id(pdev));
 CHECK(info.bar[0] == pci_resource_start(pdev, 0) &&
       info.bar_len[0] == pci_resource_len(pdev, 0));
 CHECK(info.domain == pci_domain_nr(pdev->bus) &&
       info.max_user_va == TASK_SIZE && info.page_size == PAGE_SIZE);
 CHECK(!nv_rs_ga10x_cfg_read32(pci, PCI_VENDOR_ID, &id) &&
       id == (pdev->vendor | (u32)pdev->device << 16));
 CHECK(nv_rs_os_cpu_clock(1) > 0 && nv_rs_os_cpu_clock(3) > 0 &&
       nv_rs_os_cpu_clock(4) == 0);
 CHECK(IS_ENABLED(CONFIG_X86) ? nv_rs_os_cpu_clock(2) > 0 : nv_rs_os_cpu_clock(2) == 0);
 memset(image, 0xa5, sizeof(image));
 nv_rs_ga10x_fill_acpi_sysinfo(pci, image, sizeof(image) - 1);
 CHECK(!memchr_inv(image, 0xa5, sizeof(image)));
 memset(image, 0, sizeof(image));
 nv_rs_ga10x_fill_acpi_sysinfo(pci, image, sizeof(image));
 CHECK(image[0x380] == nv_rs_pci_gsp_is_primary(pci));
}

static int probe(struct pci_dev*pdev,const struct pci_device_id*id)
{
 struct test_device t;struct nv_rs_dma_context*dma;struct nv_rs_dma_backing b;struct nv_rs_dma_mapping m;struct nv_rs_irq*irq;
 struct nv_rs_modeset_dma_buf kms_dma;
 struct nv_rs_p2p_page_table *p2p_table;
 struct dma_buf *bar1_buf;
 struct dma_buf_attachment *bar1_attachment;
 struct sg_table *bar1_sgt;
 struct resource bar1_saved;
 void *rust_storage; size_t rust_size; int rust_checks;
 struct nv_rs_vm_fw_result fw;struct nv_rs_vm_fw_pending fw_pending;
 struct nv_rs_vm_fault_words fault_words;
 struct nv_rs_irq_ops ops={mask,unmask,top,thread};u8 data[64],result[64];u32 value;unsigned int i,mode;bool translated;struct iommu_domain *domain;(void)id;
 memset(&t,0,sizeof(t));init_completion(&t.interrupt);CHECK(!nv_rs_pci_open(pdev,&t.pci));
 CHECK(pci_metadata_matches(pdev,t.pci));
 registry_native_check();
 gsp_services_check(t.pci, pdev);
 {
  u32 status=0xcafe;
  u8 byte=0x5a;
  CHECK(nv_rs_rom_acpi_read(t.pci,0,1,&byte,NULL)==-EINVAL);
  CHECK(!nv_rs_rom_acpi_read(NULL,0,1,NULL,&status) && status==0x3d);
  CHECK(!nv_rs_rom_acpi_read(NULL,0,4097,&byte,&status) && status==0x1f);
  CHECK(nv_rs_rom_acpi_read(NULL,0,1,&byte,&status)==-ENODEV && status==0x1f);
  /* EDU has no firmware ROM method. Confirm the status and preserve output. */
  CHECK(!nv_rs_rom_acpi_read(t.pci,0,1,&byte,&status) && byte==0x5a &&
        status==(IS_ENABLED(CONFIG_ACPI)?(ACPI_HANDLE(&pdev->dev)?0xffff:0x1f):0x56));
 }
 {
  u64 dma_addr;
  void *cpu, *dev;
  u32 entries;

  CHECK(nv_rs_uvm_alloc_pt_page_for_dev(&pdev->dev, NULL, &cpu) == -EINVAL);
  CHECK(!nv_rs_uvm_alloc_pt_page_for_dev(&pdev->dev, &dma_addr, &cpu));
  CHECK(cpu && !memchr_inv(cpu, 0, PAGE_SIZE));
  nv_rs_uvm_free_pt_page_for_dev(&pdev->dev, cpu, dma_addr);
  CHECK(nv_rs_uvm_alloc_fault_ring(U32_MAX, NULL, &cpu, &dev, &entries) == -EINVAL);
  CHECK(!nv_rs_uvm_alloc_fault_ring(U32_MAX, &dma_addr, &cpu, &dev, &entries));
  CHECK(cpu && !dev && entries == (4 * PAGE_SIZE) / 32);
  CHECK(dma_addr == virt_to_phys(cpu) && !memchr_inv(cpu, 0, 4 * PAGE_SIZE));
  nv_rs_uvm_free_fault_ring(dev, cpu, dma_addr);
  cpu = nv_rs_uvm_kvzalloc(0);
  CHECK(cpu == ZERO_SIZE_PTR);
  nv_rs_uvm_kvfree(cpu);
 }
 CHECK(nv_rs_modeset_dma_alloc(1,0,&kms_dma)==-EINVAL);
 CHECK(nv_rs_modeset_dma_alloc(1,(64ULL<<20)+1,&kms_dma)==-EINVAL);
 CHECK(!nv_rs_modeset_dma_alloc(1,4097,&kms_dma));
 CHECK(kms_dma.cpu_va&&kms_dma.os_handle);
 CHECK(kms_dma.size==8192);
 CHECK(!memchr_inv(kms_dma.cpu_va,0,kms_dma.size));
 nv_rs_modeset_dma_free(&kms_dma);
 bar1_saved=pdev->resource[1];
 pdev->resource[1].start=0x100000000ULL;
 pdev->resource[1].end=0x1000fffffULL;
 CHECK(nv_rs_p2p_get_pages(NULL,0,0x10000,&p2p_table)==-EINVAL);
 CHECK(nv_rs_p2p_get_pages(pdev,0,1,&p2p_table)==-EINVAL);
 CHECK(nv_rs_p2p_get_pages(pdev,0x100000,0x10000,&p2p_table)==-ERANGE);
 CHECK(!nv_rs_p2p_get_pages(pdev,0x10000,0x20000,&p2p_table));
 CHECK(p2p_table->version==0x10000&&p2p_table->page_size==0x10000&&p2p_table->entries==2);
 CHECK(p2p_table->pages&&p2p_table->pages[0]&&p2p_table->pages[1]);
 CHECK(p2p_table->pages[0]->physical_address==0x100010000ULL&&
       p2p_table->pages[1]->physical_address==0x100020000ULL);
 CHECK(!nv_rs_p2p_put_pages(p2p_table));
 CHECK(nv_rs_p2p_free_page_table(NULL)==-EINVAL);
 bar1_buf=nv_rs_dmabuf_export_bar1(pdev,1,0x1000);
 CHECK(IS_ERR(bar1_buf)&&PTR_ERR(bar1_buf)==-EINVAL);
 bar1_buf=nv_rs_dmabuf_export_bar1(pdev,0x100000,0x1000);
 CHECK(IS_ERR(bar1_buf)&&PTR_ERR(bar1_buf)==-ERANGE);
 bar1_buf=nv_rs_dmabuf_export_bar1(pdev,0x10000,0x20000);
 CHECK(!IS_ERR_OR_NULL(bar1_buf));
 CHECK(bar1_buf->size==0x20000);
 dma_buf_put(bar1_buf);
 pdev->resource[1].start=pdev->resource[0].start;
 pdev->resource[1].end=pdev->resource[1].start+0xfffff;
 bar1_buf=nv_rs_dmabuf_export_bar1(pdev,0,0x1000);
 CHECK(!IS_ERR_OR_NULL(bar1_buf));
 bar1_attachment=dma_buf_attach(bar1_buf,&pdev->dev);
 CHECK(!IS_ERR_OR_NULL(bar1_attachment));
 bar1_sgt=dma_buf_map_attachment(bar1_attachment,DMA_BIDIRECTIONAL);
 CHECK(!IS_ERR_OR_NULL(bar1_sgt));
 CHECK(bar1_sgt->nents==1&&bar1_sgt->sgl&&sg_dma_len(bar1_sgt->sgl)==0x1000);
 dma_buf_unmap_attachment(bar1_attachment,bar1_sgt,DMA_BIDIRECTIONAL);
 dma_buf_detach(bar1_buf,bar1_attachment);
 dma_buf_put(bar1_buf);
 pdev->resource[1]=bar1_saved;
 CHECK(!kms_dma.cpu_va&&!kms_dma.os_handle&&!kms_dma.dma_addr&&!kms_dma.size);
 nv_rs_modeset_dma_free(&kms_dma);
 CHECK(!nv_rs_pci_read32(t.pci,0,&value));CHECK((value&0xff)==0xed);
 CHECK(!nv_rs_pci_bar0_fill32(t.pci,4,0x12345678,1));CHECK(!nv_rs_pci_read32(t.pci,4,&value));CHECK(value==~0x12345678U);
 CHECK(scheduling_context_transitions());
 host_os_checks=vm_host_services();CHECK(host_os_checks==9);
 thread_state_checks=vm_thread_state();CHECK(thread_state_checks==12);
 rom_cpu_checks=vm_rom_cpu_test();CHECK(rom_cpu_checks==5);
 CHECK(!vm_rom_fw_test(t.pci,&fw));
 CHECK(!vm_fault_words_test(t.pci,&fault_words));
 rust_size=vm_rust_backing_size();CHECK(rust_size>0&&rust_size<65536);
 rust_storage=kzalloc(rust_size,GFP_KERNEL);CHECK(rust_storage!=NULL);
 CHECK(IS_ALIGNED((unsigned long)rust_storage,vm_rust_backing_align()));
 rust_checks=vm_rust_backing(t.pci,rust_storage,rust_size);CHECK(rust_checks>=35);kfree(rust_storage);
 CHECK(!nv_rs_dma_context_create(t.pci,32,&dma));CHECK(!nv_rs_dma_allocate(dma,4096,4096,&b));CHECK(!nv_rs_dma_map(dma,&b,&m));
 {
  struct nv_rs_dma_mapping duplicate;
  u64 bytes;
  void *cpu;

  CHECK(nv_rs_dma_map(dma, &b, &duplicate) == -EBUSY);
  CHECK(nv_rs_dma_release(dma, &b) == -EBUSY);
  CHECK(nv_rs_dma_context_close(dma) == -EBUSY && nv_rs_dma_context_live(dma) == 1);
  CHECK(!nv_rs_dma_cpu_ptr(dma, &b, &m, &cpu, &bytes) &&
        cpu && bytes == 4096 && !memchr_inv(cpu, 0, bytes));
 }

 domain=iommu_get_domain_for_dev(&pdev->dev);translated=domain&&(domain->type==IOMMU_DOMAIN_DMA||domain->type==IOMMU_DOMAIN_DMA_FQ);
 CHECK(!nv_rs_pci_bus_master(t.pci,true));
 CHECK(!nv_rs_irq_prepare_cold_pci(t.pci, irq_allowed == NV_RS_IRQ_MSI, 0,
                                  irq_allowed == NV_RS_IRQ_MSI, irq_allowed == NV_RS_IRQ_INTX,
                                  &ops, &t, &irq));CHECK(nv_rs_irq_vectors(irq)==1);mode=nv_rs_irq_mode(irq);CHECK(mode==irq_allowed);
 t.fail_unmask = true;
 t.fail_mask = true;
 /* An unmask that changed hardware and could not be rolled back leaves
  * handlers installed. Verify the error order and transfer after failed close. */
 CHECK(nv_rs_irq_arm(irq) == -EIO);
 CHECK(nv_rs_irq_close(irq) == -EIO);
 CHECK(nv_rs_irq_arm(irq) == -EBUSY);
 t.fail_unmask = false;
 t.fail_mask = false;
 for(i=0;i<sizeof data;i++)data[i]=(u8)(i^0x5a);
 CHECK(!nv_rs_dma_write(dma,&b,0,data,sizeof data));CHECK(!nv_rs_dma_sync_device(dma,&b,&m,0,sizeof data));
 transfer(&t,m.address,0x40000,sizeof data,1);
 transfer(&t,0x40000,m.address+128,sizeof data,3);
 CHECK(!nv_rs_dma_sync_cpu(dma,&b,&m,128,sizeof result));CHECK(!nv_rs_dma_read(dma,&b,128,result,sizeof result));CHECK(!memcmp(data,result,sizeof data));
 CHECK(!nv_rs_irq_quiesce(irq));CHECK(!nv_rs_irq_arm(irq));
 CHECK(!nv_rs_irq_close(irq));CHECK(READ_ONCE(t.irq_thread_context_valid));CHECK(!nv_rs_pci_bus_master(t.pci,false));CHECK(!nv_rs_dma_unmap(dma,&b,&m));CHECK(!nv_rs_dma_release(dma,&b));CHECK(!nv_rs_dma_context_close(dma));
 CHECK(!vm_rom_fw_hold(t.pci,&fw_pending,&fw));
 gpu_lifetime(t.pci);
 CHECK(!vm_rom_fw_removed(&fw_pending,&fw));
 CHECK(!vm_fault_words_removed(&fault_words));
 CHECK(host_irq_checks>=8);
 nv_rs_pci_mark_removed(t.pci);nv_rs_pci_put(t.pci);passed=true;
 pr_info("NV_RS_VM_PASS {\"checks\":%u,\"rust_backing_checks\":%d,\"gpu_cleanup_retries\":%u,\"gpu_register_checks\":%u,\"gpu_operation_checks\":%u,\"dma_poll_reads\":%u,\"host_os_checks\":%u,\"host_irq_checks\":%u,\"thread_state_checks\":%u,\"nano_timer_checks\":%u,\"os_event_checks\":%u,\"device_software_checks\":%u,\"gpu_registry_checks\":%u,\"native_memory_checks\":%u,\"gpu_registry_cleanup_retries\":%u,\"rom_cpu_checks\":%u,\"fault_word_checks\":%u,\"rom_fw_checks\":%u,\"rom_fw_uc_pages\":%u,\"rom_fw_cached_pages\":%u,\"rom_fw_wb_pages\":%u,\"rom_fw_wb_retries\":%u,\"rom_fw_dma_bytes\":%llu,\"rom_fw_removed\":%u,\"dma_roundtrip_bytes\":64,\"irq_mode\":%u,\"iommu_dma_domain\":%s,\"gpu_parity\":false}\n",checks,rust_checks,gpu_cleanup_retries,gpu_register_checks,gpu_operation_checks,dma_poll_reads,host_os_checks,host_irq_checks,thread_state_checks,nano_timer_checks,os_event_checks,device_software_checks,gpu_registry_checks,native_memory_checks,gpu_registry_cleanup_retries,rom_cpu_checks,fault_words.checks,fw.checks,fw.uc_pages,fw.cached_pages,fw.wb_pages,fw.wb_retries,(unsigned long long)fw.dma_bytes,fw.removed,mode,translated?"true":"false");return 0;
}
static void remove_device(struct pci_dev*p){(void)p;}
static const struct pci_device_id ids[]={{PCI_DEVICE(0x1234,0x11e8)},{0}};
static struct pci_driver driver={.name="nvidia_rs",.id_table=ids,.probe=probe,.remove=remove_device};
/* RM API control node for the guest userspace test (tests/vm/rmapi_user_test.rs): the EDU
 * function stands for the one GPU the driver has bound. Registered after the adapter tests
 * have passed and removed before the driver goes away. */
static struct pci_dev *rmapi_gpu;
/* Fixture register reader: the EDU function has no GPU registers. It answers the two words
 * the first open of the device node reads with the values the physical transcript of a V100
 * shows (Jtag 0x1373a0 = 0xa, display fuse 0x21c04 = 1) and counts the reads. */
static unsigned int rmapi_register_reads;
static int rmapi_read32(void *cookie,u64 offset,u32 *value)
{
 (void)cookie;rmapi_register_reads++;
 if(offset==0x1373a0){*value=0xa;return 0;}
 if(offset==0x21c04){*value=1;return 0;}
 /* PCE-LCE words of the copy engines as the transcript shows them: PCE 0..7 on LCE 2, 3, 4,
  * 4, 5, 5, 6, 7, PCE 8 unassigned, both graphics copy engines shared. */
 if(offset>=0x104040&&offset<=0x104060&&!(offset&3)){static const u32 lce[9]={2,3,4,4,5,5,6,7,0xf};*value=lce[(offset-0x104040)/4];return 0;}
 if(offset==0x104034){*value=0x40000004;return 0;}
 if(offset==0x104038){*value=0x40000005;return 0;}
 /* GV100 GPC/TPC floorsweeping registers (PTOP + FUSE) matching V100-SXM2-32GB. */
 if(offset==0x22430){*value=6;return 0;}
 if(offset==0x22434){*value=7;return 0;}
 if(offset==0x21c1c){*value=0;return 0;}
 if(offset>=0x21c38&&offset<=0x21c4c&&!(offset&3)){static const u32 opt[6]={0,0,0,1,0,1};*value=opt[(offset-0x21c38)/4];return 0;}
 if(offset==0x9a050c){*value=0x111;return 0;}
 if(offset>=0xa10000&&offset<=0xa38000&&!((offset-0xa10000)&0x7fff)){*value=0;return 0;}
 if(offset==0x20400){*value=30<<8;return 0;}
 return -ERANGE;
}
/* System memory of the RM API (rmapi_node.c) DMA-mapped for the listed GPU: an allocation of more than one page is
 * mapped in one scatterlist, as the original does (nv_dma_map_scatterlist), so behind a translating IOMMU its pages
 * get one IOVA range, in order; without one each page's DMA address is its own physical address. An allocation that
 * is not cached (cache type 1 or 2) has an uncached (UC-) kernel mapping until it is freed (nv_set_memory_type). */
u32 nv_rs_rmapi_os_alloc_pages(u64 count,u64 page,bool contiguous,u32 cache,u64 *token);
void nv_rs_rmapi_os_free_pages(u64 token);
u32 nv_rs_rmapi_os_page_phys(u64 token,u64 page_index,u64 *phys);
u32 nv_rs_rmapi_os_page_dma(u32 gpu_id,u64 token,u64 page_index,u64 *dma_out);
u32 nv_rs_rmapi_os_kernel_write(u64 token,u64 offset,const u8 *bytes,size_t length);
/* The cache mode of the kernel page-table entry of `address` (the linear map or a vmap), read as rom_fw_adapter.c
 * verify_pages does. */
static bool rmapi_pte_cache_is(unsigned long address,enum page_cache_mode mode)
{
 unsigned int level;pteval_t value;unsigned long expected=cachemode2protval(mode)&_PAGE_CACHE_MASK;
 pte_t *entry=lookup_address(address,&level);
 if(!entry)return false;
 value=pte_val(*entry);
 if(level>PG_LEVEL_4K)value=protval_large_2_4k(value);
 return (value&_PAGE_CACHE_MASK)==expected;
}
/* The cache mode of the kernel's linear mapping of the page at `phys`. */
static bool rmapi_page_cache_is(u64 phys,bool uncached)
{
 return rmapi_pte_cache_is((unsigned long)page_address(pfn_to_page(phys>>PAGE_SHIFT)),uncached?_PAGE_CACHE_MODE_UC_MINUS:_PAGE_CACHE_MODE_WB);
}
static int rmapi_sysmem_check(struct pci_dev *pdev,u32 cache)
{
 struct iommu_domain *domain=iommu_get_domain_for_dev(&pdev->dev);
 bool translated=domain&&(domain->type==IOMMU_DOMAIN_DMA||domain->type==IOMMU_DOMAIN_DMA_FQ);
 u32 gpu_id=((u32)(pci_domain_nr(pdev->bus)&0xffff)<<16)|((u32)pdev->bus->number<<8)|PCI_SLOT(pdev->devfn);
 u64 token=0,first=0,dma=0,phys[16]={0};unsigned int i;int e=0;u8 byte=0x5a;
 if(nv_rs_rmapi_os_alloc_pages(16,PAGE_SIZE,false,cache,&token))e=-ENOMEM;
 /* the kernel mapping of the whole allocation (vmap; PAGE_KERNEL_NOCACHE when it is not cached) */
 if(!e&&nv_rs_rmapi_os_kernel_write(token,15*PAGE_SIZE+7,&byte,1))e=-EIO;
 for(i=0;i<16&&!e;i++){
  if(nv_rs_rmapi_os_page_dma(gpu_id,token,i,&dma)||nv_rs_rmapi_os_page_phys(token,i,&phys[i]))e=-EIO;
  else if(!i)first=dma;
  if(!e&&(translated?dma!=first+(u64)i*PAGE_SIZE:dma!=phys[i]))e=-ERANGE;
  if(!e&&!rmapi_page_cache_is(phys[i],cache!=0))e=-EPROTO;
 }
 if(token)nv_rs_rmapi_os_free_pages(token);
 /* freed pages are write-back again (only the direct map's entry is read) */
 for(i=0;i<16&&!e;i++)if(!rmapi_page_cache_is(phys[i],false))e=-EPROTO;
 if(e)pr_err("NV_RS_VM_FAIL rmapi system memory (cache type %u): %d\n",cache,e);
 return e;
}
/* Pinned user pages (class 0x71) of anonymous memory, pinned under the mmap lock as os_lock_user_pages does: the
 * kernel mapping of the pinned range writes the process's own pages; a range that is not mapped is refused with
 * NV_ERR_INVALID_ADDRESS (0x1e). Module init runs in the insmod process, whose address space this borrows. */
u32 nv_rs_rmapi_os_lock_user_pages(u64 address,u64 count,bool writable,u64 *token);
void nv_rs_rmapi_os_unlock_user_pages(u64 token);
static int rmapi_user_pages_check(void)
{
 unsigned long user=vm_mmap(NULL,0,16*PAGE_SIZE,PROT_READ|PROT_WRITE,MAP_PRIVATE|MAP_ANONYMOUS,0);
 u64 token=0;u8 byte=0x3c;int e=0;
 if(IS_ERR_VALUE(user)){pr_err("NV_RS_VM_FAIL rmapi pinned user pages: %ld\n",(long)user);return (int)(long)user;}
 if(nv_rs_rmapi_os_lock_user_pages(user,16,true,&token))e=-ENOMEM;
 if(!e&&nv_rs_rmapi_os_kernel_write(token,9*PAGE_SIZE+1,&byte,1))e=-EIO;
 byte=0;
 if(!e&&(copy_from_user(&byte,(const void __user *)(user+9*PAGE_SIZE+1),1)||byte!=0x3c))e=-EPROTO;
 if(token)nv_rs_rmapi_os_unlock_user_pages(token);
 token=0;
 vm_munmap(user,16*PAGE_SIZE);
 if(!e&&nv_rs_rmapi_os_lock_user_pages(user,16,true,&token)!=0x1e)e=-EFAULT;
 if(token)nv_rs_rmapi_os_unlock_user_pages(token);
 if(e)pr_err("NV_RS_VM_FAIL rmapi pinned user pages: %d\n",e);
 return e;
}
/* Pinned user pages through user mappings of this node's system memory, for a source allocation of cache type `cache`
 * (1 uncached, 2 write-combined). The source is mapped from the control node into the insmod process, as a client
 * maps one (mapping context, then mmap), over pages 16-31 of a 48-page anonymous mapping, and an allocation of the
 * other of the two types over pages 32-47:
 * - both allocations have a UC- linear map (set_pages_array_uc) and the source's own kernel mapping (vmap) is UC
 *   (PAGE_KERNEL_NOCACHE) for either type, as the original's (nv_set_memory_type(at, NV_MEMORY_UNCACHED), nv_vmap);
 *   each user mapping has its allocation's type: UC- (pgprot_noncached) or WC (nv_encode_caching);
 * - ranges across the anonymous memory and the source, and across the source and the other allocation, are refused
 *   with NV_ERR_INVALID_ADDRESS (0x1e): one mapping of them would alias some of their pages with a second type;
 * - the source's range is pinned. A user mapping of the record has the source user mapping's type; the record's
 *   kernel mapping is WC for a write-combined source and UC (PAGE_KERNEL_NOCACHE) for an uncached one. A byte written
 *   through the kernel mapping is read back through both user mappings, and a range pinned through the record's user
 *   mapping gets the same types;
 * - with the RM objects freed, the mappings removed and their files released, the pinned record still holds the
 *   source: its pages stay UC- in the linear map, and become write-back only when the record goes. The other
 *   allocation, which no refused range kept, is write-back as soon as its file is released. */
u32 nv_rs_rmapi_os_add_context(s32 descriptor,u32 protection,u64 token,u64 page_index,u32 caching);
u32 nv_rs_rmapi_os_kernel_map(u64 token,u64 size);
void *nv_rs_rmapi_os_kernel_address(u64 token);
/* The cache mode of the user area at `address` of the insmod process: the protection nv_rs_rmapi_mmap gave the area,
 * which vm_insert_page maps every page of it with. */
static bool rmapi_user_cache_is(unsigned long address,enum page_cache_mode mode)
{
 struct vm_area_struct *vma;bool same=false;
 mmap_read_lock(current->mm);
 vma=find_vma(current->mm,address);
 if(vma&&vma->vm_start<=address)same=(pgprot_val(vma->vm_page_prot)&_PAGE_CACHE_MASK)==(cachemode2protval(mode)&_PAGE_CACHE_MASK);
 mmap_read_unlock(current->mm);
 return same;
}
/* Every page of the kernel mapping of `token` has `mode`. */
static bool rmapi_kernel_map_cache_is(u64 token,enum page_cache_mode mode)
{
 unsigned long kernel=(unsigned long)nv_rs_rmapi_os_kernel_address(token);unsigned int i;
 for(i=0;i<16;i++)if(!kernel||!rmapi_pte_cache_is(kernel+i*PAGE_SIZE,mode))return false;
 return true;
}
/* A file of the control node and a descriptor of it in the insmod process, which holds a reference of its own. */
static int rmapi_ctl_open(struct file **node,int *fd)
{
 struct file *opened=filp_open("/dev/nvidia-rs-rmapi-ctl",O_RDWR,0);
 if(IS_ERR(opened))return (int)PTR_ERR(opened);
 *node=opened;
 *fd=get_unused_fd_flags(O_CLOEXEC);
 if(*fd<0)return *fd;
 fd_install(*fd,get_file(opened));
 return 0;
}
static int rmapi_user_pages_memtype_check(u32 cache)
{
 /* user mappings (pgprot_writecombine / pgprot_noncached) and the record's kernel mapping */
 enum page_cache_mode mode=cache==2?_PAGE_CACHE_MODE_WC:_PAGE_CACHE_MODE_UC_MINUS;
 enum page_cache_mode other_mode=cache==2?_PAGE_CACHE_MODE_UC_MINUS:_PAGE_CACHE_MODE_WC;
 enum page_cache_mode kernel_mode=cache==2?_PAGE_CACHE_MODE_WC:_PAGE_CACHE_MODE_UC;
 u32 other_cache=cache==2?1:2;
 struct file *node[3]={NULL,NULL,NULL};int fd[3]={-1,-1,-1};
 unsigned long base=0,record=0,mapped;u64 source=0,other=0,pin=0,again=0,phys[16]={0},other_phys[16]={0};
 int e=0;unsigned int i;u8 byte=0xa5;
 for(i=0;i<3&&!e;i++)e=rmapi_ctl_open(&node[i],&fd[i]);
 if(!e&&(nv_rs_rmapi_os_alloc_pages(16,PAGE_SIZE,false,cache,&source)||nv_rs_rmapi_os_alloc_pages(16,PAGE_SIZE,false,other_cache,&other)))e=-ENOMEM;
 for(i=0;i<16&&!e;i++)if(nv_rs_rmapi_os_page_phys(source,i,&phys[i])||nv_rs_rmapi_os_page_phys(other,i,&other_phys[i])||!rmapi_page_cache_is(phys[i],true)||!rmapi_page_cache_is(other_phys[i],true))e=-EPROTO;
 if(!e&&nv_rs_rmapi_os_kernel_map(source,16*PAGE_SIZE))e=-ENOMEM;
 if(!e&&!rmapi_kernel_map_cache_is(source,_PAGE_CACHE_MODE_UC))e=-EBADMSG;
 /* read-write contexts of the whole allocations (as RmMapMemory hands them to the control file) */
 if(!e&&(nv_rs_rmapi_os_add_context(fd[0],3,source,0,cache)||nv_rs_rmapi_os_add_context(fd[1],3,other,0,other_cache)))e=-EINVAL;
 if(!e){base=vm_mmap(NULL,0,48*PAGE_SIZE,PROT_READ|PROT_WRITE,MAP_PRIVATE|MAP_ANONYMOUS,0);if(IS_ERR_VALUE(base)){e=(int)(long)base;base=0;}}
 if(!e){mapped=vm_mmap(node[0],base+16*PAGE_SIZE,16*PAGE_SIZE,PROT_READ|PROT_WRITE,MAP_SHARED|MAP_FIXED,0);if(mapped!=base+16*PAGE_SIZE)e=IS_ERR_VALUE(mapped)?(int)(long)mapped:-EFAULT;}
 if(!e){mapped=vm_mmap(node[1],base+32*PAGE_SIZE,16*PAGE_SIZE,PROT_READ|PROT_WRITE,MAP_SHARED|MAP_FIXED,0);if(mapped!=base+32*PAGE_SIZE)e=IS_ERR_VALUE(mapped)?(int)(long)mapped:-EFAULT;}
 if(!e&&(!rmapi_user_cache_is(base+16*PAGE_SIZE,mode)||!rmapi_user_cache_is(base+32*PAGE_SIZE,other_mode)))e=-EMEDIUMTYPE;
 /* anonymous memory and the source; the source and the other type; all three */
 if(!e&&nv_rs_rmapi_os_lock_user_pages(base+15*PAGE_SIZE,2,true,&pin)!=0x1e)e=-EBADE;
 if(!e&&nv_rs_rmapi_os_lock_user_pages(base+31*PAGE_SIZE,2,true,&pin)!=0x1e)e=-EBADE;
 if(!e&&nv_rs_rmapi_os_lock_user_pages(base+16*PAGE_SIZE,32,true,&pin)!=0x1e)e=-EBADE;
 if(!e&&nv_rs_rmapi_os_lock_user_pages(base,48,true,&pin)!=0x1e)e=-EBADE;
 if(pin){nv_rs_rmapi_os_unlock_user_pages(pin);pin=0;}
 if(!e&&nv_rs_rmapi_os_lock_user_pages(base+16*PAGE_SIZE,16,true,&pin))e=-ENOMEM;
 if(!e&&nv_rs_rmapi_os_kernel_write(pin,3*PAGE_SIZE+5,&byte,1))e=-EIO;
 if(!e&&!rmapi_kernel_map_cache_is(pin,kernel_mode))e=-EBADSLT;
 /* a user mapping of the pinned record, and a range pinned through it */
 if(!e&&nv_rs_rmapi_os_add_context(fd[2],3,pin,0,cache))e=-EINVAL;
 if(!e){record=vm_mmap(node[2],0,16*PAGE_SIZE,PROT_READ|PROT_WRITE,MAP_SHARED,0);if(IS_ERR_VALUE(record)){e=(int)(long)record;record=0;}}
 if(!e&&!rmapi_user_cache_is(record,mode))e=-EBADRQC;
 byte=0;
 if(!e&&(copy_from_user(&byte,(const void __user *)(base+19*PAGE_SIZE+5),1)||byte!=0xa5))e=-EPROTO;
 byte=0;
 if(!e&&(copy_from_user(&byte,(const void __user *)(record+3*PAGE_SIZE+5),1)||byte!=0xa5))e=-EPROTO;
 if(!e&&nv_rs_rmapi_os_lock_user_pages(record,16,true,&again))e=-ENOMEM;
 if(!e&&nv_rs_rmapi_os_kernel_map(again,16*PAGE_SIZE))e=-ENOMEM;
 if(!e&&!rmapi_kernel_map_cache_is(again,kernel_mode))e=-EBADSLT;
 if(again)nv_rs_rmapi_os_unlock_user_pages(again);
 /* the RM objects, the mappings and the last references to their files go first */
 if(record)vm_munmap(record,16*PAGE_SIZE);
 if(source)nv_rs_rmapi_os_free_pages(source);
 if(other)nv_rs_rmapi_os_free_pages(other);
 if(base)vm_munmap(base,48*PAGE_SIZE);
 for(i=0;i<3;i++)if(fd[i]>=0)close_fd(fd[i]);
#if LINUX_VERSION_CODE >= KERNEL_VERSION(6, 6, 0)
 for(i=0;i<3;i++)if(node[i])__fput_sync(node[i]);
 for(i=0;i<16&&!e;i++)if(!rmapi_page_cache_is(other_phys[i],false))e=-EUCLEAN;
 for(i=0;i<16&&!e;i++)if(!rmapi_page_cache_is(phys[i],true))e=-ESTALE;
 if(!e&&nv_rs_rmapi_os_kernel_write(pin,15*PAGE_SIZE,&byte,1))e=-EIO;
 if(pin)nv_rs_rmapi_os_unlock_user_pages(pin);
 for(i=0;i<16&&!e;i++)if(!rmapi_page_cache_is(phys[i],false))e=-EPROTO;
#else
 /* Before 6.6, __fput_sync() BUG()s outside a kthread, and fput() from insmod defers the final release to the return
  * to user space, after this check. Only the half before the release runs there. */
 for(i=0;i<3;i++)if(node[i])fput(node[i]);
 if(pin)nv_rs_rmapi_os_unlock_user_pages(pin);
 if(!e)pr_info("NV_RS_VM_NOTE rmapi pinned mapping (cache type %u): lifetime half skipped before 6.6\n",cache);
#endif
 if(e)pr_err("NV_RS_VM_FAIL rmapi pinned mapping (cache type %u): %d\n",cache,e);
 return e;
}
/* CodeRabbit on #388: a pinned record holds each allocation once, however many areas of the range map it. An uncached
 * source allocation of 16 pages is mapped over pages 0-15 of a 32-page area of the insmod process, and that mapping is
 * split in two at page 8 into the areas mprotect of its second half leaves (no module can call mprotect): a second
 * context of the source from its page 8 is mapped over pages 8-15 (MAP_FIXED), so two adjacent areas map the source's
 * pages 0-7 and 8-15 as before.
 * - the range over both areas is pinned (record 1) and holds the source once;
 * - record 1 is mapped over pages 16-31 and split at page 24 the same way, and the range over both of its areas is
 *   pinned (record 2): it holds the source once, the allocation record 1 holds, once;
 * - all 32 pages, two areas of the source and two of record 1, are pinned (record 3): the source once.
 * Counting every area held it 2, 4 and 6 times. A byte written through record 3 reads back through both mappings.
 * With records 2 and 3 gone, the source's RM object freed, the mappings removed and their files released, record 1
 * alone keeps the source (its pages stay UC-); when record 1 goes the last use is dropped and they are write-back. */
u64 nv_rs_rmapi_os_pinned_sources(u64 token,u64 source,u64 *of_source);
/* Maps the mapping context of `node` at `address` for `pages` pages, over what is there. */
static int rmapi_map_fixed(struct file *node,unsigned long address,unsigned long pages)
{
 unsigned long mapped=vm_mmap(node,address,pages*PAGE_SIZE,PROT_READ|PROT_WRITE,MAP_SHARED|MAP_FIXED,0);
 if(mapped==address)return 0;
 return IS_ERR_VALUE(mapped)?(int)(long)mapped:-EFAULT;
}
/* Two areas of the insmod process meet at `address` and map the same allocation of the RM API node. */
static bool rmapi_split_at(unsigned long address)
{
 struct vm_area_struct *low,*high;bool split=false;
 mmap_read_lock(current->mm);
 low=find_vma(current->mm,address-1);
 high=find_vma(current->mm,address);
 if(low&&high&&low!=high&&low->vm_end==address&&high->vm_start==address)
  split=low->vm_ops==high->vm_ops&&low->vm_private_data&&low->vm_private_data==high->vm_private_data;
 mmap_read_unlock(current->mm);
 return split;
}
/* The pinned record `pin` (record `number`) holds one entry, the allocation `source`. */
static int rmapi_holds_once(u64 pin,u64 source,unsigned int number)
{
 u64 of=0,held=nv_rs_rmapi_os_pinned_sources(pin,source,&of);
 if(held==1&&of==1)return 0;
 pr_err("NV_RS_VM_FAIL rmapi pinned split mapping: record %u holds %llu entries, %llu of them the source\n",number,held,of);
 return -EBADE;
}
static int rmapi_user_pages_split_check(void)
{
 struct file *node[4]={NULL,NULL,NULL,NULL};int fd[4]={-1,-1,-1,-1};
 unsigned long base=0;u64 source=0,pin[3]={0,0,0},phys[16]={0};
 int e=0;unsigned int i;u8 byte=0x6b;
 for(i=0;i<4&&!e;i++)e=rmapi_ctl_open(&node[i],&fd[i]);
 if(!e&&nv_rs_rmapi_os_alloc_pages(16,PAGE_SIZE,false,1,&source))e=-ENOMEM;
 for(i=0;i<16&&!e;i++)if(nv_rs_rmapi_os_page_phys(source,i,&phys[i]))e=-EPROTO;
 if(!e&&(nv_rs_rmapi_os_add_context(fd[0],3,source,0,1)||nv_rs_rmapi_os_add_context(fd[1],3,source,8,1)))e=-EINVAL;
 if(!e){base=vm_mmap(NULL,0,32*PAGE_SIZE,PROT_READ|PROT_WRITE,MAP_PRIVATE|MAP_ANONYMOUS,0);if(IS_ERR_VALUE(base)){e=(int)(long)base;base=0;}}
 if(!e)e=rmapi_map_fixed(node[0],base,16);
 if(!e)e=rmapi_map_fixed(node[1],base+8*PAGE_SIZE,8);
 if(!e&&!rmapi_split_at(base+8*PAGE_SIZE))e=-ENOTUNIQ;
 if(!e&&nv_rs_rmapi_os_lock_user_pages(base,16,true,&pin[0]))e=-ENOMEM;
 if(!e)e=rmapi_holds_once(pin[0],source,1);
 /* record 1's mapping, split the same way, pinned across both of its areas */
 if(!e&&(nv_rs_rmapi_os_add_context(fd[2],3,pin[0],0,1)||nv_rs_rmapi_os_add_context(fd[3],3,pin[0],8,1)))e=-EINVAL;
 if(!e)e=rmapi_map_fixed(node[2],base+16*PAGE_SIZE,16);
 if(!e)e=rmapi_map_fixed(node[3],base+24*PAGE_SIZE,8);
 if(!e&&!rmapi_split_at(base+24*PAGE_SIZE))e=-ENOTUNIQ;
 if(!e&&nv_rs_rmapi_os_lock_user_pages(base+16*PAGE_SIZE,16,true,&pin[1]))e=-ENOMEM;
 if(!e)e=rmapi_holds_once(pin[1],source,2);
 if(!e&&nv_rs_rmapi_os_lock_user_pages(base,32,true,&pin[2]))e=-ENOMEM;
 if(!e)e=rmapi_holds_once(pin[2],source,3);
 /* page 20 of the range is record 1's page 4, the source's page 4 */
 if(!e&&nv_rs_rmapi_os_kernel_write(pin[2],20*PAGE_SIZE+3,&byte,1))e=-EIO;
 byte=0;
 if(!e&&(copy_from_user(&byte,(const void __user *)(base+4*PAGE_SIZE+3),1)||byte!=0x6b))e=-EPROTO;
 byte=0;
 if(!e&&(copy_from_user(&byte,(const void __user *)(base+20*PAGE_SIZE+3),1)||byte!=0x6b))e=-EPROTO;
 for(i=2;i>0;i--)if(pin[i])nv_rs_rmapi_os_unlock_user_pages(pin[i]);
 if(source)nv_rs_rmapi_os_free_pages(source);
 if(base)vm_munmap(base,32*PAGE_SIZE);
 for(i=0;i<4;i++)if(fd[i]>=0)close_fd(fd[i]);
#if LINUX_VERSION_CODE >= KERNEL_VERSION(6, 6, 0)
 for(i=0;i<4;i++)if(node[i])__fput_sync(node[i]);
 for(i=0;i<16&&!e;i++)if(!rmapi_page_cache_is(phys[i],true))e=-ESTALE;
 if(pin[0])nv_rs_rmapi_os_unlock_user_pages(pin[0]);
 for(i=0;i<16&&!e;i++)if(!rmapi_page_cache_is(phys[i],false))e=-EUCLEAN;
#else
 /* as in rmapi_user_pages_memtype_check: the files' last release comes after this check before 6.6 */
 for(i=0;i<4;i++)if(node[i])fput(node[i]);
 if(pin[0])nv_rs_rmapi_os_unlock_user_pages(pin[0]);
 if(!e)pr_info("NV_RS_VM_NOTE rmapi pinned split mapping: lifetime half skipped before 6.6\n");
#endif
 if(e)pr_err("NV_RS_VM_FAIL rmapi pinned split mapping: %d\n",e);
 return e;
}
static void thread_native_check(void)
{
 struct nv_rs_thread_context context;
 CHECK(nv_rs_thread_current(NULL)==-EINVAL);
 CHECK(nv_rs_thread_current(&context)==0);
 CHECK(context.thread_id==(u64)current->pid && context.in_interrupt==0 &&
       context.cpu<nv_rs_thread_cpu_id_limit());
}
static void clock_store_native_check(void)
{
 unsigned long flags;
 u8 *buffer;
 size_t i;
 CHECK(nv_rs_clock_store_process_context());
 CHECK(nv_rs_clock_store_alloc(0)==NULL);
 buffer=nv_rs_clock_store_alloc(PAGE_SIZE);
 CHECK(buffer!=NULL);
 for(i=0;i<PAGE_SIZE;i++)if(buffer[i])break;
 CHECK(i==PAGE_SIZE);
 CHECK(nv_rs_clock_store_free(buffer)==0);
 local_irq_save(flags);
 CHECK(!nv_rs_clock_store_process_context());
 CHECK(nv_rs_clock_store_alloc(8)==NULL);
 CHECK(nv_rs_clock_store_free(NULL)==-EWOULDBLOCK);
 local_irq_restore(flags);
}
static int uvm_dma_ledger_page(struct pci_dev *pdev, void *cpu, struct page *head)
{
 u32 gpu_id = ((u32)pci_domain_nr(pdev->bus) << 16) |
              ((u32)pdev->bus->number << 8) | PCI_SLOT(pdev->devfn);
 u64 first, cached, remapped;
 struct page *exact;
 int rc = -EIO;

 exact = nv_rs_uvm_dma_page_get(cpu);
 if (exact != virt_to_page(cpu) || page_ref_count(head) != 2) {
     nv_rs_uvm_dma_page_put(exact);
     return -EIO;
 }
 nv_rs_uvm_dma_page_put(exact);
 if (page_ref_count(head) != 1)
     return -EIO;

 first = nv_rs_uvm_cpu_to_dma(gpu_id, cpu);
 cached = nv_rs_uvm_cpu_to_dma(gpu_id, cpu);
 if (!first || first != cached || page_ref_count(head) != 2)
     goto out;

 nv_rs_uvm_unmap_gpu_dev(&pdev->dev);
 if (page_ref_count(head) != 1)
     goto out;

 remapped = nv_rs_uvm_cpu_to_dma(gpu_id, cpu);
 if (!remapped || page_ref_count(head) != 2)
     goto out;

 nv_rs_uvm_unmap_cpu_dma(cpu);
 if (page_ref_count(head) == 1)
     rc = 0;
out:
 nv_rs_uvm_unmap_cpu_dma(cpu);
 return rc;
}

static int uvm_dma_ledger_check(struct pci_dev *pdev)
{
 void *cpu;
 u8 *bytes;
 u64 phys;
 struct page *compound;
 int rc;

 rc = nv_rs_uvm_alloc_pt_page(&phys, &cpu);
 if (rc)
     return rc;
 bytes = cpu;
 if (phys != page_to_phys(virt_to_page(cpu)) ||
     phys != nv_rs_uvm_cpu_to_phys(bytes + 1) || memchr_inv(cpu, 0, PAGE_SIZE)) {
     nv_rs_uvm_free_pt_page(cpu);
     return -EIO;
 }
 nv_rs_uvm_write32(cpu, 1, 0x01234567);
 nv_rs_uvm_write64(cpu, PAGE_SIZE - sizeof(u64), 0xfedcba9876543210ULL);
 nv_rs_uvm_write32(cpu, PAGE_SIZE - 1, 0);
 if (get_unaligned_le32(bytes + 1) != 0x01234567 ||
     get_unaligned_le64(bytes + PAGE_SIZE - sizeof(u64)) != 0xfedcba9876543210ULL) {
     nv_rs_uvm_free_pt_page(cpu);
     return -EIO;
 }
 rc = uvm_dma_ledger_page(pdev, cpu, virt_to_page(cpu));
 nv_rs_uvm_free_pt_page(cpu);
 if (rc)
     return rc;

 /* Map the tail while proving that references stay on the compound head. */
 compound = alloc_pages(GFP_KERNEL | __GFP_COMP, 1);
 if (!compound)
     return -ENOMEM;
 rc = uvm_dma_ledger_page(pdev, page_address(compound + 1), compound);
 __free_pages(compound, 1);
 if (!rc)
     pr_info("NV_RS_VM_UVM_DMA_LEDGER_OK\n");
 else
     pr_err("NV_RS_VM_FAIL UVM DMA ledger references\n");
 return rc;
}

/* Guest-only telemetry source. The production adapter must keep the newer
 * mirror sample and discard the stale polling result. */
static atomic_t hwmon_polls = ATOMIC_INIT(0);
int nv_rs_ga10x_hwmon_poll(u32 gpu_id, struct nv_rs_hwmon_sample *out);
int nv_rs_ga10x_hwmon_poll(u32 gpu_id, struct nv_rs_hwmon_sample *out)
{
    struct nv_rs_hwmon_sample mirror = {
        .valid_mask = NV_RS_HWMON_VALID_TEMP | NV_RS_HWMON_VALID_PSTATE,
        .temp_mc = 47000,
        .pstate = 2,
    };

    bool first = atomic_inc_return(&hwmon_polls) == 1;

    if (first)
        nv_rs_hwmon_update_sample(gpu_id, &mirror);
    out->valid_mask = NV_RS_HWMON_VALID_TEMP | NV_RS_HWMON_VALID_POWER;
    out->temp_mc = first ? 46000 : 48000;
    out->power_uw = 52000000;
    return 0;
}

static int hwmon_start(struct pci_dev *pdev)
{
    u32 gpu_id = ((u32)pci_domain_nr(pdev->bus) << 16) |
                 ((u32)pdev->bus->number << 8) | PCI_SLOT(pdev->devfn);
    int err;

    nv_rs_hwmon_init();
    err = nv_rs_hwmon_register_dev(&pdev->dev, gpu_id);
    if (err)
        return err;
    err = nv_rs_hwmon_register_dev(&pdev->dev, gpu_id);
    if (err != -EEXIST) {
        nv_rs_hwmon_unregister_dev(&pdev->dev);
        return -EINVAL;
    }
    nv_rs_hwmon_update(gpu_id, 0, 0, 1020000, 1500, 2000, 150, 2);
    nv_rs_hwmon_set_limits(gpu_id, 125000, 83, 96);
    return 0;
}

static int rmapi_start(void)
{
 int e=nv_rs_rmapi_node_init();
 if(e)return e;
 rmapi_gpu=pci_get_device(0x1234,0x11e8,NULL);
 if(!rmapi_gpu){nv_rs_rmapi_node_exit();return -ENODEV;}
 e=nv_rs_rmapi_node_gpu_add(rmapi_gpu,0x140000a1);
 if(e!=0){pci_dev_put(rmapi_gpu);rmapi_gpu=NULL;nv_rs_rmapi_node_exit();return e<0?e:-EINVAL;}
 e=uvm_dma_ledger_check(rmapi_gpu);
 if(!e)e=nv_rs_rmapi_node_gpu_reader(rmapi_gpu,rmapi_read32,NULL,NULL);
 if(!e)e=rmapi_sysmem_check(rmapi_gpu,0);
 if(!e)e=rmapi_sysmem_check(rmapi_gpu,2);
 if(!e)e=rmapi_user_pages_check();
 if(!e)e=rmapi_user_pages_memtype_check(1);
 if(!e)e=rmapi_user_pages_memtype_check(2);
 if(!e)e=rmapi_user_pages_split_check();
 if(!e)e=hwmon_start(rmapi_gpu);
 if(e){nv_rs_rmapi_node_gpu_remove(rmapi_gpu);pci_dev_put(rmapi_gpu);rmapi_gpu=NULL;nv_rs_rmapi_node_exit();return e;}
 return 0;
}
static void rmapi_stop(void){if(!rmapi_gpu)return;nv_rs_hwmon_unregister_dev(&rmapi_gpu->dev);nv_rs_rmapi_node_gpu_remove(rmapi_gpu);pci_dev_put(rmapi_gpu);rmapi_gpu=NULL;nv_rs_rmapi_node_exit();}
static int __init start(void){nv_rs_gpu_owner_init_globals();int e=nv_rs_event_workqueue_init();if(e)return e;nv_rs_software_manager_lock_init();nv_rs_uvm_dma_lock_init();e=vm_software_manager_init();if(e){WARN_ON(vm_software_manager_shutdown());nv_rs_event_workqueue_destroy();return e;}clock_store_native_check();thread_native_check();e=pci_register_driver(&driver);if(e){WARN_ON(vm_software_manager_shutdown());nv_rs_event_workqueue_destroy();return e;}if(!passed){pci_unregister_driver(&driver);WARN_ON(vm_software_manager_shutdown());nv_rs_event_workqueue_destroy();return -ENODEV;}e=rmapi_start();if(e){nv_rs_uvm_drain_cpu_dma_ht();pci_unregister_driver(&driver);WARN_ON(vm_software_manager_shutdown());nv_rs_event_workqueue_destroy();return e;}return 0;}
static void __exit stop(void){rmapi_stop();nv_rs_uvm_drain_cpu_dma_ht();pci_unregister_driver(&driver);nv_rs_event_workqueue_destroy();WARN_ON(vm_software_manager_shutdown());}
module_init(start);module_exit(stop);MODULE_LICENSE("Dual MIT/GPL");MODULE_DESCRIPTION("Guest-only PCI/DMA/IRQ adapter validation on QEMU EDU");
