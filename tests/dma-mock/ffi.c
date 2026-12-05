#include "dma_mock.h"
#include "../../kernel-open/nvidia/dma_adapter.h"

extern void fixture_dma_set_allocation_guard(bool required, bool held);
extern unsigned fixture_live_dma(void);
extern unsigned fixture_full_barriers(void);
extern unsigned fixture_dma_alloc_calls(void);
extern unsigned fixture_dma_acquires(void);
extern unsigned fixture_dma_releases(void);
extern void fixture_dma_fail_allocate(bool fail);

/* MMIO dispatch mocks for GPU lifetime integration. Actual PCI adapter access
 * and removal serialization are exercised in the EDU guest instead. */
static unsigned fixture_register_calls;
static u32 fixture_register_value;
static bool fixture_fault_size_enabled, fixture_fault_size_held;
static u32 fixture_fault_size_value, fixture_fault_size_default;
static unsigned fixture_fault_size_writes, fixture_fault_size_fail_at;
void fixture_fault_size_config(u32 value,u32 capacity,unsigned fail_at)
{ fixture_fault_size_enabled=true;fixture_fault_size_held=false;fixture_dma_set_allocation_guard(true,false);fixture_fault_size_value=value;
  fixture_fault_size_default=capacity;fixture_fault_size_writes=0;fixture_fault_size_fail_at=fail_at; }
int fixture_fault_size_lock(void)
{ if(fixture_fault_size_held)return -EBUSY;fixture_fault_size_held=true;fixture_dma_set_allocation_guard(fixture_fault_size_enabled,true);return 0; }
void fixture_fault_size_unlock(void){assert(fixture_fault_size_held);fixture_fault_size_held=false;fixture_dma_set_allocation_guard(fixture_fault_size_enabled,false);}
unsigned fixture_fault_size_issued(void){return fixture_fault_size_writes;}
bool fixture_fault_size_locked(void){return fixture_fault_size_held;}
void fixture_fault_size_disable(void){assert(!fixture_fault_size_held);fixture_fault_size_enabled=false;fixture_dma_set_allocation_guard(false,false);}


static bool fixture_bind_enabled,fixture_bind_fail_write;
static u32 fixture_bind_word,fixture_bind_states[8];
static unsigned fixture_bind_count,fixture_bind_cursor,fixture_bind_reads,fixture_bind_fence;
void fixture_bind_config(const u32 *states,unsigned count,bool fail_write)
{assert(count&&count<=8);fixture_bind_enabled=true;fixture_bind_fail_write=fail_write;
 memcpy(fixture_bind_states,states,count*sizeof(u32));fixture_bind_count=count;
 fixture_bind_cursor=fixture_bind_reads=0;fixture_bind_word=0;fixture_bind_fence=fixture_full_barriers();}
u32 fixture_bind_last_word(void){return fixture_bind_word;}
unsigned fixture_bind_status_reads(void){return fixture_bind_reads;}
void fixture_bind_disable(void){assert(!fixture_fault_size_held);fixture_bind_enabled=false;}
static bool fixture_tlb_enabled,fixture_tlb_fail,fixture_tlb_busy;
static unsigned fixture_tlb_stage,fixture_tlb_flushes;
static u32 fixture_tlb_low,fixture_tlb_high,fixture_tlb_command;
void fixture_tlb_config(bool fail,bool busy) {fixture_tlb_enabled=true;fixture_tlb_fail=fail;fixture_tlb_busy=busy;fixture_tlb_stage=fixture_tlb_flushes=0;fixture_tlb_low=fixture_tlb_high=fixture_tlb_command=0;}
void fixture_tlb_disable(void){assert(!fixture_fault_size_held);fixture_tlb_enabled=false;}
unsigned fixture_tlb_flush_count(void){return fixture_tlb_flushes;}
u32 fixture_tlb_target_low(void){return fixture_tlb_low;}
u32 fixture_tlb_target_high(void){return fixture_tlb_high;}
u32 fixture_tlb_trigger(void){return fixture_tlb_command;}
void fixture_register_reset(void){fixture_register_calls=0;fixture_register_value=0;}
unsigned fixture_register_accesses(void){return fixture_register_calls;}
#include "vram_model.h"
/* No PCI Device Serial Number capability in the fixture; pci_get_dsn() returns 0 in that case. */
u64 nv_rs_pci_dsn(struct nv_rs_pci *p){(void)p;return 0;}
int nv_rs_pci_read32(struct nv_rs_pci *p,u64 offset,u32 *value)
{
 fixture_register_calls++;
 if(nv_rs_pci_is_removed(p))return -ENODEV;
 if(fixture_vram_enabled)return fixture_vram_read(offset,value);
 if(fixture_fault_size_enabled && offset==0x100e34) {
  if(!fixture_fault_size_held)return -EPERM;
  *value=fixture_fault_size_value;return 0;
 }
 if(fixture_bind_enabled && offset==0x1710) {
  if(!fixture_fault_size_held || fixture_full_barriers()<=fixture_bind_fence)return -EPERM;
  fixture_bind_reads++;*value=fixture_bind_states[fixture_bind_cursor];
  if(fixture_bind_cursor+1<fixture_bind_count)fixture_bind_cursor++;
  return 0;
 }
 if(fixture_tlb_enabled && (offset==0x100c80 || offset==0x70000)) {
  if(!fixture_fault_size_held)return -EPERM;
  if(offset==0x100c80){assert(fixture_tlb_stage==0 || fixture_tlb_stage==3);*value=fixture_tlb_stage==0?0x10000:0x8000;}
  else {assert(fixture_tlb_flushes>0);*value=fixture_tlb_busy?3:0;}
  return 0;
 }
 if(offset!=0x50)return -EINVAL;
 *value=fixture_register_value;return 0;
}
int nv_rs_pci_write32(struct nv_rs_pci *p,u64 offset,u32 value)
{
 fixture_register_calls++;
 if(nv_rs_pci_is_removed(p))return -ENODEV;
 if(fixture_vram_enabled)return fixture_vram_write(offset,value);
 if(fixture_fault_size_enabled && offset==0x100e34) {
  if(!fixture_fault_size_held)return -EPERM;
  fixture_fault_size_writes++;
  if(fixture_fault_size_writes==fixture_fault_size_fail_at)return -EIO;
  fixture_fault_size_value=(value&0x40000000)?((value&0xfff00000)|fixture_fault_size_default):value;
  return 0;
 }
 if(fixture_bind_enabled && offset==0x1714) {
  if(!fixture_fault_size_held)return -EPERM;
  fixture_bind_fence=fixture_full_barriers();
  if(fixture_bind_fail_write)return -EIO;
  fixture_bind_word=value;return 0;
 }
 if(fixture_tlb_enabled && (offset==0x100cb8 || offset==0x100cec || offset==0x100cbc || offset==0x70000)) {
  if(!fixture_fault_size_held)return -EPERM;
  if(offset==0x100cb8){assert(fixture_tlb_stage==0);fixture_tlb_low=value;fixture_tlb_stage=1;}
  else if(offset==0x100cec){assert(fixture_tlb_stage==1);fixture_tlb_high=value;fixture_tlb_stage=2;}
  else if(offset==0x100cbc){assert(fixture_tlb_stage==2);fixture_tlb_command=value;fixture_tlb_stage=3;if(fixture_tlb_fail)return -EIO;}
  else {assert(fixture_tlb_stage==3);assert(value==1);fixture_tlb_flushes++;}
  return 0;
 }
 if(offset!=0x50)return -EINVAL;
 fixture_register_value=value;return 0;
}

static bool fault_cpu_alloc_fail;
static unsigned fault_cpu_free_fail, fault_cpu_live;
void fixture_fault_cpu_fail_alloc(bool fail){fault_cpu_alloc_fail=fail;}
void fixture_fault_cpu_fail_free(unsigned count){fault_cpu_free_fail=count;}
unsigned fixture_fault_cpu_live(void){return fault_cpu_live;}
void *nv_rs_clock_store_alloc(size_t bytes){void*p;if(fault_cpu_alloc_fail)return NULL;p=calloc(1,bytes);if(p)fault_cpu_live++;return p;}
int nv_rs_clock_store_free(void *p){if(fault_cpu_free_fail){fault_cpu_free_fail--;return -EAGAIN;}if(p){assert(fault_cpu_live>0);fault_cpu_live--;free(p);}return 0;}
static bool event_process=true;
void fixture_event_process(bool value){event_process=value;}
bool nv_rs_clock_store_process_context(void){return event_process;}
