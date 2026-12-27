import sys
import unittest
from functools import partial
from pathlib import Path

if __package__:
    from .cc_helper import run_probe
else:
    from cc_helper import run_probe

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "offline"))
from native_fixture import KERNEL, function, run_rust

class ImportedFramebufferTests(unittest.TestCase):
    def test_registration_and_plane_eligibility(self):
        drm = KERNEL / "nvidia-drm"
        src = (drm / "drm_framebuffer_native.rs").read_text()
        atomic = (drm / "drm_atomic_native.rs").read_text()
        self.assertRegex(atomic, r"if gem::framebuffer::unscannable\(.*?\) \{\s*return -\(b::EINVAL")
        self.assertIn("gem::framebuffer::cursor_valid", function(atomic, "plane_check"))
        run_rust(function(src, "cursor_fits") + """
fn main() {
    for size in [32,64,128,256] {
        let required = if size == 32 {8192} else {(size * size * 4) as usize};
        assert!(cursor_fits(true,size,size,required,size,size));
        assert!(!cursor_fits(true,size,size,required-1,size,size));
        assert!(!cursor_fits(true,size,size-1,required,size,size));
        assert!(!cursor_fits(true,size,size,required,size-1,size));
        assert!(!cursor_fits(true,size,size,required,size,size-1));
    }
    assert!(!cursor_fits(true,48,48,65536,48,48));
    assert!(!cursor_fits(false,300,301,65536,257,256));
    assert!(cursor_fits(false,300,301,65536,48,47));
}
""")
        run_rust("""
const DMABUF: u32 = 1;
const EINVAL: i32 = -22;
struct Gem { base: Base, kind: u32, import_sgt: *mut Table }
struct Base { size: usize }
struct Table { nents: u32, sgl: *mut Segment }
struct Segment { dma_length: u32 }
const NVKMS: u32 = 0;
mod policy {
    use super::DMABUF;
    """ + function(src,"pitch_aligned") + "\n    pub " + function(src,"accepts_pitches") + "\n    pub " + function(src, "supports_import") + """
}
unsafe """ + function(src, "check_plane") + """
fn main() {
    use policy::{supports_import, accepts_pitches};
    const BL:u64 = 3 << 56 | 0x10;
    assert!(accepts_pitches(true,true,BL,&[64,128]));
    for pitch in [0,4,63,65,129] {
        assert!(!accepts_pitches(true,true,BL,&[64,pitch]));
        assert!(accepts_pitches(true,false,BL,&[pitch]));
        assert!(accepts_pitches(true,true,0,&[pitch]));
        assert!(accepts_pitches(false,true,BL,&[pitch]));
    }
    for class in [0x917c, 0x927c, 0xc37e, 0xc97d, 0xc97e, 0xca7e] {
        assert_eq!(supports_import(DMABUF, Some(class), false), class >= 0xc97e);
        assert!(!supports_import(DMABUF, Some(class), true));
        for cursor in [false, true] {
            assert!(supports_import(NVKMS, Some(class), cursor));
            assert!(!supports_import(2, Some(class), cursor));
            assert!(supports_import(2, None, cursor));
            assert!(supports_import(DMABUF, None, cursor));
        }
    }
    let mut g = Gem { base: Base { size: 4096 }, kind: 0, import_sgt: core::ptr::null_mut() };
    let check = |g: &mut Gem| unsafe { check_plane(g, 4096) };
    assert_eq!(check(&mut g), Ok(false));
    assert_eq!(unsafe { check_plane(&mut g, 4097) }, Err(EINVAL));
    g.kind = DMABUF;
    assert_eq!(check(&mut g), Err(EINVAL));
    let mut table = Table { nents: 1, sgl: core::ptr::null_mut() };
    g.import_sgt = &raw mut table;
    assert_eq!(check(&mut g), Err(EINVAL));
    let mut segment = Segment { dma_length: 4095 };
    table.sgl = &raw mut segment;
    assert_eq!(check(&mut g), Err(EINVAL));
    table.nents = 2;
    assert_eq!(check(&mut g), Ok(true));
    table.nents = 0;
    assert_eq!(check(&mut g), Err(EINVAL));
    table.nents = 1;
    segment.dma_length = 4096;
    assert_eq!(check(&mut g), Ok(false));
}
""", runner=partial(run_probe, case_name="drm_imported_framebuffer"))


if __name__ == "__main__":
    unittest.main()
