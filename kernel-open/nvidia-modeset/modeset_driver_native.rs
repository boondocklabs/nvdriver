// SPDX-License-Identifier: MIT
// One Rust crate for the modeset module. The generated sources retain the
// exported kernel ABI while calling other modeset components directly.

#[path = "../../target/unified-modeset/nvkms_device_native.rs"]
mod nvkms_device_native;
#[path = "../common/trace.rs"]
mod trace;
#[path = "../../target/unified-modeset/modeset_rm_native.rs"]
mod modeset_rm_native;
#[path = "../../target/unified-modeset/modeset_semsurf_native.rs"]
mod modeset_semsurf_native;
#[path = "../../target/unified-modeset/modeset_connectors_native.rs"]
mod modeset_connectors_native;
#[path = "../../target/unified-modeset/modeset_vblank_native.rs"]
mod modeset_vblank_native;
#[path = "../../target/unified-modeset/modeset_hw_commit_native.rs"]
mod modeset_hw_commit_native;

#[path = "../../target/unified-modeset/crc.rs"]
mod crc;

include!("../../target/unified-modeset/modeset_module_native.rs");
