// SPDX-License-Identifier: MIT

//! RMAPI ioctl transport, typed dispatch and userspace copies.

use core::{
    ffi::c_void,
    mem::{self, MaybeUninit},
    ptr,
};
use kernel::{bindings as b, task::Task};

const ENOTTY: i32 = -(b::ENOTTY as i32);
const EINVAL: i32 = -(b::EINVAL as i32);
const EFAULT: i32 = -(b::EFAULT as i32);
const ENOMEM: i32 = -(b::ENOMEM as i32);
const ERESTARTSYS: i32 = -(b::ERESTARTSYS as i32);

const CONTROL: u32 = 0x2a;
const ALLOC: u32 = 0x2b;
const REGISTER_FD: u32 = 0xc9;
const ALLOC_OS_EVENT: u32 = 0xce;
const FREE_OS_EVENT: u32 = 0xcf;
const GET_EVENT: u32 = 0x52;
const QUERY_INTR: u32 = 0xd5;
const SET_NUMA: u32 = 0xd8;
const EXPORT_DMABUF: u32 = 0xd9;
const XFER: u32 = 211;
const MAX_GPUS: usize = 32;

#[repr(C)]
struct Request {
    command: u32,
    size: u32,
    pointer: u64,
}

#[repr(C)]
struct Write {
    address: u64,
    data: *const u8,
    length: usize,
    inline_data: [u8; 64],
    use_inline: bool,
}

// Initial immutable fields and the control-file reference in nv_rs_rmapi_file.
#[repr(C)]
struct FileContext {
    owner: u64,
    gpu: i32,
    generation: u32,
    control: *mut b::file,
}

#[allow(improper_ctypes)]
unsafe extern "C" {
    static mut nv_rs_rmapi_lock: b::mutex;
    static mut nv_rs_rmapi_state: *mut c_void;
    static nv_rs_rmapi_gpu_operations: b::file_operations;
    fn nv_rs_gpu_slot_is_live_gen(minor: u32, generation: u32) -> bool;
    fn nv_rs_rmapi_register(file: *mut b::file, top: *const u8, len: usize) -> i32;
    fn nv_rs_rmapi_query_device_intr(file: *mut b::file, top: *mut u8, len: usize) -> i32;
    fn nv_rs_rmapi_set_numa_status(file: *mut b::file, top: *const u8, len: usize) -> i32;
    fn nv_rs_rmapi_export_dmabuf(file: *mut b::file, top: *mut u8, len: usize) -> i32;
    fn nv_rs_rmapi_get_event(file: *mut b::file, top: *mut u8) -> i32;
    fn nv_rs_rmapi_ioctl_trace(command: u32, top: *const u8, len: usize, result: i32);
    fn nv_rs_rmapi_profile_unprivileged() -> bool;
    fn nv_rs_gpu_nice_apply_params_locked(drain: bool);
    fn nv_rs_gpu_nice_schedule_if_active(has_tracked: bool);
    fn nv_rs_gpu_nice_has_tracked(node: *mut c_void) -> bool;
    #[cfg(not(nv_rs_rmapi_edu))]
    fn nv_rs_gpu_dispatch_pending_kcbs();
    fn nv_rs_rmapi_prepare(
        node: *mut c_void,
        owner: u64,
        admin: bool,
        control: bool,
        gpu_access: u32,
        command: u32,
        top: *mut u8,
        len: usize,
        address: *mut u64,
        length: *mut usize,
        result: *mut i32,
    ) -> i32;
    fn nv_rs_rmapi_nested_plan(
        top: *const u8,
        top_len: usize,
        params: *const u8,
        params_len: usize,
        input: *mut u64,
        output: *mut u64,
        length: *mut usize,
    ) -> i32;
    fn nv_rs_rmapi_execute(
        node: *mut c_void,
        owner: u64,
        file_owner: u64,
        admin: bool,
        control: bool,
        gpu_access: u32,
        command: u32,
        top: *mut u8,
        top_len: usize,
        params: *mut u8,
        params_len: usize,
        nested: *mut u8,
        nested_len: usize,
        writes: *mut Write,
        write_count: *mut u32,
    ) -> i32;
    fn nv_rs_rmapi_copy_fault(command: u32, top: *mut u8, len: usize, output: bool) -> i32;
}

struct NodeLock;

impl NodeLock {
    fn lock() -> Result<Self, i32> {
        if unsafe { b::mutex_lock_interruptible(&raw mut nv_rs_rmapi_lock) } != 0 {
            return Err(ERESTARTSYS);
        }
        Ok(Self)
    }

    fn state(&self) -> *mut c_void {
        unsafe { ptr::read(&raw const nv_rs_rmapi_state) }
    }
}

impl Drop for NodeLock {
    fn drop(&mut self) {
        unsafe { b::mutex_unlock(&raw mut nv_rs_rmapi_lock) };
    }
}

fn user(address: u64) -> *mut c_void {
    ptr::without_provenance_mut(address as usize)
}

fn request(command: u32, argument: usize) -> Result<Request, i32> {
    if (command >> b::_IOC_TYPESHIFT) & b::_IOC_TYPEMASK != u32::from(b'F') {
        return Err(ENOTTY);
    }
    if (command >> b::_IOC_DIRSHIFT) & b::_IOC_DIRMASK != b::_IOC_READ | b::_IOC_WRITE {
        return Err(EINVAL);
    }
    let mut req = Request {
        command: (command >> b::_IOC_NRSHIFT) & b::_IOC_NRMASK,
        size: (command >> b::_IOC_SIZESHIFT) & b::_IOC_SIZEMASK,
        pointer: argument as u64,
    };
    if req.command == XFER {
        if req.size as usize != mem::size_of::<Request>() {
            return Err(EINVAL);
        }
        let mut copied = MaybeUninit::<Request>::uninit();
        if unsafe {
            b::copy_from_user(
                copied.as_mut_ptr().cast(),
                user(req.pointer),
                mem::size_of::<Request>(),
            )
        } != 0
        {
            return Err(EFAULT);
        }
        req = unsafe { copied.assume_init() };
        if req.command == XFER || req.command > u8::MAX.into() {
            return Err(EINVAL);
        }
    }
    if req.size > 16 * 1024 {
        return Err(EINVAL);
    }
    Ok(req)
}

struct Buffer {
    data: *mut u8,
    len: usize,
}

impl Buffer {
    const fn empty() -> Self {
        Self {
            data: ptr::null_mut(),
            len: 0,
        }
    }

    fn read(address: u64, len: usize, may_vmalloc: bool) -> Result<Self, i32> {
        let data = unsafe {
            if may_vmalloc {
                b::__kvmalloc_node_noprof(len, ptr::null_mut(), 1, b::GFP_KERNEL, b::NUMA_NO_NODE)
            } else {
                b::__kmalloc_noprof(len.max(1), b::GFP_KERNEL)
            }
        };
        if data.is_null() {
            return Err(ENOMEM);
        }
        let owned = Self {
            data: data.cast(),
            len,
        };
        if unsafe { b::copy_from_user(data, user(address), len) } != 0 {
            return Err(EFAULT);
        }
        Ok(owned)
    }

    fn write(&self, address: u64) -> bool {
        unsafe { b::copy_to_user(user(address), self.data.cast(), self.len) == 0 }
    }

    fn word(&self, offset: usize) -> u32 {
        // Callers check the command-specific minimum length before reading.
        unsafe { self.data.add(offset).cast::<u32>().read_unaligned() }
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        unsafe { b::kvfree(self.data.cast()) };
    }
}

#[derive(Default)]
struct Access {
    seen: u32,
    generation: [u32; MAX_GPUS],
}

unsafe extern "C" fn match_gpu(data: *const c_void, file: *mut b::file, _fd: u32) -> i32 {
    unsafe {
        if (*file).f_op != &raw const nv_rs_rmapi_gpu_operations {
            return 0;
        }
        let context = (*file).private_data.cast::<FileContext>();
        // misc_open initially stores the miscdevice in private_data. Read only
        // the identifying word until the per-file context is installed.
        if context.is_null() || (*context).owner != context.addr() as u64 {
            return 0;
        }
        let minor = (*context).gpu as usize;
        if minor >= MAX_GPUS {
            return 0;
        }
        let bit = 1u32 << minor;
        let access = data.cast_mut().cast::<Access>();
        if (*access).seen & bit == 0 {
            (*access).seen |= bit;
            (*access).generation[minor] = (*context).generation;
        }
        0
    }
}

impl Access {
    fn collect(command: u32, top: &Buffer) -> Self {
        let mut access = Self::default();
        // Only NV01_DEVICE_0 allocation consults the process's GPU fds.
        if command == ALLOC && top.len >= 16 && top.word(12) == 0x80 {
            unsafe {
                b::iterate_fd(
                    (*Task::current_raw()).files,
                    0,
                    Some(match_gpu),
                    (&raw mut access).cast(),
                );
            }
        }
        access
    }

    fn live_mask(&self, _lock: &NodeLock) -> u32 {
        let mut mask = 0;
        for (minor, generation) in self.generation.iter().enumerate() {
            let bit = 1u32 << minor;
            if self.seen & bit != 0
                && unsafe { nv_rs_gpu_slot_is_live_gen(minor as u32, *generation) }
            {
                mask |= bit;
            }
        }
        mask
    }
}

fn profiling_request(command: u32, top: &Buffer) -> bool {
    fn profiling_class(class: u32) -> bool {
        matches!(class, 0xb0cc | 0xb1cc | 0xb2cc)
    }
    match command {
        CONTROL if top.len >= 12 => {
            let ctrl = top.word(8);
            matches!(ctrl >> 8, 0x208020 | 0x208030) || profiling_class(ctrl >> 16)
        }
        ALLOC if top.len >= 16 => profiling_class(top.word(12)),
        _ => false,
    }
}

unsafe fn direct(file: *mut b::file, req: &Request, top: &Buffer) -> Option<Result<i32, i32>> {
    let result = unsafe {
        match req.command {
            REGISTER_FD => nv_rs_rmapi_register(file, top.data, top.len),
            QUERY_INTR => nv_rs_rmapi_query_device_intr(file, top.data, top.len),
            SET_NUMA => nv_rs_rmapi_set_numa_status(file, top.data, top.len),
            EXPORT_DMABUF => nv_rs_rmapi_export_dmabuf(file, top.data, top.len),
            GET_EVENT if top.len == 16 => nv_rs_rmapi_get_event(file, top.data),
            GET_EVENT => return Some(Err(EINVAL)),
            _ => return None,
        }
    };
    Some(Ok(result))
}

fn transport(file: *mut b::file, req: &Request, top: &Buffer) -> Result<i32, i32> {
    unsafe {
        if let Some(result) = direct(file, req, top) {
            return result;
        }
        let context = (*file).private_data.cast::<FileContext>();
        let mut admin = b::capable(b::CAP_SYS_ADMIN as i32);
        let file_owner = (*context).owner;
        let mut owner = file_owner;
        let control = (*context).gpu < 0;
        let access = Access::collect(req.command, top);
        let (mut address, mut length, mut result) = (0, 0, 0);
        let step = {
            let lock = NodeLock::lock()?;
            let registered = (*context).control;
            if !registered.is_null() && !matches!(req.command, ALLOC_OS_EVENT | FREE_OS_EVENT) {
                owner = (*(*registered).private_data.cast::<FileContext>()).owner;
            }
            nv_rs_rmapi_prepare(
                lock.state(),
                owner,
                admin,
                control,
                access.live_mask(&lock),
                req.command,
                top.data,
                top.len,
                &mut address,
                &mut length,
                &mut result,
            )
        };
        if step < 0 {
            return Err(step);
        }
        if step == 1 {
            return Ok(result);
        }

        let mut params = Buffer::empty();
        let mut nested = Buffer::empty();
        let mut nested_out = 0;
        if length != 0 {
            match Buffer::read(address, length, true) {
                Ok(buffer) => params = buffer,
                Err(EFAULT) => {
                    return Ok(nv_rs_rmapi_copy_fault(
                        req.command,
                        top.data,
                        top.len,
                        false,
                    ))
                }
                Err(err) => return Err(err),
            }
            let (mut input, mut count) = (0, 0);
            if nv_rs_rmapi_nested_plan(
                top.data,
                top.len,
                params.data,
                params.len,
                &mut input,
                &mut nested_out,
                &mut count,
            ) == 1
                && count != 0
            {
                match Buffer::read(input, count, true) {
                    Ok(buffer) => nested = buffer,
                    Err(EFAULT) => {
                        return Ok(nv_rs_rmapi_copy_fault(
                            req.command,
                            top.data,
                            top.len,
                            false,
                        ))
                    }
                    Err(err) => return Err(err),
                }
            }
        }

        let mut writes: [Write; 3] = mem::zeroed();
        let mut write_count = 0;
        let scheduling = matches!(req.command, CONTROL | ALLOC);
        let has_nice_tsgs = {
            let lock = NodeLock::lock()?;
            if !admin && nv_rs_rmapi_profile_unprivileged() && profiling_request(req.command, top) {
                admin = true;
            }
            if scheduling {
                nv_rs_gpu_nice_apply_params_locked(false);
            }
            result = nv_rs_rmapi_execute(
                lock.state(),
                owner,
                file_owner,
                admin,
                control,
                access.live_mask(&lock),
                req.command,
                top.data,
                top.len,
                params.data,
                params.len,
                nested.data,
                nested.len,
                writes.as_mut_ptr(),
                &mut write_count,
            );
            scheduling && nv_rs_gpu_nice_has_tracked(lock.state())
        };
        #[cfg(not(nv_rs_rmapi_edu))]
        nv_rs_gpu_dispatch_pending_kcbs();
        nv_rs_gpu_nice_schedule_if_active(has_nice_tsgs);
        nv_rs_rmapi_ioctl_trace(req.command, top.data, top.len, result);

        let copy_fault = || {
            nv_rs_rmapi_copy_fault(req.command, top.data, top.len, true);
        };
        // The Rust core owns this bounded write array and the source storage.
        for write in writes.iter().take(write_count as usize) {
            let data = if write.use_inline {
                write.inline_data.as_ptr()
            } else {
                write.data
            };
            if b::copy_to_user(user(write.address), data.cast(), write.length) != 0 {
                copy_fault();
                break;
            }
        }
        if nested.len != 0 && !nested.write(nested_out) {
            copy_fault();
        }
        if params.len != 0 && !params.write(address) {
            copy_fault();
        }
        Ok(result)
    }
}

#[no_mangle]
unsafe extern "C" fn nv_rs_rmapi_ioctl(file: *mut b::file, command: u32, argument: usize) -> isize {
    let result = (|| {
        let req = request(command, argument)?;
        let top = Buffer::read(req.pointer, req.size as usize, false)?;
        let status = transport(file, &req, &top)?;
        // Stock copies the top-level block back following dispatch even when
        // the operation returns an error. Transport failures skip this copy.
        if !top.write(req.pointer) {
            return Err(EFAULT);
        }
        Ok(status)
    })();
    result.unwrap_or_else(|error| error) as isize
}

#[cfg(CONFIG_COMPAT)]
#[no_mangle]
unsafe extern "C" fn nv_rs_rmapi_compat_ioctl(
    file: *mut b::file,
    command: u32,
    arg: usize,
) -> isize {
    #[cfg(target_arch = "s390x")]
    let arg = arg & 0x7fff_ffff;
    unsafe { nv_rs_rmapi_ioctl(file, command, arg as u32 as usize) }
}
