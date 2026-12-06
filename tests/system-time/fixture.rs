// SPDX-License-Identifier: MIT

#[path = "../../kernel-open/nvidia/clock_native.rs"]
mod clock;

use core::ptr;

#[cfg(nv_rs_clock_reference_c)]
unsafe extern "C" {
    fn os_get_system_time(seconds: *mut u32, microseconds: *mut u32) -> u32;
    fn fixture_set_time(seconds: i64, nanoseconds: isize);
}

mod bindings {
    #![allow(non_camel_case_types)]

    use core::cell::Cell;

    #[derive(Clone, Copy)]
    pub struct timespec64 {
        pub tv_sec: i64,
        pub tv_nsec: isize,
    }

    pub const TICK_USEC: u32 = 1000;
    pub const NSEC_PER_USEC: u32 = 1000;

    thread_local! {
        pub static NOW: Cell<timespec64> = const { Cell::new(timespec64 { tv_sec: 0, tv_nsec: 0 }) };
    }

    pub unsafe fn ktime_get_real_ts64(out: *mut timespec64) {
        unsafe { out.write(NOW.get()) };
    }

    pub unsafe fn ktime_get() -> i64 {
        unreachable!("the fixture uses only the real-time clock")
    }
}

fn main() {
    let seconds = [
        0,
        1,
        -1,
        i32::MAX.into(),
        u32::MAX.into(),
        4_294_967_296,
        i64::MAX,
    ];
    let nanoseconds = [0, 1, 999, 1000, 999_999_999];
    let mut cases = 0;
    for tv_sec in seconds {
        for tv_nsec in nanoseconds {
            bindings::NOW.set(bindings::timespec64 { tv_sec, tv_nsec });
            // NVIDIA's reference narrows seconds to u32 and truncates fractional microseconds.
            let expected = (tv_sec as u32, (tv_nsec / 1000) as u32);
            #[cfg(nv_rs_clock_reference_c)]
            {
                let (mut stock_secs, mut stock_usecs) = (0, 0);
                unsafe {
                    fixture_set_time(tv_sec, tv_nsec);
                    assert_eq!(os_get_system_time(&mut stock_secs, &mut stock_usecs), 0);
                }
                assert_eq!((stock_secs, stock_usecs), expected);
            }
            let (mut secs, mut usecs) = (0, 0);
            unsafe { clock::nv_rs_clock_system_time(&mut secs, &mut usecs) };
            assert_eq!((secs, usecs), expected);
            cases += 1;
        }
    }
    // Guard the Rust adapter's optional outputs independently of the stock ABI.
    let (mut secs, mut usecs) = (0, 0);
    unsafe {
        clock::nv_rs_clock_system_time(&mut secs, ptr::null_mut());
        clock::nv_rs_clock_system_time(ptr::null_mut(), &mut usecs);
        clock::nv_rs_clock_system_time(ptr::null_mut(), ptr::null_mut());
    }
    assert_eq!((secs, usecs), (u32::MAX, 999_999));
    println!("{cases}");
}
