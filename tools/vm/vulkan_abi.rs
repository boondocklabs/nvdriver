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

impl Vulkan {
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
};
