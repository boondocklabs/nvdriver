// SPDX-License-Identifier: MIT
//! Linux discovers the event calls in _ftrace_events before module init.
//! The event class owns its field list. Tracefs owns the registered probe
//! array and all ring-buffer reservations.

use core::{
    ffi::{c_void, CStr},
    mem::{align_of, size_of, zeroed},
    ptr,
};
use kernel::bindings::{self as b, tracepoint};

#[allow(
    non_camel_case_types,
    non_upper_case_globals,
    non_snake_case,
    dead_code,
    unused_imports,
    improper_ctypes
)]
mod abi {
    use kernel::bindings::*;
    include!(env!("NV_RS_TRACE_BINDINGS"));
}
use abi::*;

const fn field<T>(ty: &CStr, name: &CStr, signed: bool, len: i32) -> trace_event_fields {
    // SAFETY: A zeroed field descriptor has no flags, filter or callback.
    let mut f: trace_event_fields = unsafe { zeroed() };
    f.type_ = ty.as_ptr().cast();
    f.__bindgen_anon_1.__bindgen_anon_1 = trace_event_fields__bindgen_ty_1__bindgen_ty_1 {
        name: name.as_ptr().cast(),
        size: size_of::<T>() as i32,
        align: align_of::<T>() as i32,
        _bitfield_align_1: [],
        _bitfield_1: __BindgenBitfieldUnit::new([signed as u8]),
        filter_type: 0,
        len,
    };
    f
}

unsafe fn reserve(
    file: *mut trace_event_file,
    len: usize,
    buf: &mut trace_event_buffer,
) -> *mut u8 {
    // SAFETY: trace_event_reg supplies the event file as probe data. RCU
    // keeps it alive through commit, including during concurrent disable.
    unsafe {
        let flags = (&raw const (*file).flags).read_volatile() as u32;
        let slow =
            EVENT_FILE_FL_TRIGGER_MODE | EVENT_FILE_FL_SOFT_DISABLED | EVENT_FILE_FL_PID_FILTER;
        if flags & slow != 0
            && flags & EVENT_FILE_FL_TRIGGER_COND == 0
            && __trace_trigger_soft_disabled(file)
        {
            return ptr::null_mut();
        }
        if flags & EVENT_FILE_FL_PID_FILTER != 0 && trace_event_ignore_this_pid(file) {
            return ptr::null_mut();
        }
        // Unlike a C tracepoint trampoline, our probe runs under RCU
        // without a preempt_disable offset. Reserve with the actual depth.
        buf.trace_ctx = crate::scheduling_native::trace_context();
        buf.trace_file = file;
        buf.event = trace_event_buffer_lock_reserve(
            &raw mut buf.buffer,
            file,
            (*(*file).event_call).event.type_,
            len as _,
            buf.trace_ctx,
        );
        if buf.event.is_null() {
            return ptr::null_mut();
        }
        buf.entry = ring_buffer_event_data(buf.event);
        buf.entry.cast()
    }
}

// The static metadata follows the same lifetime and initialization order
// as Linux's DECLARE_EVENT_CLASS and DEFINE_EVENT.
macro_rules! event {
    ($name:ident, $label:literal, $fmt:literal, $print:literal,
     { $($arg:ident : $ty:ty => ($kind:literal, $key:literal, $signed:expr, $len:expr)),+ },
     |$rec:ident| $($val:expr),+ ) => {
        pub(super) mod $name {
            use super::*;

            #[repr(C)]
            struct Record {
                common: trace_entry,
                $($arg: $ty,)+
            }

            static mut POINT: tracepoint = {
                // SAFETY: The static key starts disabled with no probes.
                let mut tp: tracepoint = unsafe { zeroed() };
                tp.name = $label.as_ptr().cast();
                tp
            };
            static mut FIELDS: [trace_event_fields; 1 $(+ {let _ = $key; 1})+] = [
                $(field::<$ty>($kind, $key, $signed, $len),)+
                // SAFETY: Linux terminates the field array at a null type.
                unsafe { zeroed() },
            ];
            static mut CLASS: trace_event_class = {
                // SAFETY: As for a static class in Linux, absent hooks are null.
                let mut class: trace_event_class = unsafe { zeroed() };
                class.system = c"nvidia_rs".as_ptr().cast();
                class.probe = probe as *mut c_void;
                class.reg = Some(trace_event_reg);
                class.fields_array = (&raw mut FIELDS).cast();
                // SAFETY: This statically allocated circular list never moves.
                let head = unsafe { &raw mut CLASS.fields };
                class.fields = b::list_head { next: head, prev: head };
                class.raw_init = Some(trace_event_raw_init);
                class
            };
            static mut OPS: trace_event_functions = trace_event_functions {
                trace: Some(print), raw: None, hex: None, binary: None,
            };
            static mut CALL: trace_event_call = {
                // SAFETY: Linux initializes the ID, links and module owner.
                let mut call: trace_event_call = unsafe { zeroed() };
                call.class = &raw mut CLASS;
                call.__bindgen_anon_1.tp = &raw mut POINT;
                call.event.funcs = &raw mut OPS;
                call.flags = TRACE_EVENT_FL_TRACEPOINT as _;
                call.print_fmt = $fmt.as_ptr().cast_mut().cast();
                call
            };
            #[used]
            #[unsafe(link_section = "_ftrace_events")]
            static mut ENTRY: *mut trace_event_call = &raw mut CALL;

            unsafe extern "C" fn print(iter: *mut trace_iterator, _: i32, ev: *mut trace_event) -> i32 {
                // SAFETY: The trace core has selected this printer by the
                // registered type. Ring-buffer records can be 4-byte aligned.
                unsafe {
                    let rc = trace_raw_output_prep(iter, ev);
                    if rc != print_line_t_TRACE_TYPE_HANDLED {
                        return rc;
                    }
                    let $rec = (*iter).ent.cast::<Record>().read_unaligned();
                    trace_event_printf(iter, $print.as_ptr().cast(), $($val),+);
                    trace_handle_return(&raw mut (*iter).seq)
                }
            }

            unsafe fn probe(data: *mut c_void, $($arg: $ty),+) {
                // SAFETY: The caller holds RCU. Linux initializes the common
                // header. Write only the payload and clear alignment holes.
                unsafe {
                    let mut buf: trace_event_buffer = zeroed();
                    let len = size_of::<Record>();
                    let dst = reserve(data.cast(), len, &mut buf);
                    if !dst.is_null() {
                        dst.add(size_of::<trace_entry>()).write_bytes(0, len - size_of::<trace_entry>());
                        let rec = dst.cast::<Record>();
                        $((&raw mut (*rec).$arg).write_unaligned($arg);)+
                        trace_event_buffer_commit(&mut buf);
                    }
                }
            }

            pub(crate) fn emit($($arg: $ty),+) {
                // SAFETY: The static key and probe array belong to tracepoint.c.
                // RCU protects the null-terminated array until the last call.
                unsafe {
                    let key = (&raw const POINT.key).cast::<b::static_key>();
                    if (&raw const (*key).enabled.counter).read_volatile() <= 0 {
                        return;
                    }
                    b::rcu_read_lock();
                    let mut cursor = (&raw const POINT.funcs).read_volatile();
                    while !cursor.is_null() {
                        let function = (&raw const (*cursor).func).read_volatile();
                        if function.is_null() { break; }
                        // This private point only registers the class probe.
                        // Linux may install a temporary stub during removal.
                        if function == probe as *mut c_void {
                            probe((*cursor).data, $($arg),+);
                        }
                        cursor = cursor.add(1);
                    }
                    b::rcu_read_unlock();
                }
            }
        }
    };
}

event!(rm_op, c"rm_op",
    c"\"client=0x%x escape=0x%x id=0x%x status=0x%x\", REC->client, REC->escape, REC->id, REC->status",
    c"client=0x%x escape=0x%x id=0x%x status=0x%x\n", {
    client:u32 => (c"u32",c"client",false,0),
    escape:u32 => (c"u32",c"escape",false,0),
    id:u32 => (c"u32",c"id",false,0),
    status:u32 => (c"u32",c"status",false,0)
}, |r| r.client,r.escape,r.id,r.status);

event!(semsurf, c"semsurf",
    c"\"%s obj=0x%llx index=%llu a=%llu b=%llu status=%d\", __print_symbolic(REC->kind, {0,\"waiter_register\"}, {1,\"waiter_fire\"}, {2,\"set_value\"}, {3,\"fence_create\"}, {4,\"fence_signal\"}, {5,\"fence_timeout\"}, {6,\"wait_arm\"}, {7,\"wait_on\"}, {8,\"wait_fire\"}, {9,\"attach\"}), REC->obj, REC->index, REC->a, REC->b, REC->status",
    c"%s obj=0x%llx index=%llu a=%llu b=%llu status=%d\n", {
    kind:u32 => (c"u32",c"kind",false,0),
    obj:u64 => (c"u64",c"obj",false,0),
    index:u64 => (c"u64",c"index",false,0),
    a:u64 => (c"u64",c"a",false,0),
    b:u64 => (c"u64",c"b",false,0),
    status:i32 => (c"s32",c"status",true,0)
}, |r| match r.kind {
    0=>c"waiter_register",1=>c"waiter_fire",2=>c"set_value",3=>c"fence_create",
    4=>c"fence_signal",5=>c"fence_timeout",6=>c"wait_arm",7=>c"wait_on",
    8=>c"wait_fire",9=>c"attach",_=>c"unknown"
}.as_ptr(),r.obj,r.index,r.a,r.b,r.status);

event!(kms_flip, c"kms_flip",
    c"\"%s head=%u a=0x%llx b=0x%llx status=%d\", __print_symbolic(REC->kind, {0,\"commit\"}, {1,\"done\"}, {2,\"fail\"}), REC->head, REC->a, REC->b, REC->status",
    c"%s head=%u a=0x%llx b=0x%llx status=%d\n", {
    kind:u32 => (c"u32",c"kind",false,0),
    head:u32 => (c"u32",c"head",false,0),
    a:u64 => (c"u64",c"a",false,0),
    b:u64 => (c"u64",c"b",false,0),
    status:i32 => (c"s32",c"status",true,0)
}, |r| match r.kind {0=>c"commit",1=>c"done",2=>c"fail",_=>c"unknown"}.as_ptr(),r.head,r.a,r.b,r.status);

event!(fail, c"fail",
    c"\"%s %s value=%lld budget_ms=%u\", REC->module, REC->func, REC->value, REC->budget_ms",
    c"%s %s value=%lld budget_ms=%u\n", {
    module:[u8;24] => (c"char[24]",c"module",true,24),
    func:[u8;24] => (c"char[24]",c"func",true,24),
    value:i64 => (c"s64",c"value",true,0),
    budget_ms:u32 => (c"u32",c"budget_ms",false,0)
}, |r| r.module.as_ptr(),r.func.as_ptr(),r.value,r.budget_ms);
