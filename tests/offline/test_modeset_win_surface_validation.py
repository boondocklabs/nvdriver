# SPDX-License-Identifier: MIT
"""Exercise native surface metadata, pitch and complete last-row validation."""
import unittest

from native_fixture import KERNEL, run_rust


class WindowSurface(unittest.TestCase):
    def test_imported_layout_and_backing_bounds(self):
        src = (KERNEL / "nvidia-drm/drm_framebuffer_native.rs").read_text()
        policy = src[src.index("#[derive(Clone, Copy)]\npub(super) struct ImportLayout"):
                     src.index("pub(crate) unsafe fn layout(")]
        run_rust("mod native {\n" + policy + """
pub fn test() {
    let mods=std::array::from_fn(|i| (3u64<<56)|i as u64);
    let mut raw=[0u8;28];
    raw[12..16].copy_from_slice(&3u32.to_ne_bytes());
    raw[20..24].copy_from_slice(&12u32.to_ne_bytes());
    let mut import=ImportLayout::decode(&raw);
    let implicit=Layout::resolve(None,Some(import),false,&mods,4096).unwrap();
    assert_eq!((implicit.pitch,implicit.modifier),(768,mods[3]));
    assert_eq!(implicit.extent(1024,2,768),Some(2560));
    assert_eq!(implicit.extent(1024,2,769),None);
    assert_eq!(implicit.extent(1023,2,768),None);
    let explicit=Layout::resolve(Some(0),Some(import),true,&mods,4096).unwrap();
    assert_eq!((explicit.pitch,explicit.modifier),(4096,0));
    assert!(Layout::resolve(None,Some(import),true,&[0;8],64).is_none());
    import.pitch_in_blocks=u32::MAX;
    assert!(Layout::resolve(None,Some(import),true,&mods,64).is_none());
    import.pitch_in_blocks=1;
    import.log2_gobs_y=6;
    assert!(Layout::resolve(None,Some(import),true,&mods,64).is_none());
    import.kind=1;
    assert_eq!(Layout::resolve(None,Some(import),true,&mods,64).unwrap().modifier,0);
    import.kind=2;
    assert!(Layout::resolve(None,Some(import),true,&mods,64).is_none());
    assert_eq!(Layout::resolve(None,None,true,&mods,64).unwrap().modifier,mods[4]);
}
}
fn main() {native::test();}
""")
