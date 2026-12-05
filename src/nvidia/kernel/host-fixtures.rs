// SPDX-License-Identifier: MIT

//! Copied-buffer RMAPI fixtures. All simulated user buffers live in this process.

#[path = "../../../kernel-open/nvidia/ioctl_envelope.rs"]
mod ioctl_envelope;

use ioctl_envelope::Request;
use nv_rs_kernel::{
    nv_rs_device_init, nv_rs_device_size, nv_rs_file_close, nv_rs_file_open, nv_rs_file_size,
    nv_rs_ioctl, nv_rs_nested_copy_error, nv_rs_nested_plan, nv_rs_rm_ioctl, nv_rs_rm_preflight,
    nv_rs_state_align,
};
use std::{
    alloc::{alloc_zeroed, dealloc, handle_alloc_error, Layout},
    cell::RefCell,
    ffi::c_void,
    marker::PhantomData,
    ptr::{self, NonNull},
    sync::{Mutex, MutexGuard},
};

const F: usize = 0;
const G: usize = 1;
const VERSION: u32 = 210;
const XFER: u32 = 211;
const CONTROL: u32 = 42;
const ALLOC: u32 = 43;
const FREE: u32 = 41;
const EVENT_ALLOC: u32 = 206;
const EVENT_FREE: u32 = 207;

static VERSION_MUTEX: Mutex<()> = Mutex::new(());
thread_local! {
    static VERSION_GUARD: RefCell<Option<MutexGuard<'static, ()>>> = const { RefCell::new(None) };
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_version_lock() {
    VERSION_GUARD.with_borrow_mut(|guard| {
        assert!(guard.is_none());
        *guard = Some(VERSION_MUTEX.lock().unwrap());
    });
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_version_unlock() {
    VERSION_GUARD.with_borrow_mut(|guard| assert!(guard.take().is_some()));
}

struct Storage {
    ptr: NonNull<u8>,
    layout: Layout,
}

impl Storage {
    fn new(size: usize) -> Self {
        let layout = Layout::from_size_align(size, nv_rs_state_align()).unwrap();
        let pointer = unsafe { alloc_zeroed(layout) };
        let ptr = NonNull::new(pointer).unwrap_or_else(|| handle_alloc_error(layout));
        Self { ptr, layout }
    }

    fn ptr(&self) -> *mut c_void {
        self.ptr.as_ptr().cast()
    }
}

impl Drop for Storage {
    fn drop(&mut self) {
        unsafe { dealloc(self.ptr.as_ptr(), self.layout) };
    }
}

struct Region<'a> {
    base: *mut u8,
    len: usize,
    writable: bool,
    _bytes: PhantomData<&'a mut [u8]>,
}

impl<'a> Region<'a> {
    fn new(data: &'a mut [u8]) -> Self {
        Self {
            base: data.as_mut_ptr(),
            len: data.len(),
            writable: true,
            _bytes: PhantomData,
        }
    }

    fn read_only(data: &'a mut [u8]) -> Self {
        let mut region = Self::new(data);
        region.writable = false;
        region
    }

    fn addr(&self) -> u64 {
        self.base.addr() as u64
    }
}

#[derive(Default, Debug, PartialEq, Eq)]
struct Copies {
    reads: usize,
    writes: usize,
}

impl Copies {
    fn copy(
        &mut self,
        kernel: &mut [u8],
        address: u64,
        regions: &[Region<'_>],
        output: bool,
    ) -> bool {
        for region in regions {
            let Some(offset) = address
                .checked_sub(region.addr())
                .and_then(|n| usize::try_from(n).ok())
            else {
                continue;
            };
            if !region
                .len
                .checked_sub(offset)
                .is_some_and(|left| left >= kernel.len())
            {
                continue;
            }
            if output && !region.writable {
                return false;
            }
            let user = unsafe { region.base.add(offset) };
            if output {
                unsafe { ptr::copy_nonoverlapping(kernel.as_ptr(), user, kernel.len()) };
                self.writes += 1;
            } else {
                unsafe { ptr::copy_nonoverlapping(user, kernel.as_mut_ptr(), kernel.len()) };
                self.reads += 1;
            }
            return true;
        }
        false
    }
}

struct Fixture {
    device: Storage,
    files: [Storage; 2],
    copies: Copies,
}

impl Fixture {
    fn new() -> Self {
        let device = Storage::new(nv_rs_device_size());
        assert_eq!(unsafe { nv_rs_device_init(device.ptr().cast()) }, 0);
        let files = std::array::from_fn(|_| {
            let file = Storage::new(nv_rs_file_size());
            assert_eq!(
                unsafe { nv_rs_file_open(device.ptr().cast(), file.ptr().cast()) },
                0
            );
            file
        });
        Self {
            device,
            files,
            copies: Copies::default(),
        }
    }

    fn reopen(&mut self, file: usize) {
        let d = self.device.ptr();
        let f = self.files[file].ptr();
        assert_eq!(unsafe { nv_rs_file_close(d.cast(), f.cast()) }, 0);
        assert_eq!(unsafe { nv_rs_file_open(d.cast(), f.cast()) }, 0);
    }

    fn raw_call(&mut self, file: usize, ioctl: u32, regions: &[Region<'_>]) -> i32 {
        self.copies = Copies::default();
        let req = match Request::decode(ioctl, regions[0].addr(), |address, header| {
            self.copies.copy(header, address, regions, false)
        }) {
            Ok(req) => req,
            Err(error) => return error,
        };
        let mut outer = vec![0; req.size as usize];
        if !self.copies.copy(&mut outer, req.pointer, regions, false) {
            return -14;
        }

        let d = self.device.ptr();
        let f = self.files[file].ptr();
        let data = outer.as_mut_ptr();
        let size = outer.len();
        let command = req.command;
        let mut nested = Vec::new();
        let mut address = 0;
        let mut result;
        unsafe {
            if (FREE..=ALLOC).contains(&command) {
                let fixup = |output| nv_rs_nested_copy_error(command, data, size, output);
                match nv_rs_rm_preflight(d.cast(), f.cast(), command, data, size) {
                    early if early < 0 => return early,
                    1 => result = 0,
                    _ => {
                        let mut requested = 0;
                        match nv_rs_nested_plan(command, data, size, &mut address, &mut requested) {
                            -75 => result = fixup(false),
                            0 if requested > 1024 * 1024 => return -12,
                            0 => {
                                nested.resize(requested, 0);
                                if requested != 0
                                    && !self.copies.copy(&mut nested, address, regions, false)
                                {
                                    result = fixup(false);
                                    nested.clear();
                                } else {
                                    result = nv_rs_rm_ioctl(
                                        d.cast(),
                                        f.cast(),
                                        command,
                                        data,
                                        size,
                                        nested.as_mut_ptr(),
                                        nested.len(),
                                    );
                                }
                            }
                            error => return error,
                        }
                    }
                }
                if !nested.is_empty() && !self.copies.copy(&mut nested, address, regions, true) {
                    result = fixup(true);
                }
            } else {
                result = nv_rs_ioctl(d.cast(), f.cast(), command, data, size);
            }
        }
        if !self.copies.copy(&mut outer, req.pointer, regions, true) {
            return -14;
        }
        result
    }

    fn call(&mut self, file: usize, command: u32, data: &mut [u8]) -> i32 {
        self.raw_call(file, ioc(command, data.len()), &[Region::new(data)])
    }

    fn nested(&mut self, file: usize, command: u32, data: &mut [u8], other: Region<'_>) -> i32 {
        self.raw_call(file, ioc(command, data.len()), &[Region::new(data), other])
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        for file in &self.files {
            assert_eq!(
                unsafe { nv_rs_file_close(self.device.ptr().cast(), file.ptr().cast()) },
                0
            );
        }
    }
}

fn ioc(number: u32, size: usize) -> u32 {
    (3 << 30) | ((size as u32) << 16) | (u32::from(b'F') << 8) | number
}

fn get32(data: &[u8], offset: usize) -> u32 {
    u32::from_ne_bytes(data[offset..offset + 4].try_into().unwrap())
}

fn put32(data: &mut [u8], offset: usize, value: u32) {
    data[offset..offset + 4].copy_from_slice(&value.to_ne_bytes());
}

fn put64(data: &mut [u8], offset: usize, value: u64) {
    data[offset..offset + 8].copy_from_slice(&value.to_ne_bytes());
}

fn claim_version(data: &mut [u8; 72], cmd: u32, name: &[u8]) {
    put32(data, 0, cmd);
    data[8..8 + name.len()].copy_from_slice(name);
    data[8 + name.len()] = 0;
}

fn expect_version(data: &[u8; 72], name: &[u8], tail: u8) {
    assert_eq!(get32(data, 4), 1);
    assert_eq!(data[8..8 + name.len()], *name);
    assert_eq!(data[8 + name.len()], 0);
    assert_eq!(data[71], tail);
}

fn version_and_envelopes(h: &mut Fixture) -> usize {
    let mut v = [0; 72];
    put32(&mut v, 0, b'2'.into());
    v[8..].fill(0x5a);
    assert_eq!(h.call(F, VERSION, &mut v), 0);
    expect_version(&v, b"580.178.04", 0x5a);
    put32(&mut v, 0, 0);
    assert_eq!(h.call(F, VERSION, &mut v), 0);
    claim_version(&mut v, b'1'.into(), b"580.999.99");
    assert_eq!(h.call(F, VERSION, &mut v), 0);
    put32(&mut v, 0, 0);
    v[8..].fill(b'X');
    assert_eq!(h.call(F, VERSION, &mut v), -22);
    expect_version(&v, b"580.999.99", 0);

    let mut second = [0; 72];
    put32(&mut second, 0, b'2'.into());
    second[8..].fill(0x5a);
    assert_eq!(h.call(G, VERSION, &mut second), 0);
    expect_version(&second, b"580.178.04", 0x5a);
    claim_version(&mut second, 0, b"620.73.04");
    assert_eq!(h.call(G, VERSION, &mut second), 0);
    put32(&mut second, 0, b'2'.into());
    second[8..].fill(0);
    assert_eq!(h.call(G, VERSION, &mut second), 0);
    expect_version(&second, b"620.73.04", 0);
    h.reopen(G);
    put32(&mut second, 0, b'2'.into());
    second[8..].fill(0);
    assert_eq!(h.call(G, VERSION, &mut second), 0);
    expect_version(&second, b"580.178.04", 0);

    claim_version(&mut v, 0, b"580.178.04");
    assert_eq!(h.call(F, VERSION, &mut v), 0);
    claim_version(&mut v, 99, b"580.178.04");
    assert_eq!(h.call(F, VERSION, &mut v), 0);
    let saved = v;
    assert_eq!(h.raw_call(F, ioc(VERSION, 71), &[Region::new(&mut v)]), -22);
    assert_eq!(v, saved);
    assert_eq!(
        h.raw_call(F, ioc(VERSION, 72), &[Region::new(&mut v[..71])]),
        -14
    );
    assert_eq!(h.copies.reads, 0);
    assert_eq!(
        h.raw_call(F, ioc(VERSION, 72), &[Region::read_only(&mut v)]),
        -14
    );
    assert_eq!(
        h.copies,
        Copies {
            reads: 1,
            writes: 0
        }
    );
    let wrong_type = (ioc(VERSION, 72) & !(0xff << 8)) | (u32::from(b'X') << 8);
    assert_eq!(h.raw_call(F, wrong_type, &[Region::new(&mut v)]), -25);
    assert_eq!(h.copies.reads, 0);
    assert_eq!(
        h.raw_call(F, ioc(VERSION, 72) ^ (2 << 30), &[Region::new(&mut v)]),
        -22
    );
    assert_eq!(h.copies.reads, 0);

    let mut header = [0; 16];
    put32(&mut header, 0, VERSION);
    put32(&mut header, 4, 72);
    put64(&mut header, 8, v.as_ptr().addr() as u64);
    assert_eq!(h.nested(F, XFER, &mut header, Region::new(&mut v)), 0);
    assert_eq!(
        h.copies,
        Copies {
            reads: 2,
            writes: 1
        }
    );
    put32(&mut header, 4, 16_385);
    assert_eq!(h.nested(F, XFER, &mut header, Region::new(&mut v)), -22);
    assert_eq!(h.copies.reads, 1);
    put32(&mut header, 0, XFER);
    put32(&mut header, 4, 72);
    assert_eq!(h.nested(F, XFER, &mut header, Region::new(&mut v)), -22);
    assert_eq!(h.copies.reads, 1);
    assert_eq!(
        h.raw_call(F, ioc(XFER, 15), &[Region::new(&mut header)]),
        -22
    );
    assert_eq!(h.copies.reads, 0);
    put32(&mut header, 0, VERSION);
    put64(&mut header, 8, u64::MAX);
    assert_eq!(h.call(F, XFER, &mut header), -14);
    assert_eq!(h.copies.reads, 1);
    16
}

fn events_and_copy_faults(h: &mut Fixture) -> usize {
    let mut event = [0; 16];
    event[0] = 7;
    event[8] = 9;
    assert_eq!(h.call(F, EVENT_ALLOC, &mut event), 0);
    assert_eq!(get32(&event, 12), 0);
    assert_eq!(h.call(G, EVENT_ALLOC, &mut event), 0);
    assert_eq!(get32(&event, 12), 0x1a);
    assert_eq!(h.call(G, EVENT_FREE, &mut event), 0);
    assert_eq!(get32(&event, 12), 0);
    assert_eq!(h.call(G, EVENT_FREE, &mut event), 0);
    assert_eq!(get32(&event, 12), 0x28);
    assert_eq!(h.call(F, EVENT_ALLOC, &mut event), 0);
    assert_eq!(get32(&event, 12), 0);
    h.reopen(F);
    assert_eq!(h.call(F, EVENT_FREE, &mut event), 0);
    assert_eq!(get32(&event, 12), 0x28);

    let mut control = [0; 32];
    put32(&mut control, 8, 0xde000001);
    control[16..28].fill(0xff);
    control[12] = 1;
    assert_eq!(h.call(F, CONTROL, &mut control), 0);
    assert_eq!((get32(&control, 28), h.copies.reads), (0x56, 1));
    assert_eq!(h.call(F, 99, &mut control), -25);

    let scratch_root = allocate_root(h, F);
    let mut nested = [1, 2, 3, 4, 5, 6, 7, 8];
    control.fill(0);
    put32(&mut control, 0, scratch_root);
    put32(&mut control, 4, scratch_root);
    put32(&mut control, 8, 0xde000001);
    let pointer = nested.as_ptr().addr() as u64;
    put64(&mut control, 16, pointer);
    put32(&mut control, 24, 8);
    assert_eq!(
        h.nested(F, CONTROL, &mut control, Region::new(&mut nested)),
        0
    );
    assert_eq!(get32(&control, 28), 0x56);
    assert_eq!(
        h.copies,
        Copies {
            reads: 2,
            writes: 2
        }
    );
    assert_eq!(nested[0], 1);
    assert_eq!(
        h.nested(F, CONTROL, &mut control, Region::new(&mut nested[..7])),
        0
    );
    assert_eq!((get32(&control, 28), h.copies.reads), (0x1e, 1));
    assert_eq!(
        h.nested(F, CONTROL, &mut control, Region::read_only(&mut nested)),
        0
    );
    assert_eq!(get32(&control, 28), 0x56);
    put64(&mut control, 16, u64::MAX);
    assert_eq!(h.call(F, CONTROL, &mut control), 0);
    assert_eq!((get32(&control, 28), h.copies.reads), (0x1e, 1));
    put64(&mut control, 16, 0);
    assert_eq!(h.call(F, CONTROL, &mut control), 0);
    assert_eq!((get32(&control, 28), h.copies.reads), (0x1f, 1));
    put64(&mut control, 16, pointer);
    put32(&mut control, 24, 1024 * 1024 + 1);
    assert_eq!(h.call(F, CONTROL, &mut control), -12);
    assert_eq!(h.copies.reads, 1);

    let mut allocation = [0; 48];
    put32(&mut allocation, 12, 0xc3b5);
    put64(&mut allocation, 16, pointer);
    allocation[44] = 0xa5;
    assert_eq!(
        h.nested(F, ALLOC, &mut allocation, Region::new(&mut nested)),
        0
    );
    assert_eq!(
        (get32(&allocation, 40), allocation[44], h.copies.reads),
        (0x23, 0xa5, 2)
    );
    for (class, status) in [(0xc3b5, 0x23), (0xc36f, 0x1f)] {
        allocation.fill(0);
        put32(&mut allocation, 12, class);
        assert_eq!(h.call(F, ALLOC, &mut allocation), 0);
        assert_eq!((get32(&allocation, 40), h.copies.reads), (status, 1));
    }
    14
}

fn allocate_root(h: &mut Fixture, file: usize) -> u32 {
    let mut allocation = [0; 48];
    assert_eq!(h.call(file, ALLOC, &mut allocation), 0);
    assert_eq!(get32(&allocation, 40), 0);
    let handle = get32(&allocation, 8);
    assert_ne!(handle, 0);
    handle
}

fn root_and_legacy_requests(h: &mut Fixture) -> usize {
    let mut release = [0; 16];
    assert_eq!(h.call(F, FREE, &mut release), 0);
    assert_eq!(get32(&release, 12), 0x33);

    let mut root_request = [0; 48];
    assert_eq!(h.call(F, ALLOC, &mut root_request), 0);
    assert_eq!(
        (get32(&root_request, 40), get32(&root_request, 12)),
        (0, 0x41)
    );
    let root = get32(&root_request, 8);
    assert_ne!(root, 0);
    let mut control = [0; 32];
    put32(&mut control, 0, root);
    put32(&mut control, 4, root);
    put32(&mut control, 8, 0xde000001);
    assert_eq!(h.call(F, CONTROL, &mut control), 0);
    assert_eq!(get32(&control, 28), 0x56);
    assert_eq!(h.call(G, CONTROL, &mut control), 0);
    assert_eq!(get32(&control, 28), 0x23);

    let mut event = [0; 16];
    put32(&mut event, 0, root);
    event[8] = 44;
    assert_eq!(h.call(F, EVENT_ALLOC, &mut event), 0);
    assert_eq!(get32(&event, 12), 0);
    put32(&mut release, 0, root);
    put32(&mut release, 4, 0xfeedface);
    put32(&mut release, 8, root);
    assert_eq!(h.call(F, FREE, &mut release), 0);
    assert_eq!(get32(&release, 12), 0);
    assert_eq!(h.call(F, EVENT_FREE, &mut event), 0);
    assert_eq!(get32(&event, 12), 0x28);
    assert_eq!(h.call(F, FREE, &mut release), 0);
    assert_eq!(get32(&release, 12), 0x33);

    let root = allocate_root(h, F);
    h.reopen(F);
    put32(&mut control, 0, root);
    put32(&mut control, 4, root);
    assert_eq!(h.call(F, CONTROL, &mut control), 0);
    assert_eq!(get32(&control, 28), 0x23);

    for command in [0, 0x20800000, 0x4000] {
        for variant in 0..4 {
            control.fill(0);
            put32(&mut control, 0, 0xdeadbeef);
            put32(&mut control, 4, 0xdeadbeef);
            put32(&mut control, 8, command);
            put32(&mut control, 12, u32::from(variant == 3));
            put64(&mut control, 16, if variant >= 2 { u64::MAX } else { 0 });
            put32(&mut control, 24, if variant == 0 { 0 } else { 4 });
            control[28..].fill(0xa5);
            let mut expected = control;
            expected[28..].fill(0);
            assert_eq!(h.call(F, CONTROL, &mut control), 0);
            assert_eq!(control, expected);
            assert_eq!(
                h.copies,
                Copies {
                    reads: 1,
                    writes: 1
                }
            );
        }
    }

    let mut legacy = [0; 32];
    assert_eq!(h.call(F, ALLOC, &mut legacy), 0);
    let root = get32(&legacy, 8);
    assert_ne!(root, 0);
    assert_eq!((get32(&legacy, 28), get32(&legacy, 12)), (0, 0x41));

    release.fill(0);
    put32(&mut release, 0, root);
    put32(&mut release, 8, root);
    assert_eq!(h.call(F, FREE, &mut release), 0);
    assert_eq!(get32(&release, 12), 0);
    let mut nested = [1, 2, 3, 4, 5, 6, 7, 8];
    legacy.fill(0);
    put32(&mut legacy, 12, 0xc3b5);
    put64(&mut legacy, 16, nested.as_ptr().addr() as u64);
    assert_eq!(h.nested(F, ALLOC, &mut legacy, Region::new(&mut nested)), 0);
    assert_eq!((get32(&legacy, 28), h.copies.reads), (0x23, 2));
    assert_eq!(h.call(F, ALLOC, &mut legacy[..31]), -22);
    assert_eq!(h.copies.reads, 1);
    25
}

fn queries_and_explicit_ids(h: &mut Fixture) -> usize {
    let root = allocate_root(h, F);
    let mut query = [0xa5; 16];
    put32(&mut query, 0, root);
    put32(&mut query, 4, 2);
    let mut control = [0; 32];
    put32(&mut control, 0, root);
    put32(&mut control, 4, root);
    put32(&mut control, 8, 0xd02);
    put64(&mut control, 16, query.as_ptr().addr() as u64);
    put32(&mut control, 24, 16);
    assert_eq!(
        h.nested(F, CONTROL, &mut control, Region::read_only(&mut query)),
        0
    );
    assert_eq!((get32(&control, 28), get32(&query, 8)), (0x1e, 0xa5a5a5a5));
    let missing = 0xfffffff0;
    put32(&mut query, 0, missing);
    assert_eq!(
        h.nested(F, CONTROL, &mut control, Region::read_only(&mut query)),
        0
    );
    assert_eq!((get32(&control, 28), get32(&query, 8)), (0x57, 0xa5a5a5a5));
    put32(&mut control, 4, missing);
    put64(&mut control, 16, u64::MAX);
    assert_eq!(h.call(F, CONTROL, &mut control), 0);
    assert_eq!((get32(&control, 28), h.copies.reads), (0x1e, 1));
    put32(&mut control, 0, 0);
    assert_eq!(h.call(F, CONTROL, &mut control), 0);
    assert_eq!((get32(&control, 28), h.copies.reads), (0x23, 1));
    put32(&mut control, 24, 15);
    assert_eq!(h.call(F, CONTROL, &mut control), 0);
    assert_eq!((get32(&control, 28), h.copies.reads), (0x23, 1));
    put32(&mut control, 0, root);
    assert_eq!(h.call(F, CONTROL, &mut control), 0);
    assert_eq!((get32(&control, 28), h.copies.reads), (0x1f, 1));

    let mut allocation = [0; 48];
    let wanted = 0x2468ab02;
    put32(&mut allocation, 0, wanted);
    put32(&mut allocation, 8, 0xdeadbeef);
    assert_eq!(h.call(F, ALLOC, &mut allocation), 0);
    assert_eq!((get32(&allocation, 40), get32(&allocation, 8)), (0, wanted));
    put32(&mut allocation, 8, 0);
    assert_eq!(h.call(G, ALLOC, &mut allocation), 0);
    assert_eq!(get32(&allocation, 40), 0x19);
    let mut release = [0; 16];
    put32(&mut release, 0, wanted);
    put32(&mut release, 8, wanted);
    assert_eq!(h.call(F, FREE, &mut release), 0);
    assert_eq!(get32(&release, 12), 0);

    let mut cards = [0xa5; 147];
    assert_eq!(h.call(F, 200, &mut cards), 0);
    assert_eq!(cards[..144], [0; 144]);
    assert_eq!((cards[144], cards[146]), (0xa5, 0xa5));
    assert_eq!(h.call(F, 200, &mut cards[..1]), 0);
    11
}

fn main() {
    let mut fixture = Fixture::new();
    let cases = version_and_envelopes(&mut fixture)
        + events_and_copy_faults(&mut fixture)
        + root_and_legacy_requests(&mut fixture)
        + queries_and_explicit_ids(&mut fixture);
    drop(fixture);
    assert_eq!(cases, 66);
    println!(r#"{{"host_ffi_fixtures_passed":{cases},"kernel_loaded":false}}"#);
}
