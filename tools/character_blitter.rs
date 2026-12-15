// SPDX-License-Identifier: MIT
//! GPU-side glyph copies for the Rust character renderer.

use crate::{character_atlas::GlyphAtlas, probe_library::Library};
use std::{
    ffi::{c_int, c_uint, c_void, CStr},
    mem, ptr,
};

type Context = *mut c_void;
type Stream = *mut c_void;
type DeviceAddress = u64;

const HOST: c_int = 1;
const DEVICE: c_int = 2;
const PIXEL_BYTES: usize = size_of::<u32>();

// CUDA_MEMCPY2D for the v2 driver entry points. Offsets and pitches are bytes.
#[repr(C)]
#[derive(Default)]
struct Copy2d {
    src_x: usize,
    src_y: usize,
    src_type: c_int,
    src_host: *const c_void,
    src_device: DeviceAddress,
    src_array: *mut c_void,
    src_pitch: usize,
    dst_x: usize,
    dst_y: usize,
    dst_type: c_int,
    dst_host: *mut c_void,
    dst_device: DeviceAddress,
    dst_array: *mut c_void,
    dst_pitch: usize,
    width_bytes: usize,
    height: usize,
}

const _: () = assert!(size_of::<Copy2d>() == 128);

macro_rules! cuda {
    ($($field:ident : ($($arg:ty),*) = $name:literal;)*) => {
        struct Cuda {
            library: Library,
            $($field: unsafe extern "C" fn($($arg),*) -> c_int,)*
        }

        impl Cuda {
            fn load() -> Result<Self, String> {
                let library = Library::open_path(c"libcuda.so.1", false)?;
                $(let $field = match library.symbol($name) {
                    Ok(symbol) => symbol,
                    Err(error) => {
                        // No CUDA entry point has been called yet.
                        unsafe { library.close() };
                        return Err(error);
                    }
                };)*
                Ok(Self {
                    library,
                    $($field: unsafe {
                        // Each signature matches the named CUDA Driver API entry point.
                        mem::transmute::<*mut c_void, unsafe extern "C" fn($($arg),*) -> c_int>(
                            $field.as_ptr()
                        )
                    },)*
                })
            }
        }
    };
}

cuda! {
    init: (c_uint) = c"cuInit";
    device_by_bus: (*mut c_int, *const std::ffi::c_char) = c"cuDeviceGetByPCIBusId";
    create_context: (*mut Context, c_uint, c_int) = c"cuCtxCreate_v2";
    destroy_context: (Context) = c"cuCtxDestroy_v2";
    create_stream: (*mut Stream, c_uint) = c"cuStreamCreate";
    sync_stream: (Stream) = c"cuStreamSynchronize";
    destroy_stream: (Stream) = c"cuStreamDestroy_v2";
    alloc_pitch: (*mut DeviceAddress, *mut usize, usize, usize, c_uint) = c"cuMemAllocPitch_v2";
    free: (DeviceAddress) = c"cuMemFree_v2";
    fill: (DeviceAddress, usize, c_uint, usize, usize, Stream) = c"cuMemsetD2D32Async";
    copy: (*const Copy2d) = c"cuMemcpy2D_v2";
    copy_async: (*const Copy2d, Stream) = c"cuMemcpy2DAsync_v2";
}

fn check(status: c_int, name: &str) -> Result<(), String> {
    if status == 0 {
        Ok(())
    } else {
        Err(format!("{name} returned CUDA status {status}"))
    }
}

#[derive(Default)]
struct Surface {
    address: DeviceAddress,
    pitch: usize,
}

pub struct CharacterBlitter {
    gpu: Option<Cuda>,
    context: Context,
    stream: Stream,
    atlas_buffer: Surface,
    frame_buffer: Surface,
    atlas: GlyphAtlas,
    frame: [usize; 2],
}

impl CharacterBlitter {
    pub fn open(bdf: &CStr, atlas: GlyphAtlas, frame: [usize; 2]) -> Result<Self, String> {
        let gpu = Cuda::load()?;
        let mut renderer = Self {
            gpu: Some(gpu),
            context: ptr::null_mut(),
            stream: ptr::null_mut(),
            atlas_buffer: Surface::default(),
            frame_buffer: Surface::default(),
            atlas,
            frame,
        };
        let [width, height] = frame;
        if width == 0 || height == 0 || width.checked_mul(height).is_none_or(|n| n > 8192 * 8192) {
            return Err("invalid framebuffer dimensions".into());
        }

        let api = renderer.gpu.as_ref().unwrap();
        let mut device = 0;
        unsafe {
            check((api.init)(0), "initialize CUDA")?;
            check(
                (api.device_by_bus)(&mut device, bdf.as_ptr()),
                "select display GPU",
            )?;
            check(
                (api.create_context)(&mut renderer.context, 0, device),
                "create CUDA context",
            )?;
            check(
                (api.create_stream)(&mut renderer.stream, 1),
                "create blit stream",
            )?;
        }

        let allocate = |surface: &mut Surface, width: usize, height: usize| {
            check(
                unsafe {
                    (api.alloc_pitch)(
                        &mut surface.address,
                        &mut surface.pitch,
                        width * PIXEL_BYTES,
                        height,
                        PIXEL_BYTES as c_uint,
                    )
                },
                "allocate pitched VRAM",
            )
        };
        allocate(
            &mut renderer.atlas_buffer,
            renderer.atlas.width,
            renderer.atlas.height,
        )?;
        allocate(&mut renderer.frame_buffer, width, height)?;

        let atlas = &renderer.atlas;
        let width_bytes = atlas.width * PIXEL_BYTES;
        let upload = Copy2d {
            src_type: HOST,
            src_host: atlas.pixels.as_ptr().cast(),
            src_pitch: width_bytes,
            dst_type: DEVICE,
            dst_device: renderer.atlas_buffer.address,
            dst_pitch: renderer.atlas_buffer.pitch,
            width_bytes,
            height: atlas.height,
            ..Copy2d::default()
        };
        check(unsafe { (api.copy)(&upload) }, "upload glyph atlas")?;
        Ok(renderer)
    }

    pub fn render(
        &self,
        text: &str,
        origin: [usize; 2],
        verify: bool,
    ) -> Result<(Vec<u32>, usize), String> {
        let api = self.gpu.as_ref().unwrap();
        let [width, height] = self.frame;
        let placements = self.atlas.layout(text, self.frame, origin);
        unsafe {
            check(
                (api.fill)(
                    self.frame_buffer.address,
                    self.frame_buffer.pitch,
                    self.atlas.background(),
                    width,
                    height,
                    self.stream,
                ),
                "clear VRAM framebuffer",
            )?;
        }
        let mut copy = Copy2d {
            src_type: DEVICE,
            src_device: self.atlas_buffer.address,
            src_pitch: self.atlas_buffer.pitch,
            dst_type: DEVICE,
            dst_device: self.frame_buffer.address,
            dst_pitch: self.frame_buffer.pitch,
            width_bytes: self.atlas.glyph_width * PIXEL_BYTES,
            height: self.atlas.glyph_height,
            ..Copy2d::default()
        };
        for placement in &placements {
            copy.src_x = placement.source[0] * PIXEL_BYTES;
            copy.src_y = placement.source[1];
            copy.dst_x = placement.destination[0] * PIXEL_BYTES;
            copy.dst_y = placement.destination[1];
            check(
                unsafe { (api.copy_async)(&copy, self.stream) },
                "blit atlas glyph in VRAM",
            )?;
        }
        check(
            unsafe { (api.sync_stream)(self.stream) },
            "complete glyph blits",
        )?;
        let mut pixels = vec![0u32; width * height];
        let readback = Copy2d {
            src_type: DEVICE,
            src_device: self.frame_buffer.address,
            src_pitch: self.frame_buffer.pitch,
            dst_type: HOST,
            dst_host: pixels.as_mut_ptr().cast(),
            dst_pitch: width * PIXEL_BYTES,
            width_bytes: width * PIXEL_BYTES,
            height,
            ..Copy2d::default()
        };
        check(unsafe { (api.copy)(&readback) }, "read back rendered frame")?;
        if verify {
            let mut expected = vec![self.atlas.background(); width * height];
            let glyph_width = self.atlas.glyph_width;
            for blit in &placements {
                for row in 0..self.atlas.glyph_height {
                    let src = (blit.source[1] + row) * self.atlas.width + blit.source[0];
                    let dst = (blit.destination[1] + row) * width + blit.destination[0];
                    expected[dst..dst + glyph_width]
                        .copy_from_slice(&self.atlas.pixels[src..src + glyph_width]);
                }
            }
            if pixels != expected {
                return Err("GPU text frame differs from the glyph atlas".into());
            }
        }
        Ok((pixels, placements.len()))
    }
}

impl Drop for CharacterBlitter {
    fn drop(&mut self) {
        let Some(api) = self.gpu.take() else { return };
        unsafe {
            if !self.stream.is_null() {
                (api.sync_stream)(self.stream);
                (api.destroy_stream)(self.stream);
            }
            for surface in [&self.frame_buffer, &self.atlas_buffer] {
                if surface.address != 0 {
                    (api.free)(surface.address);
                }
            }
            if !self.context.is_null() {
                (api.destroy_context)(self.context);
            }
            api.library.close();
        }
    }
}
