// SPDX-License-Identifier: MIT

//! Driver registry storage and load-time module options.

use core::{alloc::Layout, ffi::c_void, ptr};

#[cfg(nv_rs_registry_host)]
use core::ffi::c_char;
#[cfg(not(nv_rs_registry_host))]
use kernel::ffi::c_char;

#[cfg(not(nv_rs_registry_host))]
#[path = "registry_params.rs"]
pub(crate) mod params;

#[cfg(not(nv_rs_registry_host))]
pub use params::nv_rs_registry_msi_options;

#[cfg(nv_rs_registry_host)]
#[path = "../../tests/registry/host.rs"]
pub(crate) mod host;

#[cfg(not(nv_rs_registry_host))]
mod backend {
    use core::{alloc::Layout, ptr::NonNull};
    use kernel::{
        alloc::{allocator::Kmalloc, flags::GFP_KERNEL, Allocator, NumaNode},
        bindings,
        ffi::c_char,
    };

    pub(super) const EINVAL: i32 = -(bindings::EINVAL as i32);
    pub(super) const ENOMEM: i32 = -(bindings::ENOMEM as i32);
    pub(super) const EWOULDBLOCK: i32 = -(bindings::EWOULDBLOCK as i32);

    pub(super) fn alloc(layout: Layout) -> Option<NonNull<u8>> {
        Kmalloc::alloc(layout, GFP_KERNEL, NumaNode::NO_NODE)
            .ok()
            .map(NonNull::cast)
    }

    pub(super) unsafe fn free(data: *mut u8) {
        unsafe { bindings::kfree(data.cast()) };
    }

    pub(super) unsafe fn duplicate(key: *const c_char) -> *mut u8 {
        unsafe { bindings::kstrdup(key, bindings::GFP_KERNEL) }.cast()
    }

    pub(super) unsafe fn key_matches(left: *const c_char, right: *const c_char) -> bool {
        unsafe { bindings::strcasecmp(left, right) == 0 }
    }

    pub(super) fn options() -> *const c_char {
        super::params::options()
    }

    pub(super) fn process_context() -> bool {
        unsafe { super::nv_rs_clock_store_process_context() }
    }

    unsafe extern "C" {
}
}

use backend::{process_context, EINVAL, ENOMEM, EWOULDBLOCK};
#[cfg(nv_rs_registry_host)]
use host as backend;

fn allocate<T>(value: T) -> Option<*mut T> {
    let storage = backend::alloc(Layout::new::<T>())?.cast::<T>().as_ptr();
    // The allocator supplies aligned, uninitialized storage for this value.
    unsafe { storage.write(value) };
    Some(storage)
}

unsafe fn release<T>(storage: *mut T) {
    // The caller transfers ownership of a live allocation from allocate.
    unsafe {
        ptr::drop_in_place(storage);
        backend::free(storage.cast());
    }
}

const DWORD: u32 = 1;
const BINARY: u32 = 2;
const STRING: u32 = 3;
const INVALID_ARGUMENT: u32 = 0x1f;
const NOT_FOUND: u32 = 0xffff;
const BUFFER_TOO_SMALL: u32 = 0x3a;

struct Buffer(*mut u8);

impl Buffer {
    unsafe fn copy(data: *const c_void, size: usize) -> Option<Self> {
        if size == 0 {
            return Some(Self(ptr::null_mut()));
        }
        let layout = Layout::from_size_align(size, 1).ok()?;
        let dst = backend::alloc(layout)?.as_ptr();
        // The caller guarantees readable input for size bytes.
        unsafe { {
            #[cfg(nv_rs_unified)]
            crate::mem_ops_native::copy_bytes(dst, data.cast(), size);
            #[cfg(not(nv_rs_unified))]
            ptr::copy_nonoverlapping(data.cast(), dst, size);
        } };
        Some(Self(dst))
    }

    unsafe fn duplicate(key: *const c_char) -> Option<Self> {
        let copy = unsafe { backend::duplicate(key) };
        (!copy.is_null()).then_some(Self(copy))
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        unsafe { backend::free(self.0) };
    }
}

struct Entry {
    next: *mut Entry,
    key: Buffer,
    kind: u32,
    size: usize,
    data: Buffer,
}

#[derive(Default)]
struct Registry {
    global: *mut Entry,
    local: *mut Entry,
}

impl Drop for Registry {
    fn drop(&mut self) {
        for mut current in [self.global, self.local] {
            while !current.is_null() {
                // The registry exclusively owns the chain. Reclaim it iteratively.
                let next = unsafe { (*current).next };
                unsafe { release(current) };
                current = next;
            }
        }
    }
}

unsafe fn find(mut entry: *mut Entry, key: *const c_char, kind: u32) -> *mut Entry {
    while !entry.is_null() {
        let node = unsafe { &*entry };
        if node.kind == kind && unsafe { backend::key_matches(node.key.0.cast(), key) } {
            break;
        }
        entry = node.next;
    }
    entry
}

impl Registry {
    unsafe fn lookup(&self, key: *const c_char, kind: u32) -> *const Entry {
        let local = unsafe { find(self.local, key, kind) };
        if local.is_null() {
            unsafe { find(self.global, key, kind) }
        } else {
            local
        }
    }

    unsafe fn store(
        &mut self,
        local: bool,
        key: *const c_char,
        kind: u32,
        input: *const c_void,
        size: usize,
    ) -> i32 {
        let Some(data) = (unsafe { Buffer::copy(input, size) }) else {
            return ENOMEM;
        };
        let list = if local {
            &mut self.local
        } else {
            &mut self.global
        };
        let existing = unsafe { find(*list, key, kind) };
        if !existing.is_null() {
            unsafe {
                (*existing).data = data;
                (*existing).size = size;
            }
            return 0;
        }
        let Some(key) = (unsafe { Buffer::duplicate(key) }) else {
            return ENOMEM;
        };
        let Some(entry) = allocate(Entry {
            next: *list,
            key,
            kind,
            size,
            data,
        }) else {
            return ENOMEM;
        };
        *list = entry;
        0
    }
}

/// Store an entry. Callers serialize registry mutation and close.
/// # Safety
/// Non-null context and C string pointers must be live. Input covers size bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_registry_write(
    context: *mut c_void,
    local: bool,
    key: *const c_char,
    kind: u32,
    data: *const c_void,
    size: usize,
) -> i32 {
    if context.is_null()
        || key.is_null()
        || (size != 0 && data.is_null())
        || !matches!(kind, DWORD | BINARY | STRING)
        || (kind == DWORD && size != 4)
        || (kind == STRING && size > u32::MAX as usize)
    {
        return EINVAL;
    }
    if !process_context() {
        return EWOULDBLOCK;
    }
    unsafe { (&mut *context.cast::<Registry>()).store(local, key, kind, data, size) }
}

/// Read a DWORD with local-first, then binary fallback lookup.
/// # Safety
/// A non-null registry and key must be live. Non-null outputs must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_registry_read(
    context: *const c_void,
    key: *const c_char,
    status: *mut u32,
    value: *mut u32,
) -> i32 {
    if context.is_null() || status.is_null() {
        return EINVAL;
    }
    if !process_context() {
        return EWOULDBLOCK;
    }
    if key.is_null() || value.is_null() {
        unsafe { status.write(INVALID_ARGUMENT) };
        return 0;
    }
    let registry = unsafe { &*context.cast::<Registry>() };
    let mut entry = unsafe { registry.lookup(key, DWORD) };
    if entry.is_null() {
        entry = unsafe { registry.lookup(key, BINARY) };
    }
    if entry.is_null() || unsafe { (*entry).size } < 4 {
        unsafe { status.write(NOT_FOUND) };
    } else {
        unsafe {
            ptr::copy_nonoverlapping((*entry).data.0, value.cast(), 4);
            status.write(0);
        }
    }
    0
}

/// Read raw string bytes, preserving the original short-buffer sentinels.
/// # Safety
/// A non-null registry and key must be live. Non-null outputs must be writable
/// and the buffer must cover at least one byte and the requested extent.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_registry_read_string(
    context: *const c_void,
    key: *const c_char,
    status: *mut u32,
    buffer: *mut c_void,
    bytes: *mut u32,
) -> i32 {
    if context.is_null() || status.is_null() {
        return EINVAL;
    }
    if !process_context() {
        return EWOULDBLOCK;
    }
    if key.is_null() || buffer.is_null() || bytes.is_null() {
        unsafe { status.write(INVALID_ARGUMENT) };
        return 0;
    }
    let available = unsafe { bytes.read() } as usize;
    unsafe {
        bytes.write(0);
        if available != 0 {
            buffer.cast::<u8>().write(0);
        }
    }
    let registry = unsafe { &*context.cast::<Registry>() };
    let entry = unsafe { registry.lookup(key, STRING).as_ref() };
    match entry {
        None => unsafe { status.write(NOT_FOUND) },
        Some(entry) if available < entry.size => unsafe { status.write(BUFFER_TOO_SMALL) },
        Some(entry) => unsafe {
            if entry.size != 0 {
                #[cfg(nv_rs_unified)]
                crate::mem_ops_native::copy_bytes(buffer.cast(), entry.data.0, entry.size);
                #[cfg(not(nv_rs_unified))]
                ptr::copy_nonoverlapping(entry.data.0, buffer.cast(), entry.size);
            }
            bytes.write(entry.size as u32);
            status.write(0);
        },
    }
    0
}

/// Release one registry and its entries.
/// # Safety
/// A non-null pointer must be an exclusively owned registry from open.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_registry_close(context: *mut c_void) -> i32 {
    if context.is_null() {
        return 0;
    }
    if !process_context() {
        return EWOULDBLOCK;
    }
    unsafe { release(context.cast::<Registry>()) };
    0
}

fn digit(byte: u8) -> Option<u32> {
    match byte {
        b'0'..=b'9' => Some(u32::from(byte - b'0')),
        b'a'..=b'f' => Some(u32::from(byte - b'a') + 10),
        b'A'..=b'F' => Some(u32::from(byte - b'A') + 10),
        _ => None,
    }
}

unsafe fn parse_number(mut text: *const u8) -> u32 {
    let mut base = 10;
    let mut value = 0u32;
    unsafe {
        if text.read() == b'0' {
            base = 8;
            if matches!(text.add(1).read(), b'x' | b'X') && digit(text.add(2).read()).is_some() {
                base = 16;
                text = text.add(2);
            }
        }
        while let Some(d) = digit(text.read()).filter(|&d| d < base) {
            // The original keeps numeric prefixes and truncates to NvU32.
            value = value.wrapping_mul(base).wrapping_add(d);
            text = text.add(1);
        }
    }
    value
}

unsafe fn load_options(registry: &mut Registry, options: *const c_char) -> i32 {
    if options.is_null() {
        return 0;
    }
    let Some(text) = (unsafe { Buffer::duplicate(options) }) else {
        return ENOMEM;
    };
    // Normalize the private copy in place, then split on semicolons. Linux
    // isspace covers the five contiguous ASCII whitespace bytes and space.
    let mut read = text.0;
    let mut end = text.0;
    unsafe {
        while read.read() != 0 {
            let byte = read.read();
            if !matches!(byte, b'\t'..=b'\r' | b' ') {
                end.write(byte);
                end = end.add(1);
            }
            read = read.add(1);
        }
        end.write(0);

        let mut token = text.0;
        while token < end {
            let mut next = token;
            let mut equal = ptr::null_mut::<u8>();
            let mut duplicate_equal = false;
            while next < end && next.read() != b';' {
                if next.read() == b'=' {
                    duplicate_equal |= !equal.is_null();
                    equal = next;
                }
                next = next.add(1);
            }
            next.write(0);
            if !duplicate_equal && !equal.is_null() && equal != token && equal.add(1) != next {
                equal.write(0);
                let number = parse_number(equal.add(1));
                let error = registry.store(
                    false,
                    token.cast(),
                    DWORD,
                    (&raw const number).cast(),
                    size_of::<u32>(),
                );
                if error != 0 {
                    return error;
                }
            }
            if next == end {
                break;
            }
            token = next.add(1);
        }
    }
    0
}

/// Create a registry initialized from the module's global options.
/// # Safety
/// A non-null output pointer must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_registry_open(out: *mut *mut c_void) -> i32 {
    if out.is_null() {
        return EINVAL;
    }
    unsafe { out.write(ptr::null_mut()) };
    if !process_context() {
        return EWOULDBLOCK;
    }
    let Some(registry) = allocate(Registry::default()) else {
        return ENOMEM;
    };
    let error = unsafe { load_options(&mut *registry, backend::options()) };
    if error != 0 {
        unsafe { release(registry) };
        return error;
    }
    unsafe { out.write(registry.cast()) };
    0
}

// Direct same-crate calls to native Rust modules.
#[cfg(nv_rs_unified)]
use crate::clock_store_native::nv_rs_clock_store_process_context;

// Standalone FFI declarations for individually compiled oracle and guest modules.
#[cfg(not(nv_rs_unified))]
unsafe extern "C" {
    fn nv_rs_clock_store_process_context() -> bool;
}
