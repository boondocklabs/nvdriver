// SPDX-License-Identifier: MIT
/* Guest-only exercise of production Linux adapters, not an NVIDIA HAL. */
#include <linux/interrupt.h>
#include <linux/mm.h>
#include <linux/sched.h>
#include "scheduling_adapter.h"
#include "thread_adapter.h"

extern bool nv_rs_clock_store_process_context(void);
extern void *nv_rs_clock_store_alloc(size_t bytes);
extern int nv_rs_clock_store_free(void *buffer);

int vm_nano_call_irqoff(void *timer,int (*call)(void *))
{
 unsigned long flags;int result;
 local_irq_save(flags);result=call(timer);local_irq_restore(flags);
 return result;
}
static unsigned int checks;
#define CHECK(x) do { if (!(x)) panic("NV_RS_VM_FAIL line %d",__LINE__); checks++; } while(0)

u32 vm_edu_host_check_count(void);
u32 vm_edu_host_check_count(void)
{
    return checks;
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
void vm_edu_host_checks(void);
void vm_edu_host_checks(void)
{
    clock_store_native_check();
    thread_native_check();
}
