#ifndef DMA_MOCK_H
#define DMA_MOCK_H
#include "linux/types.h"
#include <stdlib.h>
#include <string.h>
#include <errno.h>
#include <pthread.h>
#include <stdatomic.h>
#include <limits.h>
#include <assert.h>
#define BUILD_BUG_ON(x) _Static_assert(!(x),"FFI layout mismatch")
#define PAGE_SIZE 4096UL
#define GFP_KERNEL 0
#define U64_MAX UINT64_MAX
#define S64_MAX INT64_MAX
typedef struct { atomic_llong value; } atomic64_t;
#define ATOMIC64_INIT(v) {ATOMIC_VAR_INIT(v)}
static inline s64 atomic64_read(atomic64_t *a){return atomic_load(&a->value);}
static inline s64 atomic64_cmpxchg(atomic64_t *a,s64 old,s64 new_value){long long expected=old;atomic_compare_exchange_strong(&a->value,&expected,new_value);return (s64)expected;}
#define DMA_BIT_MASK(n) ((n)==64?UINT64_MAX:((UINT64_C(1)<<(n))-1))
#define max_t(t,a,b) ((t)(a)>(t)(b)?(t)(a):(t)(b))
#define check_add_overflow(a,b,p) __builtin_add_overflow(a,b,p)
#define is_power_of_2(n) ((n)!=0 && (((n)&((n)-1))==0))
typedef u64 dma_addr_t;
struct mutex {pthread_mutex_t value;};
static inline void mutex_init(struct mutex *m){assert(!pthread_mutex_init(&m->value,0));}
static inline void mutex_lock(struct mutex *m){assert(!pthread_mutex_lock(&m->value));}
static inline void mutex_unlock(struct mutex *m){assert(!pthread_mutex_unlock(&m->value));}
static inline void *kzalloc(size_t n,int flags){(void)flags;return calloc(1,n);}
static inline void kfree(void *p){free(p);}
struct device {u64 *dma_mask,coherent_dma_mask;};
struct nv_rs_pci;
bool nv_rs_pci_get(struct nv_rs_pci *p);
void nv_rs_pci_put(struct nv_rs_pci *p);
struct device *nv_rs_pci_device(struct nv_rs_pci *p);
bool nv_rs_pci_is_removed(struct nv_rs_pci *p);
int nv_rs_pci_dma_acquire(struct nv_rs_pci *p, unsigned bits);
void nv_rs_pci_dma_release(struct nv_rs_pci *p);

void *fixture_pci_create(void);
int fixture_pci_close(void *p);
void fixture_pci_remove(void *p);
bool fixture_pci_is_removed(const struct nv_rs_pci *p);
unsigned fixture_dma_ref_count(const struct nv_rs_pci *p);
void fixture_dma_remove_current_pci(void);
unsigned fixture_dma_alloc_calls(void);
unsigned fixture_dma_acquires(void);
unsigned fixture_dma_releases(void);
void fixture_dma_fail_allocate(bool fail);
extern void fixture_dma_wmb(void);
#define dma_wmb() fixture_dma_wmb()
#endif

/* Model single aligned accesses; protocol ordering is asserted separately. */
#ifndef READ_ONCE
#define READ_ONCE(x) (*(volatile __typeof__(x) *)&(x))
#define WRITE_ONCE(x,v) do { (*(volatile __typeof__(x) *)&(x)) = (v); } while (0)
#endif
