// SPDX-License-Identifier: MIT
//! Draw overlapping quads and verify every color and depth-test result on readback.

use super::{find_mem_type, vulkan_abi::*};
use std::ptr::null;

// SPIR-V 1.0 vertex shader (glslc --target-env=vulkan1.0 -O):
//   #version 450
//   layout(location = 0) in vec3 inPos;
//   layout(location = 1) in vec3 inColor;
//   layout(location = 0) out vec3 fragColor;
//   void main() {
//       gl_Position = vec4(inPos, 1.0);
//       fragColor = inColor;
//   }
const VERTEX_SPIRV: &[u32] = &[
    0x07230203, 0x00010000, 0x000d000b, 0x0000001f, 0x00000000, 0x00020011, 0x00000001, 0x0006000b,
    0x00000001, 0x4c534c47, 0x6474732e, 0x3035342e, 0x00000000, 0x0003000e, 0x00000000, 0x00000001,
    0x0009000f, 0x00000000, 0x00000004, 0x6e69616d, 0x00000000, 0x0000000d, 0x00000012, 0x0000001c,
    0x0000001d, 0x00030047, 0x0000000b, 0x00000002, 0x00050048, 0x0000000b, 0x00000000, 0x0000000b,
    0x00000000, 0x00050048, 0x0000000b, 0x00000001, 0x0000000b, 0x00000001, 0x00050048, 0x0000000b,
    0x00000002, 0x0000000b, 0x00000003, 0x00050048, 0x0000000b, 0x00000003, 0x0000000b, 0x00000004,
    0x00040047, 0x00000012, 0x0000001e, 0x00000000, 0x00040047, 0x0000001c, 0x0000001e, 0x00000000,
    0x00040047, 0x0000001d, 0x0000001e, 0x00000001, 0x00020013, 0x00000002, 0x00030021, 0x00000003,
    0x00000002, 0x00030016, 0x00000006, 0x00000020, 0x00040017, 0x00000007, 0x00000006, 0x00000004,
    0x00040015, 0x00000008, 0x00000020, 0x00000000, 0x0004002b, 0x00000008, 0x00000009, 0x00000001,
    0x0004001c, 0x0000000a, 0x00000006, 0x00000009, 0x0006001e, 0x0000000b, 0x00000007, 0x00000006,
    0x0000000a, 0x0000000a, 0x00040020, 0x0000000c, 0x00000003, 0x0000000b, 0x0004003b, 0x0000000c,
    0x0000000d, 0x00000003, 0x00040015, 0x0000000e, 0x00000020, 0x00000001, 0x0004002b, 0x0000000e,
    0x0000000f, 0x00000000, 0x00040017, 0x00000010, 0x00000006, 0x00000003, 0x00040020, 0x00000011,
    0x00000001, 0x00000010, 0x0004003b, 0x00000011, 0x00000012, 0x00000001, 0x0004002b, 0x00000006,
    0x00000014, 0x3f800000, 0x00040020, 0x00000019, 0x00000003, 0x00000007, 0x00040020, 0x0000001b,
    0x00000003, 0x00000010, 0x0004003b, 0x0000001b, 0x0000001c, 0x00000003, 0x0004003b, 0x00000011,
    0x0000001d, 0x00000001, 0x00050036, 0x00000002, 0x00000004, 0x00000000, 0x00000003, 0x000200f8,
    0x00000005, 0x0004003d, 0x00000010, 0x00000013, 0x00000012, 0x00050051, 0x00000006, 0x00000015,
    0x00000013, 0x00000000, 0x00050051, 0x00000006, 0x00000016, 0x00000013, 0x00000001, 0x00050051,
    0x00000006, 0x00000017, 0x00000013, 0x00000002, 0x00070050, 0x00000007, 0x00000018, 0x00000015,
    0x00000016, 0x00000017, 0x00000014, 0x00050041, 0x00000019, 0x0000001a, 0x0000000d, 0x0000000f,
    0x0003003e, 0x0000001a, 0x00000018, 0x0004003d, 0x00000010, 0x0000001e, 0x0000001d, 0x0003003e,
    0x0000001c, 0x0000001e, 0x000100fd, 0x00010038,
];

// SPIR-V 1.0 fragment shader (glslc --target-env=vulkan1.0 -O):
//   #version 450
//   layout(location = 0) in vec3 fragColor;
//   layout(location = 0) out vec4 outColor;
//   void main() {
//       outColor = vec4(fragColor, 1.0);
//   }
const FRAGMENT_SPIRV: &[u32] = &[
    0x07230203, 0x00010000, 0x000d000b, 0x00000013, 0x00000000, 0x00020011, 0x00000001, 0x0006000b,
    0x00000001, 0x4c534c47, 0x6474732e, 0x3035342e, 0x00000000, 0x0003000e, 0x00000000, 0x00000001,
    0x0007000f, 0x00000004, 0x00000004, 0x6e69616d, 0x00000000, 0x00000009, 0x0000000c, 0x00030010,
    0x00000004, 0x00000007, 0x00040047, 0x00000009, 0x0000001e, 0x00000000, 0x00040047, 0x0000000c,
    0x0000001e, 0x00000000, 0x00020013, 0x00000002, 0x00030021, 0x00000003, 0x00000002, 0x00030016,
    0x00000006, 0x00000020, 0x00040017, 0x00000007, 0x00000006, 0x00000004, 0x00040020, 0x00000008,
    0x00000003, 0x00000007, 0x0004003b, 0x00000008, 0x00000009, 0x00000003, 0x00040017, 0x0000000a,
    0x00000006, 0x00000003, 0x00040020, 0x0000000b, 0x00000001, 0x0000000a, 0x0004003b, 0x0000000b,
    0x0000000c, 0x00000001, 0x0004002b, 0x00000006, 0x0000000e, 0x3f800000, 0x00050036, 0x00000002,
    0x00000004, 0x00000000, 0x00000003, 0x000200f8, 0x00000005, 0x0004003d, 0x0000000a, 0x0000000d,
    0x0000000c, 0x00050051, 0x00000006, 0x0000000f, 0x0000000d, 0x00000000, 0x00050051, 0x00000006,
    0x00000010, 0x0000000d, 0x00000001, 0x00050051, 0x00000006, 0x00000011, 0x0000000d, 0x00000002,
    0x00070050, 0x00000007, 0x00000012, 0x0000000f, 0x00000010, 0x00000011, 0x0000000e, 0x0003003e,
    0x00000009, 0x00000012, 0x000100fd, 0x00010038,
];

const SIDE: u32 = 64;
pub(super) const IMAGE_BYTES: usize = SIDE as usize * SIDE as usize * 4;
const EXTENT: VkExtent3D = VkExtent3D {
    width: SIDE,
    height: SIDE,
    depth: 1,
};
const AREA: VkRect2D = VkRect2D {
    offset: VkOffset2D { x: 0, y: 0 },
    extent: VkExtent2D {
        width: SIDE,
        height: SIDE,
    },
};

type Vertex = [f32; 6];

// Both triangles in each quad reach exact pixel boundaries. Draw green first,
// then draw red behind it to make depth comparison visible in the overlap.
const VERTICES: [Vertex; 12] = [
    [-0.75, -0.75, 0.25, 0., 1., 0.],
    [0.25, -0.75, 0.25, 0., 1., 0.],
    [0.25, 0.25, 0.25, 0., 1., 0.],
    [-0.75, -0.75, 0.25, 0., 1., 0.],
    [0.25, 0.25, 0.25, 0., 1., 0.],
    [-0.75, 0.25, 0.25, 0., 1., 0.],
    [-0.25, -0.25, 0.75, 1., 0., 0.],
    [0.75, -0.25, 0.75, 1., 0., 0.],
    [0.75, 0.75, 0.75, 1., 0., 0.],
    [-0.25, -0.25, 0.75, 1., 0., 0.],
    [0.75, 0.75, 0.75, 1., 0., 0.],
    [-0.25, 0.75, 0.75, 1., 0., 0.],
];

// The graphics pass borrows the completed compute pass's vertex and staging storage.
const _: () = {
    let compute_bytes = super::N as usize * size_of::<u32>();
    assert!(size_of_val(&VERTICES) <= compute_bytes);
    assert!(compute_bytes <= IMAGE_BYTES);
};

#[derive(Default)]
struct Target {
    image: VkImage,
    memory: VkDeviceMemory,
    view: VkImageView,
}

struct Draw<'a> {
    vk: &'a Vulkan,
    gfx: Graphics,
    device: VkDevice,
    targets: [Target; 2],
    shaders: [VkShaderModule; 2],
    pass: VkRenderPass,
    framebuffer: VkFramebuffer,
    layout: VkPipelineLayout,
    pipeline: VkPipeline,
    pending: bool,
}

impl Drop for Draw<'_> {
    fn drop(&mut self) {
        // The smoke process exits on a failed wait. Never destroy resources
        // that can still be referenced by an in-flight command buffer.
        if self.pending {
            return;
        }
        let dev = self.device;
        // SAFETY: All acquired objects belong to this live device, no command
        // uses them now, and Vulkan permits null handles for these destructors.
        unsafe {
            (self.vk.destroy_pipeline)(dev, self.pipeline, null());
            (self.vk.destroy_pipeline_layout)(dev, self.layout, null());
            for shader in self.shaders {
                (self.vk.destroy_shader_module)(dev, shader, null());
            }
            (self.gfx.destroy_framebuffer)(dev, self.framebuffer, null());
            (self.gfx.destroy_render_pass)(dev, self.pass, null());
            for target in &self.targets {
                (self.gfx.destroy_image_view)(dev, target.view, null());
                (self.gfx.destroy_image)(dev, target.image, null());
                (self.vk.free_memory)(dev, target.memory, null());
            }
        }
    }
}

// Publish handles only after a successful creation. Failed creation need not
// leave a valid or even null handle in the output slot.
macro_rules! acquire {
    ($create:expr, $($arg:expr),+) => {{
        let mut handle = 0;
        vk_check!(($create)($($arg,)+ null(), &mut handle));
        handle
    }};
}

impl Draw<'_> {
    fn images(&mut self, mp: &VkPhysicalDeviceMemoryProperties, depth: u32) -> Result<(), String> {
        let dev = self.device;
        let formats = [
            (
                VK_FORMAT_R8G8B8A8_UNORM,
                VK_IMAGE_ASPECT_COLOR_BIT,
                VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_TRANSFER_SRC_BIT,
            ),
            (
                depth,
                VK_IMAGE_ASPECT_DEPTH_BIT,
                VK_IMAGE_USAGE_DEPTH_STENCIL_ATTACHMENT_BIT,
            ),
        ];
        for (target, (format, aspect, usage)) in self.targets.iter_mut().zip(formats) {
            let image = VkImageCreateInfo {
                sType: VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO,
                imageType: VK_IMAGE_TYPE_2D,
                format,
                extent: EXTENT,
                mipLevels: 1,
                arrayLayers: 1,
                samples: VK_SAMPLE_COUNT_1_BIT,
                tiling: VK_IMAGE_TILING_OPTIMAL,
                usage,
                sharingMode: VK_SHARING_MODE_EXCLUSIVE,
                initialLayout: VK_IMAGE_LAYOUT_UNDEFINED,
                ..Default::default()
            };
            // SAFETY: These are synchronous device calls. The requirements
            // come from this image, and the view is bounded to its single layer.
            unsafe {
                target.image = acquire!(self.gfx.create_image, dev, &image);
                let mut req = VkMemoryRequirements::default();
                (self.gfx.get_image_memory_requirements)(dev, target.image, &mut req);
                let kind =
                    find_mem_type(mp, req.memoryTypeBits, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT);
                if kind == u32::MAX {
                    return Err(format!("Missing memory type for image format {format}"));
                }
                let allocation = VkMemoryAllocateInfo {
                    sType: VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO,
                    allocationSize: req.size,
                    memoryTypeIndex: kind,
                    ..Default::default()
                };
                target.memory = acquire!(self.vk.allocate_memory, dev, &allocation);
                vk_check!((self.gfx.bind_image_memory)(
                    dev,
                    target.image,
                    target.memory,
                    0
                ));
                let view = VkImageViewCreateInfo {
                    sType: VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO,
                    image: target.image,
                    viewType: VK_IMAGE_VIEW_TYPE_2D,
                    format,
                    subresourceRange: VkImageSubresourceRange {
                        aspectMask: aspect,
                        levelCount: 1,
                        layerCount: 1,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                target.view = acquire!(self.gfx.create_image_view, dev, &view);
            }
        }
        Ok(())
    }

    fn render_pass(&mut self, depth: u32) -> Result<(), String> {
        let color = VkAttachmentDescription {
            format: VK_FORMAT_R8G8B8A8_UNORM,
            samples: VK_SAMPLE_COUNT_1_BIT,
            loadOp: VK_ATTACHMENT_LOAD_OP_CLEAR,
            storeOp: VK_ATTACHMENT_STORE_OP_STORE,
            stencilLoadOp: VK_ATTACHMENT_LOAD_OP_DONT_CARE,
            stencilStoreOp: VK_ATTACHMENT_STORE_OP_DONT_CARE,
            initialLayout: VK_IMAGE_LAYOUT_UNDEFINED,
            finalLayout: VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
            ..Default::default()
        };
        let attachments = [
            color,
            VkAttachmentDescription {
                format: depth,
                storeOp: VK_ATTACHMENT_STORE_OP_DONT_CARE,
                finalLayout: VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
                ..color
            },
        ];
        let color_ref = VkAttachmentReference {
            attachment: 0,
            layout: VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
        };
        let depth_ref = VkAttachmentReference {
            attachment: 1,
            layout: VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
        };
        let subpass = VkSubpassDescription {
            pipelineBindPoint: VK_PIPELINE_BIND_POINT_GRAPHICS,
            colorAttachmentCount: 1,
            pColorAttachments: &color_ref,
            pDepthStencilAttachment: &depth_ref,
            ..Default::default()
        };
        let dependencies = [
            VkSubpassDependency {
                srcSubpass: VK_SUBPASS_EXTERNAL,
                dstSubpass: 0,
                srcStageMask: VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT,
                dstStageMask: VK_PIPELINE_STAGE_EARLY_FRAGMENT_TESTS_BIT
                    | VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
                dstAccessMask: VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT
                    | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_READ_BIT
                    | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT,
                ..Default::default()
            },
            VkSubpassDependency {
                srcSubpass: 0,
                dstSubpass: VK_SUBPASS_EXTERNAL,
                srcStageMask: VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
                dstStageMask: VK_PIPELINE_STAGE_TRANSFER_BIT,
                srcAccessMask: VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,
                dstAccessMask: VK_ACCESS_TRANSFER_READ_BIT,
                ..Default::default()
            },
        ];
        let info = VkRenderPassCreateInfo {
            sType: VK_STRUCTURE_TYPE_RENDER_PASS_CREATE_INFO,
            attachmentCount: 2,
            pAttachments: attachments.as_ptr(),
            subpassCount: 1,
            pSubpasses: &subpass,
            dependencyCount: 2,
            pDependencies: dependencies.as_ptr(),
            ..Default::default()
        };
        let views = self.targets.each_ref().map(|target| target.view);
        // SAFETY: The attachments and views describe the two images just
        // allocated. The create calls consume all borrowed data synchronously.
        unsafe {
            self.pass = acquire!(self.gfx.create_render_pass, self.device, &info);
            let fb = VkFramebufferCreateInfo {
                sType: VK_STRUCTURE_TYPE_FRAMEBUFFER_CREATE_INFO,
                renderPass: self.pass,
                attachmentCount: 2,
                pAttachments: views.as_ptr(),
                width: SIDE,
                height: SIDE,
                layers: 1,
                ..Default::default()
            };
            self.framebuffer = acquire!(self.gfx.create_framebuffer, self.device, &fb);
        }
        Ok(())
    }

    fn pipeline(&mut self) -> Result<(), String> {
        let dev = self.device;
        for (shader, code) in self.shaders.iter_mut().zip([VERTEX_SPIRV, FRAGMENT_SPIRV]) {
            let info = VkShaderModuleCreateInfo {
                sType: VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO,
                codeSize: size_of_val(code),
                pCode: code.as_ptr(),
                ..Default::default()
            };
            // SAFETY: Each aligned SPIR-V array is static and codeSize is in bytes.
            *shader = unsafe { acquire!(self.vk.create_shader_module, dev, &info) };
        }
        let stages = [
            (VK_SHADER_STAGE_VERTEX_BIT, self.shaders[0]),
            (VK_SHADER_STAGE_FRAGMENT_BIT, self.shaders[1]),
        ]
        .map(|(stage, module)| VkPipelineShaderStageCreateInfo {
            sType: VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO,
            stage,
            module,
            pName: c"main".as_ptr(),
            ..Default::default()
        });
        let binding = VkVertexInputBindingDescription {
            binding: 0,
            stride: size_of::<Vertex>() as u32,
            inputRate: VK_VERTEX_INPUT_RATE_VERTEX,
        };
        let attrs = [0, 1].map(|location| VkVertexInputAttributeDescription {
            binding: 0,
            location,
            format: VK_FORMAT_R32G32B32_SFLOAT,
            offset: location * size_of::<[f32; 3]>() as u32,
        });
        let input = VkPipelineVertexInputStateCreateInfo {
            sType: VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO,
            vertexBindingDescriptionCount: 1,
            pVertexBindingDescriptions: &binding,
            vertexAttributeDescriptionCount: 2,
            pVertexAttributeDescriptions: attrs.as_ptr(),
            ..Default::default()
        };
        let assembly = VkPipelineInputAssemblyStateCreateInfo {
            sType: VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO,
            topology: VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST,
            ..Default::default()
        };
        let viewport = VkViewport {
            width: SIDE as f32,
            height: SIDE as f32,
            maxDepth: 1.0,
            ..Default::default()
        };
        let viewport_state = VkPipelineViewportStateCreateInfo {
            sType: VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO,
            viewportCount: 1,
            pViewports: &viewport,
            scissorCount: 1,
            pScissors: &AREA,
            ..Default::default()
        };
        let raster = VkPipelineRasterizationStateCreateInfo {
            sType: VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO,
            polygonMode: VK_POLYGON_MODE_FILL,
            cullMode: VK_CULL_MODE_NONE,
            frontFace: VK_FRONT_FACE_COUNTER_CLOCKWISE,
            lineWidth: 1.0,
            ..Default::default()
        };
        let samples = VkPipelineMultisampleStateCreateInfo {
            sType: VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO,
            rasterizationSamples: VK_SAMPLE_COUNT_1_BIT,
            ..Default::default()
        };
        let depth = VkPipelineDepthStencilStateCreateInfo {
            sType: VK_STRUCTURE_TYPE_PIPELINE_DEPTH_STENCIL_STATE_CREATE_INFO,
            depthTestEnable: 1,
            depthWriteEnable: 1,
            depthCompareOp: VK_COMPARE_OP_LESS,
            ..Default::default()
        };
        let color = VkPipelineColorBlendAttachmentState {
            colorWriteMask: VK_COLOR_COMPONENT_RGBA_BITS,
            ..Default::default()
        };
        let blend = VkPipelineColorBlendStateCreateInfo {
            sType: VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO,
            attachmentCount: 1,
            pAttachments: &color,
            ..Default::default()
        };
        let layout = VkPipelineLayoutCreateInfo {
            sType: VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO,
            ..Default::default()
        };
        // SAFETY: Pipeline state outlives the synchronous creation calls. Both
        // shader modules and the render pass belong to this device.
        unsafe {
            self.layout = acquire!(self.vk.create_pipeline_layout, dev, &layout);
            let pipeline = VkGraphicsPipelineCreateInfo {
                sType: VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO,
                stageCount: 2,
                pStages: stages.as_ptr(),
                pVertexInputState: &input,
                pInputAssemblyState: &assembly,
                pViewportState: &viewport_state,
                pRasterizationState: &raster,
                pMultisampleState: &samples,
                pDepthStencilState: &depth,
                pColorBlendState: &blend,
                layout: self.layout,
                renderPass: self.pass,
                basePipelineIndex: -1,
                ..Default::default()
            };
            self.pipeline = acquire!(self.gfx.create_graphics_pipelines, dev, 0, 1, &pipeline);
        }
        Ok(())
    }
}
pub(super) struct Submission {
    pub device: VkDevice,
    pub physical: VkPhysicalDevice,
    pub queue: VkQueue,
    pub command: VkCommandBuffer,
    pub fence: VkFence,
    pub host: VkBuffer,
    pub vertex: VkBuffer,
    pub mapped: *mut u8,
}

/// # Safety
/// All handles must belong to the same live device. The command buffer must
/// be initial, and the fence signaled after the compute workload has completed.
/// The coherent host buffer must map IMAGE_BYTES, and the vertex buffer must
/// hold VERTICES. Both are exclusively available for this pass.
pub(super) unsafe fn run(
    vk: &Vulkan,
    mp: &VkPhysicalDeviceMemoryProperties,
    submission: Submission,
) -> Result<(), String> {
    let Submission {
        device,
        physical,
        queue,
        command,
        fence,
        host,
        vertex,
        mapped,
    } = submission;
    let mut draw = Draw {
        vk,
        gfx: vk.graphics()?,
        device,
        targets: Default::default(),
        shaders: [0; 2],
        pass: 0,
        framebuffer: 0,
        layout: 0,
        pipeline: 0,
        pending: false,
    };
    let mut props = VkFormatProperties::default();
    // SAFETY: The physical device belongs to the caller's Vulkan instance.
    unsafe {
        (draw.gfx.get_physical_device_format_properties)(
            physical,
            VK_FORMAT_D24_UNORM_S8_UINT,
            &mut props,
        );
    }
    let depth = if props.optimalTilingFeatures & VK_FORMAT_FEATURE_DEPTH_STENCIL_ATTACHMENT_BIT != 0
    {
        VK_FORMAT_D24_UNORM_S8_UINT
    } else {
        VK_FORMAT_D32_SFLOAT
    };
    draw.images(mp, depth)?;
    draw.render_pass(depth)?;
    draw.pipeline()?;
    // SAFETY: The caller supplied the signaled fence and exclusively borrowed
    // buffers described above. Draw owns the render targets and pipeline until
    // the submission completes. No host references overlap device writes.
    unsafe {
        mapped.write_bytes(0, IMAGE_BYTES);
        mapped.copy_from_nonoverlapping(VERTICES.as_ptr().cast(), size_of_val(&VERTICES));
        vk_check!((vk.reset_fences)(device, 1, &fence));
        let begin = VkCommandBufferBeginInfo {
            sType: VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO,
            flags: VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT,
            ..Default::default()
        };
        vk_check!((vk.begin_command_buffer)(command, &begin));
        let copy = VkBufferCopy {
            size: size_of_val(&VERTICES) as u64,
            ..Default::default()
        };
        (vk.cmd_copy_buffer)(command, host, vertex, 1, &copy);
        // The host buffer is initially a transfer source and is reused as the
        // destination for readback. Order both that reuse and the vertex fetch.
        let upload = VkMemoryBarrier {
            sType: VK_STRUCTURE_TYPE_MEMORY_BARRIER,
            srcAccessMask: VK_ACCESS_TRANSFER_WRITE_BIT | VK_ACCESS_TRANSFER_READ_BIT,
            dstAccessMask: VK_ACCESS_VERTEX_ATTRIBUTE_READ_BIT | VK_ACCESS_TRANSFER_WRITE_BIT,
            ..Default::default()
        };
        (vk.cmd_pipeline_barrier)(
            command,
            VK_PIPELINE_STAGE_TRANSFER_BIT,
            VK_PIPELINE_STAGE_VERTEX_INPUT_BIT | VK_PIPELINE_STAGE_TRANSFER_BIT,
            0,
            1,
            &upload,
            0,
            null(),
            0,
            null(),
        );
        let clears = [
            VkClearValue {
                color: VkClearColorValue {
                    float32: [16. / 255., 32. / 255., 48. / 255., 1.],
                },
            },
            VkClearValue {
                depthStencil: VkClearDepthStencilValue {
                    depth: 1.,
                    stencil: 0,
                },
            },
        ];
        let pass = VkRenderPassBeginInfo {
            sType: VK_STRUCTURE_TYPE_RENDER_PASS_BEGIN_INFO,
            renderPass: draw.pass,
            framebuffer: draw.framebuffer,
            renderArea: AREA,
            clearValueCount: 2,
            pClearValues: clears.as_ptr(),
            ..Default::default()
        };
        (draw.gfx.cmd_begin_render_pass)(command, &pass, VK_SUBPASS_CONTENTS_INLINE);
        (vk.cmd_bind_pipeline)(command, VK_PIPELINE_BIND_POINT_GRAPHICS, draw.pipeline);
        (draw.gfx.cmd_bind_vertex_buffers)(command, 0, 1, &vertex, &0);
        (draw.gfx.cmd_draw)(command, VERTICES.len() as u32, 1, 0, 0);
        (draw.gfx.cmd_end_render_pass)(command);
        let image = VkBufferImageCopy {
            imageSubresource: VkImageSubresourceLayers {
                aspectMask: VK_IMAGE_ASPECT_COLOR_BIT,
                layerCount: 1,
                ..Default::default()
            },
            imageExtent: EXTENT,
            ..Default::default()
        };
        (draw.gfx.cmd_copy_image_to_buffer)(
            command,
            draw.targets[0].image,
            VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
            host,
            1,
            &image,
        );
        let download = VkMemoryBarrier {
            sType: VK_STRUCTURE_TYPE_MEMORY_BARRIER,
            srcAccessMask: VK_ACCESS_TRANSFER_WRITE_BIT,
            dstAccessMask: VK_ACCESS_HOST_READ_BIT,
            ..Default::default()
        };
        (vk.cmd_pipeline_barrier)(
            command,
            VK_PIPELINE_STAGE_TRANSFER_BIT,
            VK_PIPELINE_STAGE_HOST_BIT,
            0,
            1,
            &download,
            0,
            null(),
            0,
            null(),
        );
        vk_check!((vk.end_command_buffer)(command));
        let submit = VkSubmitInfo {
            sType: VK_STRUCTURE_TYPE_SUBMIT_INFO,
            commandBufferCount: 1,
            pCommandBuffers: &command,
            ..Default::default()
        };
        vk_check!((vk.queue_submit)(queue, 1, &submit, fence));
        draw.pending = true;
        vk_check!((vk.wait_for_fences)(device, 1, &fence, 1, 5_000_000_000));
        draw.pending = false;
        vk_check!((vk.queue_wait_idle)(queue));
        verify(&*mapped.cast::<[u8; IMAGE_BYTES]>(), depth)
    }
}

const BACKGROUND: [u8; 4] = [16, 32, 48, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const RED: [u8; 4] = [255, 0, 0, 255];
const CHECKSUM: u32 = 0x4985_0bc5;

fn verify(bytes: &[u8; IMAGE_BYTES], depth: u32) -> Result<(), String> {
    let mut counts = [0; 4];
    let mut wrong = 0;
    let checksum = bytes.iter().fold(2166136261u32, |acc, &byte| {
        (acc ^ u32::from(byte)).wrapping_mul(16777619)
    });
    for (index, &pixel) in bytes.as_chunks::<4>().0.iter().enumerate() {
        let (x, y) = (index % SIDE as usize, index / SIDE as usize);
        let color = match pixel {
            BACKGROUND => 0,
            GREEN => 1,
            RED => 2,
            _ => 3,
        };
        counts[color] += 1;
        let expected = if (8..40).contains(&x) && (8..40).contains(&y) {
            GREEN
        } else if (24..56).contains(&x) && (24..56).contains(&y) {
            RED
        } else {
            BACKGROUND
        };
        if pixel != expected {
            if wrong < 4 {
                eprintln!("GFX pixel ({x},{y})={pixel:?} want={expected:?}");
            }
            wrong += 1;
        }
    }
    let [bg, green, red, other] = counts;
    if wrong != 0 || checksum != CHECKSUM || counts != [2304, 1024, 768, 0] {
        return Err(format!("VK_GRAPHICS_FAIL bg={bg} green={green} red={red} other={other} pos_bad={wrong} fnv1a=0x{checksum:08x} want_fnv1a=0x{CHECKSUM:08x}"));
    }
    println!("VK_GRAPHICS_OK extent={SIDE}x{SIDE} depth_fmt={depth} bg={bg} green={green} red={red} fnv1a=0x{checksum:08x}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readback_checks_positions_and_depth_even_if_counts_match() {
        let mut pixels = [0; IMAGE_BYTES];
        let side = SIDE as usize;
        for pixel in pixels.chunks_exact_mut(4) {
            pixel.copy_from_slice(&BACKGROUND);
        }
        for (start, color) in [(24, RED), (8, GREEN)] {
            for y in start..start + 32 {
                for x in start..start + 32 {
                    let offset = (y * side + x) * 4;
                    pixels[offset..offset + 4].copy_from_slice(&color);
                }
            }
        }
        verify(&pixels, VK_FORMAT_D24_UNORM_S8_UINT).unwrap();
        // Swap an overlap pixel with a red-only pixel.
        let overlap = (32 * side + 32) * 4;
        let far = (48 * side + 48) * 4;
        for channel in 0..4 {
            pixels.swap(overlap + channel, far + channel);
        }
        assert!(verify(&pixels, VK_FORMAT_D32_SFLOAT)
            .unwrap_err()
            .contains("pos_bad=2"));
    }
}
