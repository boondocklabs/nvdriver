"""Exercise stock R620 semaphore translation against the native callback policy."""
import unittest

from native_fixture import KERNEL, function, run_rust_case


class VblankSem(unittest.TestCase):
    def test_command_translation_and_callback(self):
        wire = KERNEL / "nvidia-modeset/nvkms_wire.rs"
        rules = (KERNEL.parent / "src/nvidia/src/nvkms/vblank.rs").read_text()
        rules = rules[rules.index("pub const VBLANK_SEM_CONTROL_DATA_SIZE:"):]
        run_rust_case(f'const EINVAL:i32 = -22; #[path="{wire}"] mod wire;\n' + rules + """
fn main() {
    for cmd in 59..=61 {
        assert_eq!(wire::Abi::R620.translate(cmd), Ok(cmd + 2));
        assert_eq!(wire::Abi::R580.translate(cmd), Ok(cmd));
    }
    assert!(vblank_sem_offset_ok(8, 104));
    assert!(!vblank_sem_offset_ok(8, 103));
    assert!(!vblank_sem_offset_ok(1, 104));
    let start = 1u64 << 33;
    assert_eq!(vblank_sem_action(4, 4, 1, start, start), VBLANK_SEM_UPDATE_COUNT);
    assert_eq!(vblank_sem_action(5, 4, 2, start+1, start), VBLANK_SEM_SKIP);
    assert_eq!(vblank_sem_action(5, 4, 2, start+2, start), VBLANK_SEM_RELEASE);
}
""", "modeset_command_translation_and_callback")

    def test_event_controls_follow_580_wire_and_ownership(self):
        src = (KERNEL / "nvidia-modeset/nvkms_controls_native.rs").read_text()
        device = (KERNEL / "nvidia-modeset/nvkms_device_native.rs").read_text()
        self.assertIn("59 => events::notify(file, request)", device)
        self.assertIn("56..=58 | 60..=64 => return display_event_control(file, request)", src)
        run_rust_case("""
type Status<T=()> = Result<T,i32>;
const EINVAL:i32 = -22;
const EOPNOTSUPP:i32 = -95;
struct Request { command:u32, size:u32, words:[u32;6] }
impl Request {
    fn exact(&self,n:u32)->Status { if self.size==n {Ok(())} else {Err(EINVAL)} }
}
fn read_words<const N:usize>(r:&Request)->Status<[u32;N]> {
    assert!(N*4<=r.size as usize);
    Ok(std::array::from_fn(|i|r.words[i]))
}
struct State;
impl State { fn device(&self,d:u32)->Option<()> { (d==1).then_some(()) } }
struct File(bool);
impl File {
    fn with_state<T>(&self, f:impl FnOnce(&mut State)->T)->T {f(&mut State)}
}
fn owner_lock(){}
mod queries {
    use super::*;
    pub fn display_slot(state:&State,d:u32,s:u32)->Status {
        if state.device(d).is_some() && s==2 {Ok(())} else {Err(EINVAL)}
    }
}
mod permissions {
    use super::*;
    pub fn require_sub_owner(_: &State,file:&File,_:u32)->Status {
        if file.0 {Ok(())} else {Err(-1)}
    }
}
""" + function(src, "require_device") + function(src, "require_display")
            + function(src, "display_event_control") + """
fn main() {
    for (command,size) in [(56,12),(57,20),(58,20),(60,328),(61,32),(62,16),(63,16),(64,12)] {
        let mut r = Request { command, size, words:[1,2,0,0,0,0] };
        let owner = File(true);
        let peer = File(false);
        let invalid = Err(EINVAL);
        assert_eq!(display_event_control(&owner,&r), if command>=63 {Ok(())} else {invalid});
        assert_eq!(display_event_control(&peer,&r), if command==64 {Ok(())} else {invalid});
        r.size -= 4;
        assert_eq!(display_event_control(&owner,&r),invalid);
        r.size = size;
        r.words[0] = 0;
        assert_eq!(display_event_control(&owner,&r),invalid);
    }
    let mut r = Request { command:61, size:32, words:[1,2,3,0,1,0] };
    assert_eq!(display_event_control(&File(true),&r),Err(EINVAL));
    r.words[4]=8;
    assert_eq!(display_event_control(&File(true),&r),Err(EOPNOTSUPP));
}
""", "modeset_display_event_controls")

    def test_live_control_lifetime_and_rearm(self):
        root = KERNEL / "nvidia-modeset"
        native = (root / "modeset_vblank_native.rs").read_text()
        controls = (root / "nvkms_controls_native.rs").read_text()
        fixture = (KERNEL.parent / "tests/offline/native_display/vblank.rs").read_text()
        run_rust_case(fixture
                      .replace("// POLICY", f'#[path="{KERNEL.parent}/src/nvidia/src/nvkms/vblank.rs"] mod policy;')
                      .replace("// REGISTRY", f'#[path="{root}/modeset_vblank_sem.rs"] mod semaphore;')
                      .replace("// HEAD", "\n".join(function(native, method, "    ") for method in
                                                 ("rearm", "semaphore_active", "periodic")))
                      .replace("// CONTROL", "pub(super) " + function(controls, "semaphore_control")),
                      "modeset_vblank_semaphore", cfg=("nv_rs_modeset_unified",))
