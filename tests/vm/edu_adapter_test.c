// SPDX-License-Identifier: MIT
/* Guest-only exercise of production Linux adapters, not an NVIDIA HAL. */
#include <linux/module.h>
#include <linux/pci.h>
#include <linux/completion.h>
#include <linux/delay.h>
#include <linux/jiffies.h>
#include <linux/mm.h>
#include <linux/slab.h>
#include <linux/mm.h>
#include <linux/kthread.h>
#include <linux/fs.h>
#include <linux/file.h>
#include <linux/fdtable.h>
#include <linux/interrupt.h>
#include <linux/string.h>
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
#include <linux/acpi.h>
#include "uvm_node.h"
#include <linux/version.h>
#if LINUX_VERSION_CODE >= KERNEL_VERSION(6, 12, 0)
#include <linux/unaligned.h>
#else
#include <asm/unaligned.h>
#endif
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
extern void vm_gpu_fail_closes(unsigned int);
extern int vm_native_memory(void *,struct nv_rs_pci *);
static unsigned int native_memory_checks,os_event_checks,device_software_checks;
static unsigned int checks;
static unsigned int gpu_cleanup_retries;
static unsigned int gpu_register_checks;
static unsigned int gpu_operation_checks;
static unsigned int nano_timer_checks,gpu_registry_checks,gpu_registry_cleanup_retries;
extern u32 vm_edu_irq_allowed(void);
extern void vm_edu_host_checks(void);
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
 if (mode!=vm_edu_irq_allowed() || !irq_has_action(pdev->irq)) return -EIO;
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
 CHECK(!vm_cold_msi_config(locked,vm_edu_irq_allowed()==NV_RS_IRQ_MSI));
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
bool vm_edu_scheduling_context_matches(void);
bool vm_edu_scheduling_context_matches(void)
{
    u32 expected = (in_hardirq() ? 1 : 0) | (in_interrupt() ? 2 : 0) |
                   (irqs_disabled() ? 4 : 0) | (in_atomic() ? 8 : 0);

    return nv_rs_os_context() == expected;
}

bool vm_edu_scheduling_context_transitions(void);
bool vm_edu_scheduling_context_transitions(void)
{
    unsigned long irq_flags;
    bool process, irq_disabled, bh_disabled, preempt_disabled;

    process = vm_edu_scheduling_context_matches();
    local_irq_save(irq_flags);
    irq_disabled = vm_edu_scheduling_context_matches();
    local_irq_restore(irq_flags);
    local_bh_disable();
    bh_disabled = vm_edu_scheduling_context_matches();
    local_bh_enable();
    preempt_disable();
    preempt_disabled = vm_edu_scheduling_context_matches();
    preempt_enable();

    return process && irq_disabled && bh_disabled && preempt_disabled;
}

bool vm_edu_pci_metadata_matches(struct pci_dev *pdev, struct nv_rs_pci *lease);
bool vm_edu_pci_metadata_matches(struct pci_dev *pdev, struct nv_rs_pci *lease)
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

void vm_edu_gsp_services_check(struct nv_rs_pci *pci, struct pci_dev *pdev);
void vm_edu_gsp_services_check(struct nv_rs_pci *pci, struct pci_dev *pdev)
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

u32 vm_edu_expected_rom_status(struct pci_dev *pdev);
u32 vm_edu_expected_rom_status(struct pci_dev *pdev)
{
    return IS_ENABLED(CONFIG_ACPI) ?
           (ACPI_HANDLE(&pdev->dev) ? 0xffff : 0x1f) : 0x56;
}

struct vm_lifetime_report {
    u32 checks, gpu_cleanup_retries, gpu_register_checks, gpu_operation_checks,
        nano_timer_checks, os_event_checks, device_software_checks,
        gpu_registry_checks, native_memory_checks, gpu_registry_cleanup_retries;
};

void vm_edu_gpu_lifetime(struct nv_rs_pci *pci, struct vm_lifetime_report *report);
void vm_edu_gpu_lifetime(struct nv_rs_pci *pci, struct vm_lifetime_report *report)
{
    gpu_lifetime(pci);
    *report = (struct vm_lifetime_report) {
        checks, gpu_cleanup_retries, gpu_register_checks, gpu_operation_checks,
        nano_timer_checks, os_event_checks, device_software_checks,
        gpu_registry_checks, native_memory_checks, gpu_registry_cleanup_retries,
    };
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
void vm_edu_host_checks(void)
{
    clock_store_native_check();
    thread_native_check();
}
