// SPDX-License-Identifier: MIT
/* Linux page primitives used by UVM. */
#include <linux/mm.h>

u64 nv_rs_uvm_cpu_to_phys(void *cpu_ptr);
void nv_rs_uvm_write32(void *cpu_ptr, u32 offset, u32 val);
void nv_rs_uvm_write64(void *cpu_ptr, u32 offset, u64 val);
int nv_rs_uvm_alloc_phys_pages(u32 order, u64 *phys_out, void **cpu_out);
int nv_rs_uvm_alloc_pt_page(u64 *phys_out, void **cpu_out);
void nv_rs_uvm_free_pt_page(void *cpu_ptr);
int nv_rs_uvm_insert_page(void *vma_ptr, u64 addr, void *cpu_ptr);
extern void nv_rs_uvm_unmap_cpu_dma(void *cpu_ptr);

struct page *nv_rs_uvm_dma_page_get(void *cpu_ptr);
struct page *nv_rs_uvm_dma_page_get(void *cpu_ptr)
{
    struct page *page = virt_to_page(cpu_ptr);

    get_page(page);
    return page;
}

void nv_rs_uvm_dma_page_put(struct page *page);
void nv_rs_uvm_dma_page_put(struct page *page)
{
    put_page(page);
}

u64 nv_rs_uvm_cpu_to_phys(void *cpu_ptr)
{
    if (!cpu_ptr)
        return 0;
    return (u64)PFN_PHYS(page_to_pfn(virt_to_page(cpu_ptr)));
}

void nv_rs_uvm_write32(void *cpu_ptr, u32 offset, u32 val)
{
    if (cpu_ptr && offset <= PAGE_SIZE - sizeof(u32)) {
        smp_wmb();
        WRITE_ONCE(*(u32 *)((u8 *)cpu_ptr + offset), val);
    }
}

int nv_rs_uvm_alloc_phys_pages(u32 order, u64 *phys_out, void **cpu_out)
{
    struct page *page;

    if (!phys_out || !cpu_out)
        return -EINVAL;
    page = alloc_pages(GFP_KERNEL | __GFP_ZERO, order);
    if (!page)
        return -ENOMEM;
    *phys_out = (u64)PFN_PHYS(page_to_pfn(page));
    *cpu_out = page_address(page);
    return 0;
}

int nv_rs_uvm_alloc_pt_page(u64 *phys_out, void **cpu_out)
{
    return nv_rs_uvm_alloc_phys_pages(0, phys_out, cpu_out);
}

void nv_rs_uvm_free_pt_page(void *cpu_ptr)
{
    if (!cpu_ptr)
        return;
    nv_rs_uvm_unmap_cpu_dma(cpu_ptr);
    free_page((unsigned long)cpu_ptr);
}

void nv_rs_uvm_write64(void *cpu_ptr, u32 offset, u64 val)
{
    if (cpu_ptr && offset <= PAGE_SIZE - sizeof(u64)) {
        smp_wmb();
        WRITE_ONCE(*(u64 *)((u8 *)cpu_ptr + offset), val);
    }
}

int nv_rs_uvm_insert_page(void *vma_ptr, u64 addr, void *cpu_ptr)
{
    struct vm_area_struct *vma = vma_ptr;
    struct page *page;
    if (!vma || !cpu_ptr)
        return -EINVAL;
    page = virt_to_page(cpu_ptr);
    return vm_insert_page(vma, (unsigned long)addr, page);
}
