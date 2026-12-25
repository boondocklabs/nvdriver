// SPDX-License-Identifier: MIT

//! ACPI AC-adapter and GPU D-notifier power bridge for the unified Rust module.
//! The callback ordering and retry bounds follow upstream's 580.178.04 ACPI bridge.

#[cfg(all(CONFIG_ACPI, target_arch = "x86_64", not(nv_rs_acpi_edu)))]
mod enabled {
    use core::{ffi::c_void, mem::MaybeUninit, ptr, sync::atomic::{AtomicBool, Ordering}};
    use kernel::{bindings as b, static_lock_class};
    use crate::rmapi_ioctl_native::rmapi_globals::{nv_rs_rmapi_node_lock, nv_rs_rmapi_node_unlock};
    use crate::{nv_rs_ga10x_set_power_source, nv_rs_ga10x_set_aux_power_state};

    const MAX: usize = 32;
    const CPU_UNBOUND: i32 = b::wq_misc_consts_WORK_CPU_UNBOUND as i32;
    const RETRY_MS: u32 = 250;
    const RETRIES: u8 = 4;
    const GPS: b::guid_t = b::guid_t { b: [0x01, 0x2d, 0x13, 0xa3, 0xda, 0x8c, 0xba, 0x49, 0xa5, 0x2e, 0xbc, 0x9d, 0x46, 0xdf, 0x6b, 0x81] };
    const NBCI: b::guid_t = b::guid_t { b: [0x75, 0x0b, 0xa5, 0xd4, 0xc7, 0x65, 0xf7, 0x46, 0xbf, 0xb7, 0x41, 0x51, 0x4c, 0xea, 0x02, 0x44] };
    const NVHG: b::guid_t = b::guid_t { b: [0xa0, 0xa0, 0x95, 0x9d, 0x60, 0x00, 0x48, 0x4d, 0xb3, 0x4d, 0x7e, 0x5f, 0xea, 0x12, 0x9f, 0xd4] };
    const MXM: b::guid_t = b::guid_t { b: [0x00, 0xa4, 0x04, 0x40, 0x7d, 0x91, 0xf2, 0x4c, 0xb8, 0x9c, 0x79, 0xb6, 0x2f, 0xd5, 0x56, 0x65] };

    struct Slot {
        in_use: bool,
        removing: bool,
        notify: bool,
        pdev: *mut b::pci_dev,
        handle: b::acpi_handle,
        gpu_id: u32,
        psr_synced: bool,
        psr_last: u32,
        psr_failed: bool,
        psr_failed_ac: u32,
        psr_retries: u8,
        post_guid: b::guid_t,
        post_rev: u32,
        post_func: u32,
        post_valid: bool,
        pending_aux: i32,
        dnot_retries: u8,
        dnot_work: b::delayed_work,
    }

    static mut SLOTS: [Slot; MAX] = unsafe { MaybeUninit::zeroed().assume_init() };
    static mut SLOTS_LOCK: b::mutex = unsafe { MaybeUninit::zeroed().assume_init() };
    static mut PSR_LOCK: b::mutex = unsafe { MaybeUninit::zeroed().assume_init() };
    static mut PSR_WORK: b::work_struct = unsafe { MaybeUninit::zeroed().assume_init() };
    static mut RETRY_WORK: b::delayed_work = unsafe { MaybeUninit::zeroed().assume_init() };
    static mut PSR_HANDLE: b::acpi_handle = ptr::null_mut();
    static mut PSR_NOTIFY: bool = false;
    static mut PSR_READ_RETRIES: u8 = 0;
    static EXITING: AtomicBool = AtomicBool::new(false);

    unsafe fn handle(pdev: *mut b::pci_dev) -> b::acpi_handle {
        let fwnode = unsafe { (*pdev).dev.fwnode };
        if !unsafe { b::is_acpi_device_node(fwnode) } { return ptr::null_mut(); }
        let dev = kernel::container_of!(fwnode, b::acpi_device, fwnode);
        unsafe { (*dev).handle }
    }

    unsafe fn dsm(handle: b::acpi_handle, guid: &b::guid_t, rev: u32, func: u32, arg: u32) -> Option<u32> {
        if handle.is_null() || !unsafe { b::acpi_check_dsm(handle, guid, rev as u64, 1u64 << func) } { return None; }
        let mut input = arg;
        let mut argv = b::acpi_object { buffer: b::acpi_object__bindgen_ty_3 {
            type_: b::ACPI_TYPE_BUFFER, length: 4, pointer: (&raw mut input).cast(),
        }};
        let obj = unsafe { b::acpi_evaluate_dsm(handle, guid, rev as u64, func as u64, &mut argv) };
        if obj.is_null() { return None; }
        let result = unsafe {
            if (*obj).type_ == b::ACPI_TYPE_INTEGER {
                Some((*obj).integer.value as u32)
            } else if (*obj).type_ == b::ACPI_TYPE_BUFFER && (*obj).buffer.length >= 4 && !(*obj).buffer.pointer.is_null() {
                Some((*obj).buffer.pointer.cast::<u32>().read_unaligned())
            } else { None }
        };
        unsafe { b::kfree(obj.cast()) };
        result.filter(|value| !(0x8000_0001..=0x8000_0003).contains(value))
    }

    unsafe fn probe_post(slot: &mut Slot) {
        let candidates = [(&NBCI, 0x102, 0x13), (&NVHG, 0x102, 0x13), (&MXM, 0x300, 0x19), (&GPS, 0x200, 0x13), (&GPS, 0x100, 0x13)];
        let mut gps_2x = false;
        for (guid, rev, func) in candidates {
            if rev == 0x100 && gps_2x { continue; }
            if let Some(mask) = unsafe { dsm(slot.handle, guid, rev, func, 0) } {
                if rev == 0x200 { gps_2x = true; }
                if mask & 4 != 0 {
                    slot.post_guid = *guid;
                    slot.post_rev = rev;
                    slot.post_func = func;
                    slot.post_valid = true;
                }
            }
        }
    }

    unsafe fn post(pdev: *mut b::pci_dev, aux: u32) {
        let mut call = None;
    unsafe { b::mutex_lock(&raw mut SLOTS_LOCK) };
        for slot in unsafe { &*(&raw const SLOTS) } {
            if slot.in_use && !slot.removing && slot.pdev == pdev && slot.post_valid {
                call = Some((slot.handle, slot.post_guid, slot.post_rev, slot.post_func));
                break;
            }
        }
        unsafe { b::mutex_unlock(&raw mut SLOTS_LOCK) };
        if let Some((handle, guid, rev, func)) = call {
            let _ = unsafe { dsm(handle, &guid, rev, func, 4 | ((aux & 15) << 4)) };
        }
    }

    use crate::gpu_owner_native::params::overrides;
    static mut NPCF: b::acpi_handle = ptr::null_mut();
    static mut NPCF_NOTIFY: bool = false;
    static EVENTS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
    static mut LAST_AC: Option<u32> = None;

    unsafe extern "C" fn nvpcf_notify(_: b::acpi_handle, event: u32, _: *mut c_void) {
        if event == 0xc0 && !EXITING.load(Ordering::Acquire) {
            EVENTS.fetch_add(1, Ordering::Relaxed);
            #[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
            crate::rmapi_ioctl_native::notify_nvpcf();
        }
    }

    // The handles are published before PCI registration and retained until
    // all driver users have drained. Never acquire PSR_LOCK under RMAPI.
    pub(crate) fn online() -> bool {
        !EXITING.load(Ordering::Acquire) && unsafe { PSR_NOTIFY && psr_read() == Ok(1) }
    }

    pub(crate) fn nvpcf_present() -> bool {
        !EXITING.load(Ordering::Acquire) && !unsafe { NPCF }.is_null()
    }

    pub(crate) fn eval_nvpcf(func: u32, input: &[u8], out: &mut [u8]) -> Option<usize> {
        const GUID: b::guid_t = b::guid_t { b: [0x10,0x97,0xb4,0x36,0x83,0x24,0xe7,0x11,0x95,0x98,8,0,0x20,0x0c,0x9a,0x66] };
        if !nvpcf_present() || func >= 64 || out.is_empty() { return None; }
        // RMAPI serializes requests. Give AML its own writable buffer.
        unsafe {
            if func != 0 && !b::acpi_check_dsm(NPCF, &GUID, 0x200, 1u64 << func) { return None; }
            let data = if input.is_empty() { &[0u8;4][..] } else { input };
            let tmp = b::__kmalloc_noprof(data.len(), b::GFP_KERNEL);
            if tmp.is_null() { return None; }
            for (i, &byte) in data.iter().enumerate() {
                tmp.cast::<u8>().add(i).write_volatile(byte);
            }
            let mut argv = b::acpi_object { buffer: b::acpi_object__bindgen_ty_3 {
                type_: b::ACPI_TYPE_BUFFER, length: data.len() as u32, pointer: tmp.cast(),
            }};
            let obj = b::acpi_evaluate_dsm(NPCF, &GUID, 0x200, func as u64, &mut argv);
            b::kfree(tmp);
            if obj.is_null() { return None; }
            let integer;
            let bytes = if (*obj).type_ == b::ACPI_TYPE_INTEGER {
                integer = ((*obj).integer.value as u32).to_le_bytes();
                &integer[..]
            } else if (*obj).type_ == b::ACPI_TYPE_BUFFER && !(*obj).buffer.pointer.is_null() {
                core::slice::from_raw_parts((*obj).buffer.pointer, (*obj).buffer.length as usize)
            } else {
                b::kfree(obj.cast());
                return None;
            };
            let len = bytes.len();
            let error = <[u8;4]>::try_from(bytes).is_ok_and(|v| (0x8000_0001..=0x8000_0003).contains(&u32::from_le_bytes(v)));
            let ok = !error && len <= out.len();
            if ok {
                for (dst, &byte) in out.iter_mut().zip(bytes) {
                    ptr::write_volatile(dst, byte);
                }
            }
            b::kfree(obj.cast());
            ok.then_some(len)
        }
    }

    // Called under PSR_LOCK so failed reads cannot race a later recovery.
    fn publish_power(ac: Result<u32, i32>, fresh: bool) {
        let next = ac.ok();
        let changed = unsafe { core::ptr::replace(&raw mut LAST_AC, next) } != next;
        overrides::transition(fresh || changed, next.is_none());
    }

    unsafe fn psr_read() -> Result<u32, i32> {
        let handle = unsafe { PSR_HANDLE };
        if handle.is_null() { return Err(-(b::ENODEV as i32)); }
        let mut value = 0u64;
        if unsafe { b::acpi_evaluate_integer(handle, c"_PSR".as_ptr().cast_mut().cast(), ptr::null_mut(), &mut value) } != 0 {
            return Err(-(b::EIO as i32));
        }
        Ok(u32::from(value == 1))
    }

    unsafe fn deliver(slot: *mut Slot, pdev: *mut b::pci_dev, gpu: u32, ac: u32, need_retry: &mut bool) -> Option<u32> {
        let mut aux = 0;
        let mut has_aux = false;
        unsafe { nv_rs_rmapi_node_lock() };
        let rc = unsafe { nv_rs_ga10x_set_power_source(gpu, u32::from(ac == 0), &mut aux, &mut has_aux) };
        unsafe { nv_rs_rmapi_node_unlock() };
        unsafe { b::mutex_lock(&raw mut SLOTS_LOCK) };
        let s = unsafe { &mut *slot };
        if s.in_use && !s.removing && s.pdev == pdev {
            if rc == 0 || rc == -(b::EOPNOTSUPP as i32) {
                s.psr_synced = true;
                s.psr_last = ac;
                s.psr_failed = false;
                s.psr_retries = 0;
            } else if rc != -(b::ENODEV as i32) {
                s.psr_synced = false;
                if !s.psr_failed || s.psr_failed_ac != ac {
                    s.psr_failed = true;
                    s.psr_failed_ac = ac;
                    s.psr_retries = 1;
                } else { s.psr_retries = s.psr_retries.saturating_add(1); }
                *need_retry |= s.psr_retries < RETRIES;
            }
        }
        unsafe { b::mutex_unlock(&raw mut SLOTS_LOCK) };
        (rc == 0 && has_aux).then_some(aux)
    }

    unsafe fn schedule_retry() {
        if !EXITING.load(Ordering::Acquire) {
            unsafe { b::queue_delayed_work_on(CPU_UNBOUND, b::system_percpu_wq, &raw mut RETRY_WORK, b::__msecs_to_jiffies(RETRY_MS)) };
        }
    }

    unsafe fn sync_all(is_retry: bool) {
        if EXITING.load(Ordering::Acquire) { return; }
        unsafe { b::mutex_lock(&raw mut PSR_LOCK) };
        if EXITING.load(Ordering::Acquire) { unsafe { b::mutex_unlock(&raw mut PSR_LOCK) }; return; }
        if !is_retry { unsafe { PSR_READ_RETRIES = 0 }; }
        let reading = unsafe { psr_read() };
        publish_power(reading, !is_retry);
        let ac = match reading {
            Ok(ac) => ac,
            Err(rc) => {
                let retry = rc == -(b::EIO as i32) && unsafe { PSR_READ_RETRIES } < RETRIES;
                if retry { unsafe { PSR_READ_RETRIES += 1 }; }
                unsafe { b::mutex_unlock(&raw mut PSR_LOCK) };
                if retry { unsafe { schedule_retry() }; }
                return;
            }
        };
        unsafe { PSR_READ_RETRIES = 0 };
        let posts = unsafe {
            b::__kmalloc_noprof(core::mem::size_of::<[(*mut b::pci_dev, u32); MAX]>(), b::GFP_KERNEL | b::__GFP_ZERO)
        }.cast::<(*mut b::pci_dev, u32)>();
        if posts.is_null() { unsafe { b::mutex_unlock(&raw mut PSR_LOCK) }; return; }
        let mut post_count = 0;
        let mut retry = false;
        for i in 0..MAX {
            if EXITING.load(Ordering::Acquire) { break; }
            unsafe { b::mutex_lock(&raw mut SLOTS_LOCK) };
            let slot = unsafe { &raw mut SLOTS[i] };
            let s = unsafe { &*slot };
            let exhausted = is_retry && s.psr_failed && s.psr_failed_ac == ac && s.psr_retries >= RETRIES;
            let pdev = if s.in_use && !s.removing && !s.pdev.is_null() && !(s.psr_synced && s.psr_last == ac) && !exhausted {
                unsafe { b::pci_dev_get(s.pdev) }
            } else { ptr::null_mut() };
            let gpu = s.gpu_id;
            unsafe { b::mutex_unlock(&raw mut SLOTS_LOCK) };
            if pdev.is_null() { continue; }
            if let Some(aux) = unsafe { deliver(slot, pdev, gpu, ac, &mut retry) } {
                unsafe { posts.add(post_count).write((pdev, aux)) }; post_count += 1;
            } else { unsafe { b::pci_dev_put(pdev) }; }
        }
        unsafe { b::mutex_unlock(&raw mut PSR_LOCK) };
        for i in 0..post_count {
            let (pdev, aux) = unsafe { posts.add(i).read() };
            unsafe { post(pdev, aux); b::pci_dev_put(pdev) };
        }
        unsafe { b::kfree(posts.cast()) };
        if retry { unsafe { schedule_retry() }; }
    }

    unsafe extern "C" fn psr_work(_: *mut b::work_struct) {
        unsafe { sync_all(false) };
        // Firmware may notify before _PSR reflects the change.
        if !EXITING.load(Ordering::Acquire) {
            unsafe {
                b::mod_delayed_work_on(
                    CPU_UNBOUND, b::system_percpu_wq, &raw mut RETRY_WORK,
                    b::__msecs_to_jiffies(RETRY_MS),
                );
            }
        }
    }
    unsafe extern "C" fn retry_work(_: *mut b::work_struct) { unsafe { sync_all(true) }; }
    unsafe extern "C" fn psr_notify(_: b::acpi_handle, event: u32, _: *mut c_void) {
        if !EXITING.load(Ordering::Acquire) && matches!(event, 0 | 0x80) {
            unsafe { b::queue_work_on(CPU_UNBOUND, b::system_percpu_wq, &raw mut PSR_WORK) };
        }
    }
    unsafe extern "C" fn find_psr(handle: b::acpi_handle, _: u32, _: *mut c_void, _: *mut *mut c_void) -> b::acpi_status {
        let mut method = ptr::null_mut();
        if unsafe { PSR_HANDLE }.is_null() && unsafe { b::acpi_get_handle(handle, c"_PSR".as_ptr().cast_mut().cast(), &mut method) } == 0 {
            unsafe { PSR_HANDLE = handle };
            return 0;
        }
        0
    }

    unsafe extern "C" fn dnot_work(work: *mut b::work_struct) {
        let slot = kernel::container_of!(work.cast::<b::delayed_work>(), Slot, dnot_work);
        loop {
            if EXITING.load(Ordering::Acquire) { return; }
            unsafe { b::mutex_lock(&raw mut SLOTS_LOCK) };
            let s = unsafe { &mut *slot };
            if s.removing || !s.in_use { unsafe { b::mutex_unlock(&raw mut SLOTS_LOCK) }; return; }
            let aux = s.pending_aux;
            s.pending_aux = -1;
            let retries = s.dnot_retries;
            let gpu = s.gpu_id;
            let pdev = unsafe { b::pci_dev_get(s.pdev) };
            unsafe { b::mutex_unlock(&raw mut SLOTS_LOCK) };
            if aux < 0 || pdev.is_null() { if !pdev.is_null() { unsafe { b::pci_dev_put(pdev) }; } return; }
            let mut post_aux = 0;
            let mut has_aux = false;
            unsafe { nv_rs_rmapi_node_lock() };
            let rc = if unsafe { (*slot).removing } { -(b::ENODEV as i32) } else {
                unsafe { nv_rs_ga10x_set_aux_power_state(gpu, aux as u32, &mut post_aux, &mut has_aux) }
            };
            unsafe { nv_rs_rmapi_node_unlock() };
            if rc == 0 && has_aux { unsafe { post(pdev, post_aux) }; }
            unsafe { b::pci_dev_put(pdev) };
            if rc == 0 || rc == -(b::ENODEV as i32) || rc == -(b::EOPNOTSUPP as i32) { continue; }
            unsafe { b::mutex_lock(&raw mut SLOTS_LOCK) };
            let requeue = s.pending_aux < 0 && retries < RETRIES && !s.removing;
            if requeue { s.pending_aux = aux; s.dnot_retries = retries + 1; }
            unsafe { b::mutex_unlock(&raw mut SLOTS_LOCK) };
            if requeue && !EXITING.load(Ordering::Acquire) {
                unsafe { b::queue_delayed_work_on(CPU_UNBOUND, b::system_percpu_wq, &raw mut (*slot).dnot_work, b::__msecs_to_jiffies(RETRY_MS)) };
                return;
            }
        }
    }
    unsafe extern "C" fn dev_notify(_: b::acpi_handle, event: u32, data: *mut c_void) {
        if data.is_null() || EXITING.load(Ordering::Acquire) || !(0xd1..=0xd5).contains(&event) { return; }
        let slot = data.cast::<Slot>();
        unsafe { b::mutex_lock(&raw mut SLOTS_LOCK) };
        let s = unsafe { &mut *slot };
        let active = s.in_use && !s.removing;
        if active { s.pending_aux = (event - 0xd1) as i32; s.dnot_retries = 0; }
        unsafe { b::mutex_unlock(&raw mut SLOTS_LOCK) };
        if active { unsafe { b::mod_delayed_work_on(CPU_UNBOUND, b::system_percpu_wq, &raw mut (*slot).dnot_work, 0) }; }
    }

    fn init_work(work: *mut b::delayed_work, callback: unsafe extern "C" fn(*mut b::work_struct), name: &'static core::ffi::CStr) {
        unsafe {
            b::init_work_with_key(&raw mut (*work).work, Some(callback), false, name.as_ptr().cast(), static_lock_class!().as_ptr());
            b::timer_init_key(&raw mut (*work).timer, Some(b::delayed_work_timer_fn), b::TIMER_IRQSAFE, name.as_ptr().cast(), static_lock_class!().as_ptr());
        }
    }

    pub(super) unsafe fn init() {
        EXITING.store(false, Ordering::Release);
        unsafe {
            b::__mutex_init(&raw mut SLOTS_LOCK, c"nv_rs_acpi_slots".as_ptr().cast(), static_lock_class!().as_ptr());
            b::__mutex_init(&raw mut PSR_LOCK, c"nv_rs_acpi_psr".as_ptr().cast(), static_lock_class!().as_ptr());
            b::init_work_with_key(&raw mut PSR_WORK, Some(psr_work), false, c"nv_rs_psr_work".as_ptr().cast(), static_lock_class!().as_ptr());
            init_work(&raw mut RETRY_WORK, retry_work, c"nv_rs_psr_retry");
            if b::acpi_get_handle(ptr::null_mut(), c"\\_SB.NPCF".as_ptr().cast_mut().cast(), &raw mut NPCF) == 0 && !NPCF.is_null() {
                NPCF_NOTIFY = b::acpi_install_notify_handler(NPCF, b::ACPI_DEVICE_NOTIFY, Some(nvpcf_notify), ptr::null_mut()) == 0;
            }
            PSR_HANDLE = ptr::null_mut(); PSR_NOTIFY = false; PSR_READ_RETRIES = 0;
            let _ = b::acpi_walk_namespace(b::ACPI_TYPE_DEVICE, ptr::null_mut(), u32::MAX, Some(find_psr), None, ptr::null_mut(), ptr::null_mut());
            if !PSR_HANDLE.is_null() {
                PSR_NOTIFY = b::acpi_install_notify_handler(PSR_HANDLE, b::ACPI_ALL_NOTIFY, Some(psr_notify), ptr::null_mut()) == 0;
            }
        }
    }

    pub(super) unsafe fn exit() {
        EXITING.store(true, Ordering::Release);
        unsafe {
            if NPCF_NOTIFY { b::acpi_remove_notify_handler(NPCF, b::ACPI_DEVICE_NOTIFY, Some(nvpcf_notify)); NPCF_NOTIFY = false; }
            if PSR_NOTIFY { b::acpi_remove_notify_handler(PSR_HANDLE, b::ACPI_ALL_NOTIFY, Some(psr_notify)); PSR_NOTIFY = false; }
            b::cancel_work_sync(&raw mut PSR_WORK);
            b::cancel_delayed_work_sync(&raw mut RETRY_WORK);
            PSR_HANDLE = ptr::null_mut();
        }
    }

    pub(super) unsafe fn register(pdev: *mut b::pci_dev, gpu_id: u32) -> i32 {
        if pdev.is_null() { return -(b::EINVAL as i32); }
        let handle = unsafe { handle(pdev) };
        unsafe { b::mutex_lock(&raw mut SLOTS_LOCK) };
        let mut chosen = ptr::null_mut();
        for slot in unsafe { &mut *(&raw mut SLOTS) } {
            if !slot.in_use { chosen = slot; break; }
        }
        if chosen.is_null() { unsafe { b::mutex_unlock(&raw mut SLOTS_LOCK) }; return -(b::ENOSPC as i32); }
        let slot: &mut Slot = unsafe { &mut *chosen };
        slot.in_use = true; slot.removing = false; slot.notify = false;
        slot.pdev = pdev; slot.handle = handle;
        slot.gpu_id = gpu_id;
        slot.psr_synced = false; slot.psr_failed = false; slot.psr_retries = 0;
        slot.post_valid = false; slot.pending_aux = -1; slot.dnot_retries = 0;
        init_work(&raw mut slot.dnot_work, dnot_work, c"nv_rs_dnot");
        unsafe { b::mutex_unlock(&raw mut SLOTS_LOCK) };
        if !handle.is_null() {
            unsafe { probe_post(slot) };
            slot.notify = unsafe { b::acpi_install_notify_handler(handle, b::ACPI_DEVICE_NOTIFY, Some(dev_notify), chosen.cast()) } == 0;
        }
        0
    }

    pub(super) unsafe fn unregister(pdev: *mut b::pci_dev) {
        if pdev.is_null() { return; }
        unsafe { b::mutex_lock(&raw mut SLOTS_LOCK) };
        let mut chosen: *mut Slot = ptr::null_mut();
        for slot in unsafe { &mut *(&raw mut SLOTS) } {
            if slot.in_use && slot.pdev == pdev { chosen = slot; slot.removing = true; break; }
        }
        unsafe { b::mutex_unlock(&raw mut SLOTS_LOCK) };
        if chosen.is_null() { return; }
        let slot = unsafe { &mut *chosen };
        if slot.notify && !slot.handle.is_null() {
            unsafe { b::acpi_remove_notify_handler(slot.handle, b::ACPI_DEVICE_NOTIFY, Some(dev_notify)) };
        }
        unsafe { b::cancel_delayed_work_sync(&raw mut slot.dnot_work); b::flush_work(&raw mut PSR_WORK); b::flush_work(&raw mut RETRY_WORK.work) };
        unsafe { b::mutex_lock(&raw mut SLOTS_LOCK) };
        slot.pdev = ptr::null_mut(); slot.handle = ptr::null_mut(); slot.post_valid = false;
        slot.psr_synced = false; slot.psr_failed = false; slot.in_use = false;
        unsafe { b::mutex_unlock(&raw mut SLOTS_LOCK) };
    }

    pub(super) unsafe fn invalidate(gpu: u32) {
        unsafe { b::mutex_lock(&raw mut SLOTS_LOCK) };
        for slot in unsafe { &mut *(&raw mut SLOTS) } {
            if slot.in_use && slot.gpu_id == gpu { slot.psr_synced = false; slot.psr_failed = false; slot.psr_retries = 0; }
        }
        unsafe { b::mutex_unlock(&raw mut SLOTS_LOCK) };
    }

    pub(super) unsafe fn sync_initial(pci: *mut c_void) {
        let pdev = unsafe { crate::pci_adapter_native::nv_rs_pci_pdev(pci) }.cast::<b::pci_dev>();
        if pdev.is_null() || EXITING.load(Ordering::Acquire) { return; }
        unsafe { b::mutex_lock(&raw mut PSR_LOCK); b::mutex_lock(&raw mut SLOTS_LOCK) };
        let mut chosen = ptr::null_mut();
        for slot in unsafe { &mut *(&raw mut SLOTS) } {
            if slot.in_use && !slot.removing && slot.pdev == pdev {
                slot.psr_synced = false; slot.psr_failed = false; slot.psr_retries = 0;
                chosen = slot as *mut Slot; break;
            }
        }
        let gpu = if chosen.is_null() { 0 } else { unsafe { (*chosen).gpu_id } };
        let pdev_ref = if chosen.is_null() { ptr::null_mut() } else { unsafe { b::pci_dev_get(pdev) } };
        unsafe { b::mutex_unlock(&raw mut SLOTS_LOCK) };
        if pdev_ref.is_null() { unsafe { b::mutex_unlock(&raw mut PSR_LOCK) }; return; }
        unsafe { PSR_READ_RETRIES = 0 };
        let mut retry = false;
        let ac = unsafe { psr_read() };
        publish_power(ac, false);
        let aux = match ac {
            Ok(ac) => unsafe { deliver(chosen, pdev_ref, gpu, ac, &mut retry) },
            Err(rc) => { retry = rc == -(b::EIO as i32); None },
        };
        unsafe { b::mutex_unlock(&raw mut PSR_LOCK) };
        if let Some(aux) = aux { unsafe { post(pdev_ref, aux) }; }
        if retry { unsafe { schedule_retry() }; }
        unsafe { b::pci_dev_put(pdev_ref) };
    }

    pub(super) unsafe fn request_dnotifier(pci: *mut c_void) {
        let pdev = unsafe { crate::pci_adapter_native::nv_rs_pci_pdev(pci) }.cast::<b::pci_dev>();
        if !pdev.is_null() {
            let handle = unsafe { handle(pdev) };
            let _ = unsafe { dsm(handle, &GPS, 0x200, 0x12, 0) };
        }
    }
}

#[cfg(all(CONFIG_ACPI, target_arch = "x86_64", not(nv_rs_acpi_edu)))]
use enabled as implementation;

#[cfg(not(all(CONFIG_ACPI, target_arch = "x86_64", not(nv_rs_acpi_edu))))]
mod implementation {
    use core::ffi::c_void;
    use kernel::bindings;
    pub(crate) fn online() -> bool { false }
    pub(crate) fn nvpcf_present() -> bool { false }
    pub(crate) fn eval_nvpcf(_: u32, _: &[u8], _: &mut [u8]) -> Option<usize> { None }
    pub(super) unsafe fn init() {}
    pub(super) unsafe fn exit() {}
    pub(super) unsafe fn register(_: *mut bindings::pci_dev, _: u32) -> i32 { 0 }
    pub(super) unsafe fn unregister(_: *mut bindings::pci_dev) {}
    pub(super) unsafe fn invalidate(_: u32) {}
    pub(super) unsafe fn sync_initial(_: *mut c_void) {}
    pub(super) unsafe fn request_dnotifier(_: *mut c_void) {}
}

pub(crate) unsafe fn init() { unsafe { implementation::init() }; }
pub(crate) unsafe fn exit() { unsafe { implementation::exit() }; }
pub(crate) unsafe fn register(pdev: *mut kernel::bindings::pci_dev, gpu_id: u32) -> i32 { unsafe { implementation::register(pdev, gpu_id) } }
pub(crate) unsafe fn unregister(pdev: *mut kernel::bindings::pci_dev) { unsafe { implementation::unregister(pdev) }; }
#[no_mangle]
pub(crate) extern "C" fn nv_rs_acpi_invalidate_gpu(gpu: u32) { unsafe { implementation::invalidate(gpu) }; }
#[no_mangle]
pub(crate) extern "C" fn nv_rs_acpi_sync_initial(pci: *mut core::ffi::c_void) { unsafe { implementation::sync_initial(pci) }; }
#[no_mangle]
pub(crate) extern "C" fn nv_rs_acpi_request_dnotifier(pci: *mut core::ffi::c_void) { unsafe { implementation::request_dnotifier(pci) }; }

pub(crate) use implementation::{online, nvpcf_present, eval_nvpcf};
