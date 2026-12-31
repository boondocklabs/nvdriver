// SPDX-License-Identifier: MIT
use super::{vulkan_abi::*, Allocation, Backend, Options, Staging, Transfer};
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
};

const API_1_1: u32 = (1 << 22) | (1 << 12);
const PHYSICAL_DEVICE_ID_PROPERTIES: u32 = 1_000_071_004;
const HOST_CACHED: u32 = 8;
const RESET_COMMAND_BUFFER: u32 = 2;

#[repr(C)]
#[derive(Default)]
struct DeviceId {
    tag: u32,
    next: *mut c_void,
    uuid: [u8; 16],
    driver_uuid: [u8; 16],
    luid: [u8; 8],
    node_mask: u32,
    valid: u32,
}

struct Allocator {
    vk: Vulkan,
    dev: VkDevice,
    props: VkPhysicalDeviceMemoryProperties,
}

pub(super) struct Device {
    allocator: Allocator,
    queue: VkQueue,
    cmd: VkCommandBuffer,
    fence: VkFence,
    staging: VkBuffer,
    host: Staging,
}

fn check(rc: VkResult, what: &str) -> Result<(), String> {
    if rc == 0 {
        Ok(())
    } else {
        Err(format!("{what}: VkResult {rc}"))
    }
}

fn memory_type(
    props: &VkPhysicalDeviceMemoryProperties,
    allowed: u32,
    want: u32,
    avoid: u32,
) -> Result<u32, String> {
    (0..props.memoryTypeCount.min(32))
        .find(|&i| {
            let flags = props.memoryTypes[i as usize].propertyFlags;
            allowed & (1 << i) != 0 && flags & want == want && flags & avoid == 0
        })
        .ok_or_else(|| format!("no Vulkan memory type with flags {want:#x}"))
}

impl Allocator {
    fn buffer(
        &self,
        bytes: usize,
        want: u32,
        avoid: u32,
    ) -> Result<Allocation<(VkBuffer, VkDeviceMemory)>, String> {
        let (vk, dev) = (&self.vk, self.dev);
        let info = VkBufferCreateInfo {
            sType: VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO,
            usage: VK_BUFFER_USAGE_TRANSFER_SRC_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT,
            size: bytes as u64,
            ..Default::default()
        };
        let (mut buffer, mut mem) = (0, 0);
        let refused = |rc, what: &str| match rc {
            -1 | -2 => Ok(Allocation::Refused(rc)), // host or device memory exhausted
            _ => Err(format!("{what}: VkResult {rc}")),
        };
        // SAFETY: info and output pointers are live for their calls. The
        // binding covers the entire buffer at the required alignment.
        unsafe {
            let rc = (vk.create_buffer)(dev, &info, null(), &mut buffer);
            if rc != 0 {
                return refused(rc, "vkCreateBuffer");
            }
            let mut req = VkMemoryRequirements::default();
            (vk.get_buffer_memory_requirements)(dev, buffer, &mut req);
            let alloc = VkMemoryAllocateInfo {
                sType: VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO,
                allocationSize: req.size,
                memoryTypeIndex: memory_type(&self.props, req.memoryTypeBits, want, avoid)?,
                ..Default::default()
            };
            let rc = (vk.allocate_memory)(dev, &alloc, null(), &mut mem);
            if rc != 0 {
                (vk.destroy_buffer)(dev, buffer, null());
                return refused(rc, "vkAllocateMemory");
            }
            let rc = (vk.bind_buffer_memory)(dev, buffer, mem, 0);
            if rc != 0 {
                (vk.free_memory)(dev, mem, null());
                (vk.destroy_buffer)(dev, buffer, null());
                return refused(rc, "vkBindBufferMemory");
            }
        }
        Ok(Allocation::Buffer((buffer, mem)))
    }
}

fn select(vk: &Vulkan, opts: &Options) -> Result<(VkPhysicalDevice, String), String> {
    let app = VkApplicationInfo {
        sType: VK_STRUCTURE_TYPE_APPLICATION_INFO,
        apiVersion: API_1_1,
        ..Default::default()
    };
    let info = VkInstanceCreateInfo {
        sType: VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO,
        pApplicationInfo: &app,
        ..Default::default()
    };
    let properties = vk
        .get_physical_device_properties2
        .ok_or("Vulkan 1.1 required")?;
    let (mut instance, mut devices) = (null_mut(), [null_mut(); 16]);
    let mut n = devices.len() as u32;
    // SAFETY: the loader writes at most n handles. The extensible properties
    // structure points to a valid VkPhysicalDeviceIDProperties output.
    unsafe {
        check(
            (vk.create_instance)(&info, null(), &mut instance),
            "vkCreateInstance",
        )?;
        let rc = (vk.enumerate_physical_devices)(instance, &mut n, devices.as_mut_ptr());
        if rc != VK_INCOMPLETE as i32 {
            check(rc, "vkEnumeratePhysicalDevices")?;
        }
        for &phys in &devices[..n as usize] {
            let mut id = DeviceId {
                tag: PHYSICAL_DEVICE_ID_PROPERTIES,
                ..Default::default()
            };
            let mut props = VkPhysicalDeviceProperties2 {
                sType: VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2,
                pNext: (&raw mut id).cast(),
                ..Default::default()
            };
            properties(phys, &mut props);
            if props.properties.vendorID == 0x10de {
                return Ok((phys, opts.identify(id.uuid)?));
            }
        }
    }
    Err("no NVIDIA Vulkan device".into())
}

impl Backend for Device {
    type Handle = VkBuffer;
    fn open(opts: &Options) -> Result<(Self, String, u64), String> {
        let vk = Vulkan::load()?;
        let (phys, uuid) = select(&vk, opts)?;
        let mut props = VkPhysicalDeviceMemoryProperties::default();
        // Queue family 0 on NVIDIA supports transfer, graphics and compute.
        let queue_info = VkDeviceQueueCreateInfo {
            sType: VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO,
            queueCount: 1,
            pQueuePriorities: &1.0,
            ..Default::default()
        };
        let info = VkDeviceCreateInfo {
            sType: VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO,
            queueCreateInfoCount: 1,
            pQueueCreateInfos: &queue_info,
            ..Default::default()
        };
        let pool_info = VkCommandPoolCreateInfo {
            sType: VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO,
            flags: RESET_COMMAND_BUFFER,
            ..Default::default()
        };
        let fence_info = VkFenceCreateInfo {
            sType: VK_STRUCTURE_TYPE_FENCE_CREATE_INFO,
            ..Default::default()
        };
        let (mut dev, mut queue, mut cmd, mut ptr) =
            (null_mut(), null_mut(), null_mut(), null_mut());
        let (mut pool, mut fence) = (0, 0);
        // SAFETY: Vulkan receives one live description for each object. Device,
        // command pool and buffers stay live through the last check.
        unsafe {
            (vk.get_physical_device_memory_properties)(phys, &mut props);
            let ty = memory_type(
                &props,
                u32::MAX,
                VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT,
                VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT,
            )?;
            let total = props.memoryHeaps[props.memoryTypes[ty as usize].heapIndex as usize].size;
            check(
                (vk.create_device)(phys, &info, null(), &mut dev),
                "vkCreateDevice",
            )?;
            (vk.get_device_queue)(dev, 0, 0, &mut queue);
            check(
                (vk.create_command_pool)(dev, &pool_info, null(), &mut pool),
                "vkCreateCommandPool",
            )?;
            let command_info = VkCommandBufferAllocateInfo {
                sType: VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO,
                commandPool: pool,
                commandBufferCount: 1,
                ..Default::default()
            };
            check(
                (vk.allocate_command_buffers)(dev, &command_info, &mut cmd),
                "vkAllocateCommandBuffers",
            )?;
            check(
                (vk.create_fence)(dev, &fence_info, null(), &mut fence),
                "vkCreateFence",
            )?;
            let allocator = Allocator { vk, dev, props };
            let flags = VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT
                | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT
                | HOST_CACHED;
            let (staging, mem) = match allocator.buffer(opts.chunk, flags, 0)? {
                Allocation::Buffer(pair) => pair,
                Allocation::Refused(rc) => {
                    return Err(format!(
                        "no host memory for the staging buffer: VkResult {rc}"
                    ))
                }
            };
            check(
                (allocator.vk.map_memory)(dev, mem, 0, u64::MAX, 0, &mut ptr),
                "vkMapMemory",
            )?;
            let host = Staging::new(ptr, opts.chunk)?;
            Ok((
                Self {
                    allocator,
                    queue,
                    cmd,
                    fence,
                    staging,
                    host,
                },
                uuid,
                total,
            ))
        }
    }
    fn staging(&mut self) -> &mut [u8] {
        self.host.bytes()
    }
    fn alloc(&mut self, bytes: usize) -> Result<Allocation<VkBuffer>, String> {
        Ok(
            match self.allocator.buffer(
                bytes,
                VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT,
                VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT,
            )? {
                Allocation::Buffer((buffer, _)) => Allocation::Buffer(buffer),
                Allocation::Refused(code) => Allocation::Refused(code),
            },
        )
    }
    fn copy(&mut self, op: Transfer<VkBuffer>, bytes: usize) -> Result<(), String> {
        let (src, dst) = op.endpoints(self.staging);
        let (vk, dev) = (&self.allocator.vk, self.allocator.dev);
        let begin = VkCommandBufferBeginInfo {
            sType: VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO,
            ..Default::default()
        };
        let region = VkBufferCopy {
            size: bytes as u64,
            ..Default::default()
        };
        let barrier = VkMemoryBarrier {
            sType: VK_STRUCTURE_TYPE_MEMORY_BARRIER,
            srcAccessMask: VK_ACCESS_TRANSFER_WRITE_BIT,
            dstAccessMask: VK_ACCESS_HOST_READ_BIT
                | VK_ACCESS_TRANSFER_READ_BIT
                | VK_ACCESS_TRANSFER_WRITE_BIT,
            ..Default::default()
        };
        let submit = VkSubmitInfo {
            sType: VK_STRUCTURE_TYPE_SUBMIT_INFO,
            commandBufferCount: 1,
            pCommandBuffers: &self.cmd,
            ..Default::default()
        };
        // SAFETY: each transfer uses disjoint live buffers covering bytes.
        // Fence completion precedes command buffer reuse and any host read.
        unsafe {
            check(
                (vk.begin_command_buffer)(self.cmd, &begin),
                "vkBeginCommandBuffer",
            )?;
            (vk.cmd_copy_buffer)(self.cmd, src, dst, 1, &region);
            (vk.cmd_pipeline_barrier)(
                self.cmd,
                VK_PIPELINE_STAGE_TRANSFER_BIT,
                VK_PIPELINE_STAGE_TRANSFER_BIT | VK_PIPELINE_STAGE_HOST_BIT,
                0,
                1,
                &barrier,
                0,
                null(),
                0,
                null(),
            );
            check((vk.end_command_buffer)(self.cmd), "vkEndCommandBuffer")?;
            check(
                (vk.queue_submit)(self.queue, 1, &submit, self.fence),
                "vkQueueSubmit",
            )?;
            check(
                (vk.wait_for_fences)(dev, 1, &self.fence, 1, u64::MAX),
                "vkWaitForFences",
            )?;
            check((vk.reset_fences)(dev, 1, &self.fence), "vkResetFences")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn excludes_host_visible_vram() {
        let mut props = VkPhysicalDeviceMemoryProperties {
            memoryTypeCount: 3,
            ..Default::default()
        };
        for (ty, flags) in props.memoryTypes.iter_mut().zip([3, 1, 14]) {
            ty.propertyFlags = flags;
        }
        assert_eq!(memory_type(&props, 7, 1, 2), Ok(1));
        assert_eq!(memory_type(&props, 7, 14, 0), Ok(2));
        assert!(memory_type(&props, 5, 1, 2).is_err());
    }
}
