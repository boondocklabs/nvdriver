// SPDX-License-Identifier: MIT
//! Linux 64-bit Vulkan ABI for the calls used by the smoke test.
//! The reserved properties tail provides aligned storage for Vulkan limits and sparse properties.

#![allow(non_snake_case, non_camel_case_types)]

use std::ffi::{c_char, c_int, c_void, CStr};
pub type VkFlags = u32;
pub type VkBool32 = u32;
pub type VkDeviceSize = u64;
pub type VkResult = i32;
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VkInstance_T {
    _unused: [u8; 0],
}
pub type VkInstance = *mut VkInstance_T;
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VkPhysicalDevice_T {
    _unused: [u8; 0],
}
pub type VkPhysicalDevice = *mut VkPhysicalDevice_T;
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VkDevice_T {
    _unused: [u8; 0],
}
pub type VkDevice = *mut VkDevice_T;
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VkQueue_T {
    _unused: [u8; 0],
}
pub type VkQueue = *mut VkQueue_T;
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VkCommandBuffer_T {
    _unused: [u8; 0],
}
pub type VkCommandBuffer = *mut VkCommandBuffer_T;
pub type VkBuffer = u64;
pub type VkDeviceMemory = u64;
pub type VkCommandPool = u64;
pub type VkFence = u64;
pub type VkShaderModule = u64;
pub type VkDescriptorSetLayout = u64;
pub type VkDescriptorPool = u64;
pub type VkDescriptorSet = u64;
pub type VkPipelineLayout = u64;
pub type VkPipeline = u64;
pub type VkPipelineCache = u64;
pub type VkImage = u64;
pub type VkImageView = u64;
pub type VkRenderPass = u64;
pub type VkFramebuffer = u64;
pub const VK_SUCCESS: u32 = 0;
pub const VK_INCOMPLETE: u32 = 5;
pub const VK_STRUCTURE_TYPE_APPLICATION_INFO: u32 = 0;
pub const VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO: u32 = 1;
pub const VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO: u32 = 2;
pub const VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO: u32 = 3;
pub const VK_STRUCTURE_TYPE_SUBMIT_INFO: u32 = 4;
pub const VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO: u32 = 5;
pub const VK_STRUCTURE_TYPE_FENCE_CREATE_INFO: u32 = 8;
pub const VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO: u32 = 12;
pub const VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO: u32 = 16;
pub const VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO: u32 = 18;
pub const VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO: u32 = 29;
pub const VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO: u32 = 30;
pub const VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO: u32 = 32;
pub const VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO: u32 = 33;
pub const VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO: u32 = 34;
pub const VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET: u32 = 35;
pub const VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO: u32 = 39;
pub const VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO: u32 = 40;
pub const VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO: u32 = 42;
pub const VK_STRUCTURE_TYPE_MEMORY_BARRIER: u32 = 46;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2: u32 = 1000059001;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_DRM_PROPERTIES_EXT: u32 = 1000353000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PCI_BUS_INFO_PROPERTIES_EXT: u32 = 1000212000;
pub const VK_API_VERSION_1_3: u32 = (1 << 22) | (3 << 12);
pub const VK_API_VERSION_1_4: u32 = 4210688;
pub const VK_QUEUE_COMPUTE_BIT: u32 = 2;
pub const VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT: u32 = 1;
pub const VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT: u32 = 2;
pub const VK_MEMORY_PROPERTY_HOST_COHERENT_BIT: u32 = 4;
pub const VK_BUFFER_USAGE_TRANSFER_SRC_BIT: u32 = 1;
pub const VK_BUFFER_USAGE_TRANSFER_DST_BIT: u32 = 2;
pub const VK_BUFFER_USAGE_STORAGE_BUFFER_BIT: u32 = 32;
pub const VK_SHARING_MODE_EXCLUSIVE: u32 = 0;
pub const VK_COMMAND_BUFFER_LEVEL_PRIMARY: u32 = 0;
pub const VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT: u32 = 1;
pub const VK_DESCRIPTOR_TYPE_STORAGE_BUFFER: u32 = 7;
pub const VK_SHADER_STAGE_COMPUTE_BIT: u32 = 32;
pub const VK_PIPELINE_BIND_POINT_COMPUTE: u32 = 1;
pub const VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT: u32 = 2048;
pub const VK_PIPELINE_STAGE_TRANSFER_BIT: u32 = 4096;
pub const VK_PIPELINE_STAGE_HOST_BIT: u32 = 16384;
pub const VK_ACCESS_SHADER_READ_BIT: u32 = 32;
pub const VK_ACCESS_SHADER_WRITE_BIT: u32 = 64;
pub const VK_ACCESS_TRANSFER_READ_BIT: u32 = 2048;
pub const VK_ACCESS_TRANSFER_WRITE_BIT: u32 = 4096;
pub const VK_ACCESS_HOST_READ_BIT: u32 = 8192;
pub const VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO: u32 = 14;
pub const VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO: u32 = 15;
pub const VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO: u32 = 19;
pub const VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO: u32 = 20;
pub const VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO: u32 = 22;
pub const VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO: u32 = 23;
pub const VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO: u32 = 24;
pub const VK_STRUCTURE_TYPE_PIPELINE_DEPTH_STENCIL_STATE_CREATE_INFO: u32 = 25;
pub const VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO: u32 = 26;
pub const VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO: u32 = 28;
pub const VK_STRUCTURE_TYPE_FRAMEBUFFER_CREATE_INFO: u32 = 37;
pub const VK_STRUCTURE_TYPE_RENDER_PASS_CREATE_INFO: u32 = 38;
pub const VK_STRUCTURE_TYPE_RENDER_PASS_BEGIN_INFO: u32 = 43;
pub const VK_QUEUE_GRAPHICS_BIT: u32 = 0x1;
pub const VK_BUFFER_USAGE_VERTEX_BUFFER_BIT: u32 = 0x80;
pub const VK_SHADER_STAGE_VERTEX_BIT: u32 = 0x1;
pub const VK_SHADER_STAGE_FRAGMENT_BIT: u32 = 0x10;
pub const VK_PIPELINE_BIND_POINT_GRAPHICS: u32 = 0;
pub const VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT: u32 = 0x1;
pub const VK_PIPELINE_STAGE_VERTEX_INPUT_BIT: u32 = 0x4;
pub const VK_PIPELINE_STAGE_EARLY_FRAGMENT_TESTS_BIT: u32 = 0x100;
pub const VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT: u32 = 0x400;
pub const VK_ACCESS_VERTEX_ATTRIBUTE_READ_BIT: u32 = 0x4;
pub const VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT: u32 = 0x100;
pub const VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_READ_BIT: u32 = 0x200;
pub const VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT: u32 = 0x400;
pub const VK_FORMAT_R8G8B8A8_UNORM: u32 = 37;
pub const VK_FORMAT_R32G32B32_SFLOAT: u32 = 106;
pub const VK_FORMAT_D32_SFLOAT: u32 = 126;
pub const VK_FORMAT_D24_UNORM_S8_UINT: u32 = 129;
pub const VK_FORMAT_FEATURE_DEPTH_STENCIL_ATTACHMENT_BIT: u32 = 0x200;
pub const VK_IMAGE_TYPE_2D: u32 = 1;
pub const VK_IMAGE_VIEW_TYPE_2D: u32 = 1;
pub const VK_IMAGE_TILING_OPTIMAL: u32 = 0;
pub const VK_SAMPLE_COUNT_1_BIT: u32 = 0x1;
pub const VK_IMAGE_USAGE_TRANSFER_SRC_BIT: u32 = 0x1;
pub const VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT: u32 = 0x10;
pub const VK_IMAGE_USAGE_DEPTH_STENCIL_ATTACHMENT_BIT: u32 = 0x20;
pub const VK_IMAGE_ASPECT_COLOR_BIT: u32 = 0x1;
pub const VK_IMAGE_ASPECT_DEPTH_BIT: u32 = 0x2;
pub const VK_IMAGE_LAYOUT_UNDEFINED: u32 = 0;
pub const VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL: u32 = 2;
pub const VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL: u32 = 3;
pub const VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL: u32 = 6;
pub const VK_ATTACHMENT_LOAD_OP_CLEAR: u32 = 1;
pub const VK_ATTACHMENT_LOAD_OP_DONT_CARE: u32 = 2;
pub const VK_ATTACHMENT_STORE_OP_STORE: u32 = 0;
pub const VK_ATTACHMENT_STORE_OP_DONT_CARE: u32 = 1;
pub const VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST: u32 = 3;
pub const VK_POLYGON_MODE_FILL: u32 = 0;
pub const VK_CULL_MODE_NONE: u32 = 0;
pub const VK_FRONT_FACE_COUNTER_CLOCKWISE: u32 = 0;
pub const VK_COMPARE_OP_LESS: u32 = 1;
pub const VK_VERTEX_INPUT_RATE_VERTEX: u32 = 0;
pub const VK_COLOR_COMPONENT_RGBA_BITS: u32 = 0xf;
pub const VK_SUBPASS_CONTENTS_INLINE: u32 = 0;
pub const VK_SUBPASS_EXTERNAL: u32 = 0xffffffff;
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VkApplicationInfo {
    pub sType: u32,
    pub pNext: *const c_void,
    pub pApplicationName: *const c_char,
    pub applicationVersion: u32,
    pub pEngineName: *const c_char,
    pub engineVersion: u32,
    pub apiVersion: u32,
}
impl Default for VkApplicationInfo {
    fn default() -> Self {
        let mut s = ::std::mem::MaybeUninit::<Self>::uninit();
        unsafe {
            ::std::ptr::write_bytes(s.as_mut_ptr(), 0, 1);
            s.assume_init()
        }
    }
}
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VkInstanceCreateInfo {
    pub sType: u32,
    pub pNext: *const c_void,
    pub flags: VkFlags,
    pub pApplicationInfo: *const VkApplicationInfo,
    pub enabledLayerCount: u32,
    pub ppEnabledLayerNames: *const *const c_char,
    pub enabledExtensionCount: u32,
    pub ppEnabledExtensionNames: *const *const c_char,
}
impl Default for VkInstanceCreateInfo {
    fn default() -> Self {
        let mut s = ::std::mem::MaybeUninit::<Self>::uninit();
        unsafe {
            ::std::ptr::write_bytes(s.as_mut_ptr(), 0, 1);
            s.assume_init()
        }
    }
}
#[repr(C, align(8))]
#[derive(Debug, Copy, Clone)]
pub struct VkPhysicalDeviceProperties {
    pub apiVersion: u32,
    pub driverVersion: u32,
    pub vendorID: u32,
    pub deviceID: u32,
    pub deviceType: u32,
    pub deviceName: [c_char; 256usize],
    pub pipelineCacheUUID: [u8; 16usize],
    pub pad: [u8; 1024usize],
}
impl Default for VkPhysicalDeviceProperties {
    fn default() -> Self {
        let mut s = ::std::mem::MaybeUninit::<Self>::uninit();
        unsafe {
            ::std::ptr::write_bytes(s.as_mut_ptr(), 0, 1);
            s.assume_init()
        }
    }
}
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VkPhysicalDeviceDrmPropertiesEXT {
    pub sType: u32,
    pub pNext: *mut c_void,
    pub hasPrimary: VkBool32,
    pub hasRender: VkBool32,
    pub primaryMajor: i64,
    pub primaryMinor: i64,
    pub renderMajor: i64,
    pub renderMinor: i64,
}
#[repr(C)]
#[derive(Debug, Copy, Clone, Default)]
pub struct VkPhysicalDevicePCIBusInfoPropertiesEXT {
    pub sType: u32,
    pub pNext: *mut c_void,
    pub pciDomain: u32,
    pub pciBus: u32,
    pub pciDevice: u32,
    pub pciFunction: u32,
}
#[repr(C)]
#[derive(Copy, Clone)]
pub struct VkExtensionProperties {
    pub extensionName: [i8; 256],
    pub specVersion: u32,
}
impl Default for VkExtensionProperties {
    fn default() -> Self { Self { extensionName: [0; 256], specVersion: 0 } }
}
impl Default for VkPhysicalDeviceDrmPropertiesEXT {
    fn default() -> Self {
        let mut s = ::std::mem::MaybeUninit::<Self>::uninit();
        unsafe {
            ::std::ptr::write_bytes(s.as_mut_ptr(), 0, 1);
            s.assume_init()
        }
    }
}
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VkPhysicalDeviceProperties2 {
    pub sType: u32,
    pub pNext: *mut c_void,
    pub properties: VkPhysicalDeviceProperties,
}
impl Default for VkPhysicalDeviceProperties2 {
    fn default() -> Self {
        let mut s = ::std::mem::MaybeUninit::<Self>::uninit();
        unsafe {
            ::std::ptr::write_bytes(s.as_mut_ptr(), 0, 1);
            s.assume_init()
        }
    }
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkQueueFamilyProperties {
    pub queueFlags: VkFlags,
    pub queueCount: u32,
    pub timestampValidBits: u32,
    pub minImageTransferGranularity: [u32; 3usize],
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkMemoryType {
    pub propertyFlags: VkFlags,
    pub heapIndex: u32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkMemoryHeap {
    pub size: VkDeviceSize,
    pub flags: VkFlags,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkPhysicalDeviceMemoryProperties {
    pub memoryTypeCount: u32,
    pub memoryTypes: [VkMemoryType; 32usize],
    pub memoryHeapCount: u32,
    pub memoryHeaps: [VkMemoryHeap; 16usize],
}
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VkDeviceQueueCreateInfo {
    pub sType: u32,
    pub pNext: *const c_void,
    pub flags: VkFlags,
    pub queueFamilyIndex: u32,
    pub queueCount: u32,
    pub pQueuePriorities: *const f32,
}
impl Default for VkDeviceQueueCreateInfo {
    fn default() -> Self {
        let mut s = ::std::mem::MaybeUninit::<Self>::uninit();
        unsafe {
            ::std::ptr::write_bytes(s.as_mut_ptr(), 0, 1);
            s.assume_init()
        }
    }
}
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VkDeviceCreateInfo {
    pub sType: u32,
    pub pNext: *const c_void,
    pub flags: VkFlags,
    pub queueCreateInfoCount: u32,
    pub pQueueCreateInfos: *const VkDeviceQueueCreateInfo,
    pub enabledLayerCount: u32,
    pub ppEnabledLayerNames: *const *const c_char,
    pub enabledExtensionCount: u32,
    pub ppEnabledExtensionNames: *const *const c_char,
    pub pEnabledFeatures: *const c_void,
}
impl Default for VkDeviceCreateInfo {
    fn default() -> Self {
        let mut s = ::std::mem::MaybeUninit::<Self>::uninit();
        unsafe {
            ::std::ptr::write_bytes(s.as_mut_ptr(), 0, 1);
            s.assume_init()
        }
    }
}
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VkBufferCreateInfo {
    pub sType: u32,
    pub pNext: *const c_void,
    pub flags: VkFlags,
    pub size: VkDeviceSize,
    pub usage: VkFlags,
    pub sharingMode: u32,
    pub queueFamilyIndexCount: u32,
    pub pQueueFamilyIndices: *const u32,
}
impl Default for VkBufferCreateInfo {
    fn default() -> Self {
        let mut s = ::std::mem::MaybeUninit::<Self>::uninit();
        unsafe {
            ::std::ptr::write_bytes(s.as_mut_ptr(), 0, 1);
            s.assume_init()
        }
    }
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkMemoryRequirements {
    pub size: VkDeviceSize,
    pub alignment: VkDeviceSize,
    pub memoryTypeBits: u32,
}
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VkMemoryAllocateInfo {
    pub sType: u32,
    pub pNext: *const c_void,
    pub allocationSize: VkDeviceSize,
    pub memoryTypeIndex: u32,
}
impl Default for VkMemoryAllocateInfo {
    fn default() -> Self {
        let mut s = ::std::mem::MaybeUninit::<Self>::uninit();
        unsafe {
            ::std::ptr::write_bytes(s.as_mut_ptr(), 0, 1);
            s.assume_init()
        }
    }
}
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VkCommandPoolCreateInfo {
    pub sType: u32,
    pub pNext: *const c_void,
    pub flags: VkFlags,
    pub queueFamilyIndex: u32,
}
impl Default for VkCommandPoolCreateInfo {
    fn default() -> Self {
        let mut s = ::std::mem::MaybeUninit::<Self>::uninit();
        unsafe {
            ::std::ptr::write_bytes(s.as_mut_ptr(), 0, 1);
            s.assume_init()
        }
    }
}
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VkCommandBufferAllocateInfo {
    pub sType: u32,
    pub pNext: *const c_void,
    pub commandPool: VkCommandPool,
    pub level: u32,
    pub commandBufferCount: u32,
}
impl Default for VkCommandBufferAllocateInfo {
    fn default() -> Self {
        let mut s = ::std::mem::MaybeUninit::<Self>::uninit();
        unsafe {
            ::std::ptr::write_bytes(s.as_mut_ptr(), 0, 1);
            s.assume_init()
        }
    }
}
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VkCommandBufferBeginInfo {
    pub sType: u32,
    pub pNext: *const c_void,
    pub flags: VkFlags,
    pub pInheritanceInfo: *const c_void,
}
impl Default for VkCommandBufferBeginInfo {
    fn default() -> Self {
        let mut s = ::std::mem::MaybeUninit::<Self>::uninit();
        unsafe {
            ::std::ptr::write_bytes(s.as_mut_ptr(), 0, 1);
            s.assume_init()
        }
    }
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkBufferCopy {
    pub srcOffset: VkDeviceSize,
    pub dstOffset: VkDeviceSize,
    pub size: VkDeviceSize,
}
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VkMemoryBarrier {
    pub sType: u32,
    pub pNext: *const c_void,
    pub srcAccessMask: VkFlags,
    pub dstAccessMask: VkFlags,
}
impl Default for VkMemoryBarrier {
    fn default() -> Self {
        let mut s = ::std::mem::MaybeUninit::<Self>::uninit();
        unsafe {
            ::std::ptr::write_bytes(s.as_mut_ptr(), 0, 1);
            s.assume_init()
        }
    }
}
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VkSubmitInfo {
    pub sType: u32,
    pub pNext: *const c_void,
    pub waitSemaphoreCount: u32,
    pub pWaitSemaphores: *const u64,
    pub pWaitDstStageMask: *const VkFlags,
    pub commandBufferCount: u32,
    pub pCommandBuffers: *const VkCommandBuffer,
    pub signalSemaphoreCount: u32,
    pub pSignalSemaphores: *const u64,
}
impl Default for VkSubmitInfo {
    fn default() -> Self {
        let mut s = ::std::mem::MaybeUninit::<Self>::uninit();
        unsafe {
            ::std::ptr::write_bytes(s.as_mut_ptr(), 0, 1);
            s.assume_init()
        }
    }
}
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VkFenceCreateInfo {
    pub sType: u32,
    pub pNext: *const c_void,
    pub flags: VkFlags,
}
impl Default for VkFenceCreateInfo {
    fn default() -> Self {
        let mut s = ::std::mem::MaybeUninit::<Self>::uninit();
        unsafe {
            ::std::ptr::write_bytes(s.as_mut_ptr(), 0, 1);
            s.assume_init()
        }
    }
}
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VkShaderModuleCreateInfo {
    pub sType: u32,
    pub pNext: *const c_void,
    pub flags: VkFlags,
    pub codeSize: usize,
    pub pCode: *const u32,
}
impl Default for VkShaderModuleCreateInfo {
    fn default() -> Self {
        let mut s = ::std::mem::MaybeUninit::<Self>::uninit();
        unsafe {
            ::std::ptr::write_bytes(s.as_mut_ptr(), 0, 1);
            s.assume_init()
        }
    }
}
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VkDescriptorSetLayoutBinding {
    pub binding: u32,
    pub descriptorType: u32,
    pub descriptorCount: u32,
    pub stageFlags: VkFlags,
    pub pImmutableSamplers: *const u64,
}
impl Default for VkDescriptorSetLayoutBinding {
    fn default() -> Self {
        let mut s = ::std::mem::MaybeUninit::<Self>::uninit();
        unsafe {
            ::std::ptr::write_bytes(s.as_mut_ptr(), 0, 1);
            s.assume_init()
        }
    }
}
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VkDescriptorSetLayoutCreateInfo {
    pub sType: u32,
    pub pNext: *const c_void,
    pub flags: VkFlags,
    pub bindingCount: u32,
    pub pBindings: *const VkDescriptorSetLayoutBinding,
}
impl Default for VkDescriptorSetLayoutCreateInfo {
    fn default() -> Self {
        let mut s = ::std::mem::MaybeUninit::<Self>::uninit();
        unsafe {
            ::std::ptr::write_bytes(s.as_mut_ptr(), 0, 1);
            s.assume_init()
        }
    }
}
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VkPipelineLayoutCreateInfo {
    pub sType: u32,
    pub pNext: *const c_void,
    pub flags: VkFlags,
    pub setLayoutCount: u32,
    pub pSetLayouts: *const VkDescriptorSetLayout,
    pub pushConstantRangeCount: u32,
    pub pPushConstantRanges: *const c_void,
}
impl Default for VkPipelineLayoutCreateInfo {
    fn default() -> Self {
        let mut s = ::std::mem::MaybeUninit::<Self>::uninit();
        unsafe {
            ::std::ptr::write_bytes(s.as_mut_ptr(), 0, 1);
            s.assume_init()
        }
    }
}
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VkPipelineShaderStageCreateInfo {
    pub sType: u32,
    pub pNext: *const c_void,
    pub flags: VkFlags,
    pub stage: VkFlags,
    pub module: VkShaderModule,
    pub pName: *const c_char,
    pub pSpecializationInfo: *const c_void,
}
impl Default for VkPipelineShaderStageCreateInfo {
    fn default() -> Self {
        let mut s = ::std::mem::MaybeUninit::<Self>::uninit();
        unsafe {
            ::std::ptr::write_bytes(s.as_mut_ptr(), 0, 1);
            s.assume_init()
        }
    }
}
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VkComputePipelineCreateInfo {
    pub sType: u32,
    pub pNext: *const c_void,
    pub flags: VkFlags,
    pub stage: VkPipelineShaderStageCreateInfo,
    pub layout: VkPipelineLayout,
    pub basePipelineHandle: VkPipeline,
    pub basePipelineIndex: i32,
}
impl Default for VkComputePipelineCreateInfo {
    fn default() -> Self {
        let mut s = ::std::mem::MaybeUninit::<Self>::uninit();
        unsafe {
            ::std::ptr::write_bytes(s.as_mut_ptr(), 0, 1);
            s.assume_init()
        }
    }
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkDescriptorPoolSize {
    pub type_: u32,
    pub descriptorCount: u32,
}
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VkDescriptorPoolCreateInfo {
    pub sType: u32,
    pub pNext: *const c_void,
    pub flags: VkFlags,
    pub maxSets: u32,
    pub poolSizeCount: u32,
    pub pPoolSizes: *const VkDescriptorPoolSize,
}
impl Default for VkDescriptorPoolCreateInfo {
    fn default() -> Self {
        let mut s = ::std::mem::MaybeUninit::<Self>::uninit();
        unsafe {
            ::std::ptr::write_bytes(s.as_mut_ptr(), 0, 1);
            s.assume_init()
        }
    }
}
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VkDescriptorSetAllocateInfo {
    pub sType: u32,
    pub pNext: *const c_void,
    pub descriptorPool: VkDescriptorPool,
    pub descriptorSetCount: u32,
    pub pSetLayouts: *const VkDescriptorSetLayout,
}
impl Default for VkDescriptorSetAllocateInfo {
    fn default() -> Self {
        let mut s = ::std::mem::MaybeUninit::<Self>::uninit();
        unsafe {
            ::std::ptr::write_bytes(s.as_mut_ptr(), 0, 1);
            s.assume_init()
        }
    }
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkDescriptorBufferInfo {
    pub buffer: VkBuffer,
    pub offset: VkDeviceSize,
    pub range: VkDeviceSize,
}
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VkWriteDescriptorSet {
    pub sType: u32,
    pub pNext: *const c_void,
    pub dstSet: VkDescriptorSet,
    pub dstBinding: u32,
    pub dstArrayElement: u32,
    pub descriptorCount: u32,
    pub descriptorType: u32,
    pub pImageInfo: *const c_void,
    pub pBufferInfo: *const VkDescriptorBufferInfo,
    pub pTexelBufferView: *const u64,
}
impl Default for VkWriteDescriptorSet {
    fn default() -> Self {
        let mut s = ::std::mem::MaybeUninit::<Self>::uninit();
        unsafe {
            ::std::ptr::write_bytes(s.as_mut_ptr(), 0, 1);
            s.assume_init()
        }
    }
}
#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    fn dlerror() -> *const c_char;
    fn dlclose(handle: *mut c_void) -> c_int;
}

// Vulkan 1.0 graphics pipeline records used by the color/depth readback.
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkFormatProperties {
    pub linearTilingFeatures: VkFlags,
    pub optimalTilingFeatures: VkFlags,
    pub bufferFeatures: VkFlags,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkExtent3D {
    pub width: u32,
    pub height: u32,
    pub depth: u32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkExtent2D {
    pub width: u32,
    pub height: u32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkOffset2D {
    pub x: i32,
    pub y: i32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkOffset3D {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkRect2D {
    pub offset: VkOffset2D,
    pub extent: VkExtent2D,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkViewport {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub minDepth: f32,
    pub maxDepth: f32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkImageCreateInfo {
    pub sType: u32,
    pub pNext: *const c_void,
    pub flags: VkFlags,
    pub imageType: u32,
    pub format: u32,
    pub extent: VkExtent3D,
    pub mipLevels: u32,
    pub arrayLayers: u32,
    pub samples: u32,
    pub tiling: u32,
    pub usage: VkFlags,
    pub sharingMode: u32,
    pub queueFamilyIndexCount: u32,
    pub pQueueFamilyIndices: *const u32,
    pub initialLayout: u32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkComponentMapping {
    pub r: u32,
    pub g: u32,
    pub b: u32,
    pub a: u32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkImageSubresourceRange {
    pub aspectMask: VkFlags,
    pub baseMipLevel: u32,
    pub levelCount: u32,
    pub baseArrayLayer: u32,
    pub layerCount: u32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkImageViewCreateInfo {
    pub sType: u32,
    pub pNext: *const c_void,
    pub flags: VkFlags,
    pub image: VkImage,
    pub viewType: u32,
    pub format: u32,
    pub components: VkComponentMapping,
    pub subresourceRange: VkImageSubresourceRange,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkImageSubresourceLayers {
    pub aspectMask: VkFlags,
    pub mipLevel: u32,
    pub baseArrayLayer: u32,
    pub layerCount: u32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkBufferImageCopy {
    pub bufferOffset: VkDeviceSize,
    pub bufferRowLength: u32,
    pub bufferImageHeight: u32,
    pub imageSubresource: VkImageSubresourceLayers,
    pub imageOffset: VkOffset3D,
    pub imageExtent: VkExtent3D,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkAttachmentDescription {
    pub flags: VkFlags,
    pub format: u32,
    pub samples: u32,
    pub loadOp: u32,
    pub storeOp: u32,
    pub stencilLoadOp: u32,
    pub stencilStoreOp: u32,
    pub initialLayout: u32,
    pub finalLayout: u32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkAttachmentReference {
    pub attachment: u32,
    pub layout: u32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkSubpassDescription {
    pub flags: VkFlags,
    pub pipelineBindPoint: u32,
    pub inputAttachmentCount: u32,
    pub pInputAttachments: *const VkAttachmentReference,
    pub colorAttachmentCount: u32,
    pub pColorAttachments: *const VkAttachmentReference,
    pub pResolveAttachments: *const VkAttachmentReference,
    pub pDepthStencilAttachment: *const VkAttachmentReference,
    pub preserveAttachmentCount: u32,
    pub pPreserveAttachments: *const u32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkSubpassDependency {
    pub srcSubpass: u32,
    pub dstSubpass: u32,
    pub srcStageMask: VkFlags,
    pub dstStageMask: VkFlags,
    pub srcAccessMask: VkFlags,
    pub dstAccessMask: VkFlags,
    pub dependencyFlags: VkFlags,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkRenderPassCreateInfo {
    pub sType: u32,
    pub pNext: *const c_void,
    pub flags: VkFlags,
    pub attachmentCount: u32,
    pub pAttachments: *const VkAttachmentDescription,
    pub subpassCount: u32,
    pub pSubpasses: *const VkSubpassDescription,
    pub dependencyCount: u32,
    pub pDependencies: *const VkSubpassDependency,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkFramebufferCreateInfo {
    pub sType: u32,
    pub pNext: *const c_void,
    pub flags: VkFlags,
    pub renderPass: VkRenderPass,
    pub attachmentCount: u32,
    pub pAttachments: *const VkImageView,
    pub width: u32,
    pub height: u32,
    pub layers: u32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkVertexInputBindingDescription {
    pub binding: u32,
    pub stride: u32,
    pub inputRate: u32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkVertexInputAttributeDescription {
    pub location: u32,
    pub binding: u32,
    pub format: u32,
    pub offset: u32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkPipelineVertexInputStateCreateInfo {
    pub sType: u32,
    pub pNext: *const c_void,
    pub flags: VkFlags,
    pub vertexBindingDescriptionCount: u32,
    pub pVertexBindingDescriptions: *const VkVertexInputBindingDescription,
    pub vertexAttributeDescriptionCount: u32,
    pub pVertexAttributeDescriptions: *const VkVertexInputAttributeDescription,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkPipelineInputAssemblyStateCreateInfo {
    pub sType: u32,
    pub pNext: *const c_void,
    pub flags: VkFlags,
    pub topology: u32,
    pub primitiveRestartEnable: VkBool32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkPipelineViewportStateCreateInfo {
    pub sType: u32,
    pub pNext: *const c_void,
    pub flags: VkFlags,
    pub viewportCount: u32,
    pub pViewports: *const VkViewport,
    pub scissorCount: u32,
    pub pScissors: *const VkRect2D,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkPipelineRasterizationStateCreateInfo {
    pub sType: u32,
    pub pNext: *const c_void,
    pub flags: VkFlags,
    pub depthClampEnable: VkBool32,
    pub rasterizerDiscardEnable: VkBool32,
    pub polygonMode: u32,
    pub cullMode: VkFlags,
    pub frontFace: u32,
    pub depthBiasEnable: VkBool32,
    pub depthBiasConstantFactor: f32,
    pub depthBiasClamp: f32,
    pub depthBiasSlopeFactor: f32,
    pub lineWidth: f32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkPipelineMultisampleStateCreateInfo {
    pub sType: u32,
    pub pNext: *const c_void,
    pub flags: VkFlags,
    pub rasterizationSamples: u32,
    pub sampleShadingEnable: VkBool32,
    pub minSampleShading: f32,
    pub pSampleMask: *const u32,
    pub alphaToCoverageEnable: VkBool32,
    pub alphaToOneEnable: VkBool32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkStencilOpState {
    pub failOp: u32,
    pub passOp: u32,
    pub depthFailOp: u32,
    pub compareOp: u32,
    pub compareMask: u32,
    pub writeMask: u32,
    pub reference: u32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkPipelineDepthStencilStateCreateInfo {
    pub sType: u32,
    pub pNext: *const c_void,
    pub flags: VkFlags,
    pub depthTestEnable: VkBool32,
    pub depthWriteEnable: VkBool32,
    pub depthCompareOp: u32,
    pub depthBoundsTestEnable: VkBool32,
    pub stencilTestEnable: VkBool32,
    pub front: VkStencilOpState,
    pub back: VkStencilOpState,
    pub minDepthBounds: f32,
    pub maxDepthBounds: f32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkPipelineColorBlendAttachmentState {
    pub blendEnable: VkBool32,
    pub srcColorBlendFactor: u32,
    pub dstColorBlendFactor: u32,
    pub colorBlendOp: u32,
    pub srcAlphaBlendFactor: u32,
    pub dstAlphaBlendFactor: u32,
    pub alphaBlendOp: u32,
    pub colorWriteMask: VkFlags,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkPipelineColorBlendStateCreateInfo {
    pub sType: u32,
    pub pNext: *const c_void,
    pub flags: VkFlags,
    pub logicOpEnable: VkBool32,
    pub logicOp: u32,
    pub attachmentCount: u32,
    pub pAttachments: *const VkPipelineColorBlendAttachmentState,
    pub blendConstants: [f32; 4usize],
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkGraphicsPipelineCreateInfo {
    pub sType: u32,
    pub pNext: *const c_void,
    pub flags: VkFlags,
    pub stageCount: u32,
    pub pStages: *const VkPipelineShaderStageCreateInfo,
    pub pVertexInputState: *const VkPipelineVertexInputStateCreateInfo,
    pub pInputAssemblyState: *const VkPipelineInputAssemblyStateCreateInfo,
    pub pTessellationState: *const c_void,
    pub pViewportState: *const VkPipelineViewportStateCreateInfo,
    pub pRasterizationState: *const VkPipelineRasterizationStateCreateInfo,
    pub pMultisampleState: *const VkPipelineMultisampleStateCreateInfo,
    pub pDepthStencilState: *const VkPipelineDepthStencilStateCreateInfo,
    pub pColorBlendState: *const VkPipelineColorBlendStateCreateInfo,
    pub pDynamicState: *const c_void,
    pub layout: VkPipelineLayout,
    pub renderPass: VkRenderPass,
    pub subpass: u32,
    pub basePipelineHandle: VkPipeline,
    pub basePipelineIndex: i32,
}
#[repr(C)]
#[derive(Copy, Clone)]
pub union VkClearColorValue {
    pub float32: [f32; 4usize],
    pub int32: [i32; 4usize],
    pub uint32: [u32; 4usize],
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkClearDepthStencilValue {
    pub depth: f32,
    pub stencil: u32,
}
#[repr(C)]
#[derive(Copy, Clone)]
pub union VkClearValue {
    pub color: VkClearColorValue,
    pub depthStencil: VkClearDepthStencilValue,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct VkRenderPassBeginInfo {
    pub sType: u32,
    pub pNext: *const c_void,
    pub renderPass: VkRenderPass,
    pub framebuffer: VkFramebuffer,
    pub renderArea: VkRect2D,
    pub clearValueCount: u32,
    pub pClearValues: *const VkClearValue,
}

struct Library(*mut c_void);

impl Drop for Library {
    fn drop(&mut self) {
        unsafe { dlclose(self.0) };
    }
}

pub struct Vulkan {
    _library: Library,
    pub enumerate_instance_version: unsafe extern "C" fn(*mut u32) -> VkResult,
    pub create_instance: unsafe extern "C" fn(
        *const VkInstanceCreateInfo,
        *const ::std::os::raw::c_void,
        *mut VkInstance,
    ) -> VkResult,
    pub destroy_instance: unsafe extern "C" fn(VkInstance, *const ::std::os::raw::c_void),
    pub enumerate_physical_devices:
        unsafe extern "C" fn(VkInstance, *mut u32, *mut VkPhysicalDevice) -> VkResult,
    pub enumerate_device_extension_properties:
        unsafe extern "C" fn(VkPhysicalDevice, *const i8, *mut u32, *mut VkExtensionProperties) -> VkResult,
    pub get_physical_device_properties2:
        Option<unsafe extern "C" fn(VkPhysicalDevice, *mut VkPhysicalDeviceProperties2)>,
    pub get_physical_device_queue_family_properties:
        unsafe extern "C" fn(VkPhysicalDevice, *mut u32, *mut VkQueueFamilyProperties),
    pub get_physical_device_memory_properties:
        unsafe extern "C" fn(VkPhysicalDevice, *mut VkPhysicalDeviceMemoryProperties),
    pub create_device: unsafe extern "C" fn(
        VkPhysicalDevice,
        *const VkDeviceCreateInfo,
        *const ::std::os::raw::c_void,
        *mut VkDevice,
    ) -> VkResult,
    pub destroy_device: unsafe extern "C" fn(VkDevice, *const ::std::os::raw::c_void),
    pub get_device_queue: unsafe extern "C" fn(VkDevice, u32, u32, *mut VkQueue),
    pub create_buffer: unsafe extern "C" fn(
        VkDevice,
        *const VkBufferCreateInfo,
        *const ::std::os::raw::c_void,
        *mut VkBuffer,
    ) -> VkResult,
    pub destroy_buffer: unsafe extern "C" fn(VkDevice, VkBuffer, *const ::std::os::raw::c_void),
    pub get_buffer_memory_requirements:
        unsafe extern "C" fn(VkDevice, VkBuffer, *mut VkMemoryRequirements),
    pub allocate_memory: unsafe extern "C" fn(
        VkDevice,
        *const VkMemoryAllocateInfo,
        *const ::std::os::raw::c_void,
        *mut VkDeviceMemory,
    ) -> VkResult,
    pub free_memory: unsafe extern "C" fn(VkDevice, VkDeviceMemory, *const ::std::os::raw::c_void),
    pub bind_buffer_memory:
        unsafe extern "C" fn(VkDevice, VkBuffer, VkDeviceMemory, VkDeviceSize) -> VkResult,
    pub map_memory: unsafe extern "C" fn(
        VkDevice,
        VkDeviceMemory,
        VkDeviceSize,
        VkDeviceSize,
        VkFlags,
        *mut *mut ::std::os::raw::c_void,
    ) -> VkResult,
    pub unmap_memory: unsafe extern "C" fn(VkDevice, VkDeviceMemory),
    pub create_command_pool: unsafe extern "C" fn(
        VkDevice,
        *const VkCommandPoolCreateInfo,
        *const ::std::os::raw::c_void,
        *mut VkCommandPool,
    ) -> VkResult,
    pub destroy_command_pool:
        unsafe extern "C" fn(VkDevice, VkCommandPool, *const ::std::os::raw::c_void),
    pub allocate_command_buffers: unsafe extern "C" fn(
        VkDevice,
        *const VkCommandBufferAllocateInfo,
        *mut VkCommandBuffer,
    ) -> VkResult,
    pub begin_command_buffer:
        unsafe extern "C" fn(VkCommandBuffer, *const VkCommandBufferBeginInfo) -> VkResult,
    pub end_command_buffer: unsafe extern "C" fn(VkCommandBuffer) -> VkResult,
    pub cmd_fill_buffer:
        unsafe extern "C" fn(VkCommandBuffer, VkBuffer, VkDeviceSize, VkDeviceSize, u32),
    pub cmd_copy_buffer:
        unsafe extern "C" fn(VkCommandBuffer, VkBuffer, VkBuffer, u32, *const VkBufferCopy),
    pub cmd_pipeline_barrier: unsafe extern "C" fn(
        VkCommandBuffer,
        VkFlags,
        VkFlags,
        VkFlags,
        u32,
        *const VkMemoryBarrier,
        u32,
        *const ::std::os::raw::c_void,
        u32,
        *const ::std::os::raw::c_void,
    ),
    pub create_fence: unsafe extern "C" fn(
        VkDevice,
        *const VkFenceCreateInfo,
        *const ::std::os::raw::c_void,
        *mut VkFence,
    ) -> VkResult,
    pub destroy_fence: unsafe extern "C" fn(VkDevice, VkFence, *const ::std::os::raw::c_void),
    pub wait_for_fences:
        unsafe extern "C" fn(VkDevice, u32, *const VkFence, VkBool32, u64) -> VkResult,
    pub reset_fences: unsafe extern "C" fn(VkDevice, u32, *const VkFence) -> VkResult,
    pub queue_submit: unsafe extern "C" fn(VkQueue, u32, *const VkSubmitInfo, VkFence) -> VkResult,
    pub queue_wait_idle: unsafe extern "C" fn(VkQueue) -> VkResult,
    pub create_shader_module: unsafe extern "C" fn(
        VkDevice,
        *const VkShaderModuleCreateInfo,
        *const ::std::os::raw::c_void,
        *mut VkShaderModule,
    ) -> VkResult,
    pub destroy_shader_module:
        unsafe extern "C" fn(VkDevice, VkShaderModule, *const ::std::os::raw::c_void),
    pub create_descriptor_set_layout: unsafe extern "C" fn(
        VkDevice,
        *const VkDescriptorSetLayoutCreateInfo,
        *const ::std::os::raw::c_void,
        *mut VkDescriptorSetLayout,
    ) -> VkResult,
    pub destroy_descriptor_set_layout:
        unsafe extern "C" fn(VkDevice, VkDescriptorSetLayout, *const ::std::os::raw::c_void),
    pub create_pipeline_layout: unsafe extern "C" fn(
        VkDevice,
        *const VkPipelineLayoutCreateInfo,
        *const ::std::os::raw::c_void,
        *mut VkPipelineLayout,
    ) -> VkResult,
    pub destroy_pipeline_layout:
        unsafe extern "C" fn(VkDevice, VkPipelineLayout, *const ::std::os::raw::c_void),
    pub create_compute_pipelines: unsafe extern "C" fn(
        VkDevice,
        VkPipelineCache,
        u32,
        *const VkComputePipelineCreateInfo,
        *const ::std::os::raw::c_void,
        *mut VkPipeline,
    ) -> VkResult,
    pub destroy_pipeline: unsafe extern "C" fn(VkDevice, VkPipeline, *const ::std::os::raw::c_void),
    pub create_descriptor_pool: unsafe extern "C" fn(
        VkDevice,
        *const VkDescriptorPoolCreateInfo,
        *const ::std::os::raw::c_void,
        *mut VkDescriptorPool,
    ) -> VkResult,
    pub destroy_descriptor_pool:
        unsafe extern "C" fn(VkDevice, VkDescriptorPool, *const ::std::os::raw::c_void),
    pub allocate_descriptor_sets: unsafe extern "C" fn(
        VkDevice,
        *const VkDescriptorSetAllocateInfo,
        *mut VkDescriptorSet,
    ) -> VkResult,
    pub update_descriptor_sets: unsafe extern "C" fn(
        VkDevice,
        u32,
        *const VkWriteDescriptorSet,
        u32,
        *const ::std::os::raw::c_void,
    ),
    pub cmd_bind_pipeline: unsafe extern "C" fn(VkCommandBuffer, u32, VkPipeline),
    pub cmd_bind_descriptor_sets: unsafe extern "C" fn(
        VkCommandBuffer,
        u32,
        VkPipelineLayout,
        u32,
        u32,
        *const VkDescriptorSet,
        u32,
        *const u32,
    ),
    pub cmd_dispatch: unsafe extern "C" fn(VkCommandBuffer, u32, u32, u32),
}

pub struct Graphics {
    pub get_physical_device_format_properties:
        unsafe extern "C" fn(VkPhysicalDevice, u32, *mut VkFormatProperties),
    pub create_image: unsafe extern "C" fn(
        VkDevice,
        *const VkImageCreateInfo,
        *const c_void,
        *mut VkImage,
    ) -> VkResult,
    pub destroy_image: unsafe extern "C" fn(VkDevice, VkImage, *const c_void),
    pub get_image_memory_requirements:
        unsafe extern "C" fn(VkDevice, VkImage, *mut VkMemoryRequirements),
    pub bind_image_memory:
        unsafe extern "C" fn(VkDevice, VkImage, VkDeviceMemory, VkDeviceSize) -> VkResult,
    pub create_image_view: unsafe extern "C" fn(
        VkDevice,
        *const VkImageViewCreateInfo,
        *const c_void,
        *mut VkImageView,
    ) -> VkResult,
    pub destroy_image_view: unsafe extern "C" fn(VkDevice, VkImageView, *const c_void),
    pub create_render_pass: unsafe extern "C" fn(
        VkDevice,
        *const VkRenderPassCreateInfo,
        *const c_void,
        *mut VkRenderPass,
    ) -> VkResult,
    pub destroy_render_pass: unsafe extern "C" fn(VkDevice, VkRenderPass, *const c_void),
    pub create_framebuffer: unsafe extern "C" fn(
        VkDevice,
        *const VkFramebufferCreateInfo,
        *const c_void,
        *mut VkFramebuffer,
    ) -> VkResult,
    pub destroy_framebuffer: unsafe extern "C" fn(VkDevice, VkFramebuffer, *const c_void),
    pub create_graphics_pipelines: unsafe extern "C" fn(
        VkDevice,
        VkPipelineCache,
        u32,
        *const VkGraphicsPipelineCreateInfo,
        *const c_void,
        *mut VkPipeline,
    ) -> VkResult,
    pub cmd_begin_render_pass:
        unsafe extern "C" fn(VkCommandBuffer, *const VkRenderPassBeginInfo, u32),
    pub cmd_end_render_pass: unsafe extern "C" fn(VkCommandBuffer),
    pub cmd_bind_vertex_buffers:
        unsafe extern "C" fn(VkCommandBuffer, u32, u32, *const VkBuffer, *const VkDeviceSize),
    pub cmd_draw: unsafe extern "C" fn(VkCommandBuffer, u32, u32, u32, u32),
    pub cmd_copy_image_to_buffer: unsafe extern "C" fn(
        VkCommandBuffer,
        VkImage,
        u32,
        VkBuffer,
        u32,
        *const VkBufferImageCopy,
    ),
}

impl Vulkan {
    /// Resolve graphics commands only when the selected queue supports drawing.
    pub fn graphics(&self) -> Result<Graphics, String> {
        macro_rules! required {
            ($name:literal) => {{
                // SAFETY: The loader outlives our graphics pass. Each requested
                // core symbol has the exact Vulkan signature declared above.
                let symbol = unsafe { dlsym(self._library.0, $name.as_ptr()) };
                if symbol.is_null() {
                    return Err(format!("missing {}", $name.to_string_lossy()));
                }
                // SAFETY: POSIX dlsym returns a non-null function pointer here.
                unsafe { std::mem::transmute::<*mut c_void, _>(symbol) }
            }};
        }
        Ok(Graphics {
            get_physical_device_format_properties: required!(
                c"vkGetPhysicalDeviceFormatProperties"
            ),
            create_image: required!(c"vkCreateImage"),
            destroy_image: required!(c"vkDestroyImage"),
            get_image_memory_requirements: required!(c"vkGetImageMemoryRequirements"),
            bind_image_memory: required!(c"vkBindImageMemory"),
            create_image_view: required!(c"vkCreateImageView"),
            destroy_image_view: required!(c"vkDestroyImageView"),
            create_render_pass: required!(c"vkCreateRenderPass"),
            destroy_render_pass: required!(c"vkDestroyRenderPass"),
            create_framebuffer: required!(c"vkCreateFramebuffer"),
            destroy_framebuffer: required!(c"vkDestroyFramebuffer"),
            create_graphics_pipelines: required!(c"vkCreateGraphicsPipelines"),
            cmd_begin_render_pass: required!(c"vkCmdBeginRenderPass"),
            cmd_end_render_pass: required!(c"vkCmdEndRenderPass"),
            cmd_bind_vertex_buffers: required!(c"vkCmdBindVertexBuffers"),
            cmd_draw: required!(c"vkCmdDraw"),
            cmd_copy_image_to_buffer: required!(c"vkCmdCopyImageToBuffer"),
        })
    }

    pub fn load() -> Result<Self, String> {
        let handle = unsafe { dlopen(c"libvulkan.so.1".as_ptr(), 2) }; // RTLD_NOW
        if handle.is_null() {
            let message = unsafe { dlerror() };
            return Err(if message.is_null() {
                "dlopen libvulkan.so.1 failed".into()
            } else {
                format!(
                    "dlopen libvulkan.so.1 failed: {}",
                    unsafe { CStr::from_ptr(message) }.to_string_lossy()
                )
            });
        }
        let library = Library(handle);

        macro_rules! resolve {
            ($symbol:literal) => {{
                let pointer = unsafe { dlsym(library.0, $symbol.as_ptr()) };
                // POSIX dlsym returns the address of the named function.
                unsafe { std::mem::transmute::<*mut c_void, Option<_>>(pointer) }
            }};
        }
        macro_rules! required {
            ($symbol:literal) => {
                resolve!($symbol).ok_or_else(|| format!("missing {}", $symbol.to_string_lossy()))?
            };
        }
        Ok(Self {
            enumerate_instance_version: required!(c"vkEnumerateInstanceVersion"),
            create_instance: required!(c"vkCreateInstance"),
            destroy_instance: required!(c"vkDestroyInstance"),
            enumerate_physical_devices: required!(c"vkEnumeratePhysicalDevices"),
            enumerate_device_extension_properties: required!(c"vkEnumerateDeviceExtensionProperties"),
            get_physical_device_properties2: resolve!(c"vkGetPhysicalDeviceProperties2"),
            get_physical_device_queue_family_properties: required!(
                c"vkGetPhysicalDeviceQueueFamilyProperties"
            ),
            get_physical_device_memory_properties: required!(
                c"vkGetPhysicalDeviceMemoryProperties"
            ),
            create_device: required!(c"vkCreateDevice"),
            destroy_device: required!(c"vkDestroyDevice"),
            get_device_queue: required!(c"vkGetDeviceQueue"),
            create_buffer: required!(c"vkCreateBuffer"),
            destroy_buffer: required!(c"vkDestroyBuffer"),
            get_buffer_memory_requirements: required!(c"vkGetBufferMemoryRequirements"),
            allocate_memory: required!(c"vkAllocateMemory"),
            free_memory: required!(c"vkFreeMemory"),
            bind_buffer_memory: required!(c"vkBindBufferMemory"),
            map_memory: required!(c"vkMapMemory"),
            unmap_memory: required!(c"vkUnmapMemory"),
            create_command_pool: required!(c"vkCreateCommandPool"),
            destroy_command_pool: required!(c"vkDestroyCommandPool"),
            allocate_command_buffers: required!(c"vkAllocateCommandBuffers"),
            begin_command_buffer: required!(c"vkBeginCommandBuffer"),
            end_command_buffer: required!(c"vkEndCommandBuffer"),
            cmd_fill_buffer: required!(c"vkCmdFillBuffer"),
            cmd_copy_buffer: required!(c"vkCmdCopyBuffer"),
            cmd_pipeline_barrier: required!(c"vkCmdPipelineBarrier"),
            create_fence: required!(c"vkCreateFence"),
            destroy_fence: required!(c"vkDestroyFence"),
            wait_for_fences: required!(c"vkWaitForFences"),
            reset_fences: required!(c"vkResetFences"),
            queue_submit: required!(c"vkQueueSubmit"),
            queue_wait_idle: required!(c"vkQueueWaitIdle"),
            create_shader_module: required!(c"vkCreateShaderModule"),
            destroy_shader_module: required!(c"vkDestroyShaderModule"),
            create_descriptor_set_layout: required!(c"vkCreateDescriptorSetLayout"),
            destroy_descriptor_set_layout: required!(c"vkDestroyDescriptorSetLayout"),
            create_pipeline_layout: required!(c"vkCreatePipelineLayout"),
            destroy_pipeline_layout: required!(c"vkDestroyPipelineLayout"),
            create_compute_pipelines: required!(c"vkCreateComputePipelines"),
            destroy_pipeline: required!(c"vkDestroyPipeline"),
            create_descriptor_pool: required!(c"vkCreateDescriptorPool"),
            destroy_descriptor_pool: required!(c"vkDestroyDescriptorPool"),
            allocate_descriptor_sets: required!(c"vkAllocateDescriptorSets"),
            update_descriptor_sets: required!(c"vkUpdateDescriptorSets"),
            cmd_bind_pipeline: required!(c"vkCmdBindPipeline"),
            cmd_bind_descriptor_sets: required!(c"vkCmdBindDescriptorSets"),
            cmd_dispatch: required!(c"vkCmdDispatch"),
            _library: library,
        })
    }
}

const _: () = {
    assert!(std::mem::size_of::<usize>() == 8);
    assert!(std::mem::align_of::<VkPhysicalDeviceProperties>() == 8);
    assert!(std::mem::offset_of!(VkPhysicalDeviceProperties2, properties) == 16);
    assert!(size_of::<VkImageCreateInfo>() == 88);
    assert!(size_of::<VkBufferImageCopy>() == 56);
    assert!(size_of::<VkGraphicsPipelineCreateInfo>() == 144);
    assert!(size_of::<VkClearValue>() == 16);
    assert!(size_of::<VkRenderPassBeginInfo>() == 64);
};
