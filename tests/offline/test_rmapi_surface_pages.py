"""Exercise the native system-allocation page list with an opaque kernel page type."""
import unittest

from native_fixture import KERNEL, function, run_rust


class SurfacePages(unittest.TestCase):
    def test_borrowed_page_list(self):
        source = (KERNEL / "nvidia/rmapi_system_view.rs").read_text()
        run_rust(r"""
mod b { #[allow(non_camel_case_types)] pub struct page; }
struct Allocation { count:u64, external:*mut (), pages:[*mut b::page; 3] }
struct AllocLock;
impl AllocLock {
    fn lock() -> Self { Self }
    fn find(&self, token:u64) -> Result<*mut Allocation,u32> {
        if token == 0 { Err(31) } else { Ok(token as *mut Allocation) }
    }
}
""" + "unsafe " + function(source, "surface_pages") + "\nunsafe " + function(source, "page_at") + r"""
fn main() {
    let mut a = Allocation {
        count:3, external:std::ptr::null_mut(), pages:[1,2,3].map(|p|p as *mut b::page)
    };
    let token = (&raw mut a) as u64;
    let mut list = [std::ptr::null_mut(); 4];
    let dst = std::ptr::NonNull::new(list.as_mut_ptr());
    unsafe {
        assert_eq!(surface_pages(token,None,u32::MAX),Ok(3));
        assert_eq!(surface_pages(token,dst,2),Ok(2));
        assert_eq!(list.map(|p|p as usize),[1,2,0,0]);
        assert_eq!(surface_pages(token,dst,4),Ok(3));
        assert_eq!(list.map(|p|p as usize),[1,2,3,0]);
        a.external = std::ptr::dangling_mut();
        assert!(!a.external.is_null());
        assert_eq!(surface_pages(token,dst,4),Err(0x40));
        assert_eq!(surface_pages(0,None,0),Err(0x40));
    }
}
""")
