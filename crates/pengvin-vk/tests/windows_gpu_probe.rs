#![cfg(windows)]

use pengvin_vk::vk::VkContext;
use pengvin_vk::vk::arena::{Arena, On, SPAN};
use pengvin_vk::vk::ffi::*;

struct ProbeConsoleSide;

impl pengvin_vk::console_side::ConsoleSide for ProbeConsoleSide {
    fn context(&self) -> Option<&'static VkContext> { VkContext::global().ok() }
    fn made_context(&self) -> Option<&'static VkContext> { VkContext::global().ok() }
    fn wait(&self, _points: &[(VkSemaphore, u64)], _timeout_ns: u64) -> Option<bool> { Some(true) }
    fn ready(&self) -> Result<(), String> { Ok(()) }
    fn report_failure(&self, _why: &'static str, _device_lost: bool) {}
    fn command_buffers(&self) -> (u64, u64, u64) { (0, 0, 0) }
    fn lanes_stopped(&self, then: &mut dyn FnMut(&[(VkSemaphore, u64)])) -> Result<(), VkResult> {
        then(&[]);
        Ok(())
    }
    fn lane_points(&self) -> Result<Vec<(VkSemaphore, u64)>, VkResult> { Ok(Vec::new()) }
    fn turn(&self, _cmd: VkCommandBuffer) -> u64 { 0 }
    fn now(&self) -> u64 { 0 }
    fn hold(&self, _cmd: VkCommandBuffer, _thing: Box<dyn Send>) {}
    fn retire_submitted(&self, _thing: Box<dyn Send>) {}
    fn retire_since(&self, _thing: Box<dyn Send>, _born: u64) {}
    fn quiet(&self, _timeout: std::time::Duration) -> bool { true }
    fn shift(&self, _force: bool, _place: &mut dyn FnMut() -> bool, _timeout: std::time::Duration) -> pengvin_vk::console_side::Shift {
        pengvin_vk::console_side::Shift::Moved
    }
    fn notify_mapped(&self, _at: u64, _len: u64) {}
    fn notify_unmapped(&self, _at: u64, _len: u64) {}
    fn texture_in(&self, _at: u64, _len: u64) -> bool { false }
    fn source_memory(&self) -> Vec<(u64, u64)> { Vec::new() }
    fn unowned(&self) -> pengvin_vk::console_side::Unowned { Default::default() }
    fn hidden_under_images(&self) -> [u64; 2] { [0, 0] }
    fn made_whole(&self) -> u64 { 0 }
    fn tell_texture_liveness(&self, _when: &str) {}
    fn pages_shown(&self, _at: u64, _len: u64, _pool: u32, _offset: u64) {}
    fn release_range(&self, _at: u64, _len: u64, _by: pengvin_vk::console_side::Freed) {}
    fn trim_heap(&self, _heap: u32, _urgent: bool) -> bool { false }
    fn texture_heap(&self) -> Option<(pengvin_vk::vk::texture_heap::Stats, u64)> { None }
    fn unregister_readback(&self, _image: VkImage) {}
    fn deep_frame(&self, _frame: u64, _chosen: bool) {}
    fn pager(&self) -> pengvin_vk::console_side::Pager { Default::default() }
}

pengvin_vk::attach_console_side!(ProbeConsoleSide);

#[test]
fn probe_single_128gib_sparse_arena_read_write_past_2gib() {
    let ctx = VkContext::global().expect("VkContext::global");
    let facts = ctx.arena_facts().expect("arena_facts");
    eprintln!(
        "Device: {} | max_buffer_size={:#x} | sparse_space={:#x}",
        ctx.device_name, facts.max_buffer_size, facts.sparse_address_space,
    );

    // Note: pass capture_replay = false so AMD Windows doesn't crash on synthetic opaqueCaptureAddress 0x400000!
    let family = ctx.graphics_queue().family();
    let arena = Arena::new(
        On {
            device: ctx.device,
            dev: &ctx.dev,
            get_device_proc_addr: ctx.inst.get_device_proc_addr,
            memory: &ctx.memory_properties,
            queue: ctx.sparse_queue().expect("sparse queue").clone(),
            copy: ctx.graphics_queue().clone(),
            families: &[family],
            acceleration_structure: ctx.extensions.acceleration_structure,
            capture_replay: false,
        },
        SPAN,
    )
    .expect("Arena::new(128 GiB)");

    eprintln!(
        "Arena created! base={:#x} origin={:#x} span={:#x} buffer={:#x}",
        arena.base(),
        arena.origin(),
        arena.span(),
        arena.buffer(),
    );

    let page: u64 = 64 << 10;
    // Test low (0x400000), past 2 GiB (0x1_4000_0000 = 5 GiB), and high (0x10_0000_0000 = 64 GiB)!
    let test_offsets = [0x40_0000u64, 0x1_4000_0000u64, 0x10_0000_0000u64];

    // Allocate 3 physical pages on the GPU and bind them into the 128 GiB sparse buffer!
    let mut req = VkMemoryRequirements::default();
    unsafe { (ctx.dev.get_buffer_memory_requirements)(ctx.device, arena.buffer(), &mut req) };
    eprintln!(
        "128GiB sparse buffer memory requirements: size={:#x} alignment={:#x} typeBits={:#x}",
        req.size, req.alignment, req.memoryTypeBits
    );
    let mem_type = pengvin_vk::vk::host::ArenaFacts::card_memory(&ctx.memory_properties, req.memoryTypeBits)
        .expect("card_memory");
    let alloc_flags = VkMemoryAllocateFlagsInfo {
        sType: VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_FLAGS_INFO,
        pNext: std::ptr::null(),
        flags: VK_MEMORY_ALLOCATE_DEVICE_ADDRESS_BIT,
        deviceMask: 0,
    };
    let alloc_info = VkMemoryAllocateInfo {
        sType: VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO,
        pNext: (&raw const alloc_flags).cast(),
        allocationSize: page * 3,
        memoryTypeIndex: mem_type,
    };
    let mut mem = VK_NULL_HANDLE;
    assert_eq!(
        unsafe { (ctx.dev.allocate_memory)(ctx.device, &alloc_info, std::ptr::null(), &mut mem) },
        VK_SUCCESS
    );

    let queue_bind_sparse: PFN_vkQueueBindSparse = unsafe {
        load_device_fn(ctx.inst.get_device_proc_addr, ctx.device, c"vkQueueBindSparse").unwrap()
    };
    let binds: Vec<VkSparseMemoryBind> = test_offsets
        .iter()
        .enumerate()
        .map(|(i, &at)| VkSparseMemoryBind {
            resourceOffset: at,
            size: page,
            memory: mem,
            memoryOffset: i as u64 * page,
            flags: 0,
        })
        .collect();
    let buf_bind = VkSparseBufferMemoryBindInfo {
        buffer: arena.buffer(),
        bindCount: binds.len() as u32,
        pBinds: binds.as_ptr(),
    };
    let bind_info = VkBindSparseInfo {
        sType: VK_STRUCTURE_TYPE_BIND_SPARSE_INFO,
        pNext: std::ptr::null(),
        waitSemaphoreCount: 0,
        pWaitSemaphores: std::ptr::null(),
        bufferBindCount: 1,
        pBufferBinds: &buf_bind,
        imageOpaqueBindCount: 0,
        pImageOpaqueBinds: std::ptr::null(),
        imageBindCount: 0,
        pImageBinds: std::ptr::null(),
        signalSemaphoreCount: 0,
        pSignalSemaphores: std::ptr::null(),
    };
    let fence_info0 = VkFenceCreateInfo {
        sType: VK_STRUCTURE_TYPE_FENCE_CREATE_INFO,
        pNext: std::ptr::null(),
        flags: 0,
    };
    let mut bind_fence = VK_NULL_HANDLE;
    assert_eq!(
        unsafe { (ctx.dev.create_fence)(ctx.device, &fence_info0, std::ptr::null(), &mut bind_fence) },
        VK_SUCCESS
    );
    {
        let q = ctx.sparse_queue().expect("sparse").lock();
        assert_eq!(unsafe { queue_bind_sparse(*q, 1, &bind_info, bind_fence) }, VK_SUCCESS);
    }
    assert_eq!(
        unsafe { (ctx.dev.wait_for_fences)(ctx.device, 1, &bind_fence, VK_TRUE, 5_000_000_000) },
        VK_SUCCESS
    );
    unsafe { (ctx.dev.destroy_fence)(ctx.device, bind_fence, std::ptr::null()) };
    eprintln!("vkQueueBindSparse SUCCEEDED for 0x40_0000, 0x1_4000_0000 (5GiB), 0x10_0000_0000 (64GiB)!");
    let bind_wait = (VK_NULL_HANDLE, 0u64);

    // Allocate host staging src and dst buffers, copy to each offset and read back!
    let src = ctx
        .create_buffer(
            page,
            VK_BUFFER_USAGE_TRANSFER_SRC_BIT,
            VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
            false,
        )
        .expect("src buf");
    let dst = ctx
        .create_buffer(
            page,
            VK_BUFFER_USAGE_TRANSFER_DST_BIT,
            VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
            false,
        )
        .expect("dst buf");

    let mut pattern = vec![0u8; page as usize];
    for (i, b) in pattern.iter_mut().enumerate() {
        *b = ((i * 37 + 13) & 0xFF) as u8;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(pattern.as_ptr(), src.mapped as *mut u8, page as usize);
    }

    let pool_info = VkCommandPoolCreateInfo {
        sType: VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO,
        pNext: std::ptr::null(),
        flags: VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT,
        queueFamilyIndex: family,
    };
    let mut pool = VK_NULL_HANDLE;
    assert_eq!(
        unsafe { (ctx.dev.create_command_pool)(ctx.device, &pool_info, std::ptr::null(), &mut pool) },
        VK_SUCCESS
    );
    let alloc_info = VkCommandBufferAllocateInfo {
        sType: VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO,
        pNext: std::ptr::null(),
        commandPool: pool,
        level: VK_COMMAND_BUFFER_LEVEL_PRIMARY,
        commandBufferCount: 1,
    };
    let mut cmd = 0;
    assert_eq!(
        unsafe { (ctx.dev.allocate_command_buffers)(ctx.device, &alloc_info, &mut cmd) },
        VK_SUCCESS
    );
    let fence_info = VkFenceCreateInfo {
        sType: VK_STRUCTURE_TYPE_FENCE_CREATE_INFO,
        pNext: std::ptr::null(),
        flags: 0,
    };
    let mut fence = VK_NULL_HANDLE;
    assert_eq!(
        unsafe { (ctx.dev.create_fence)(ctx.device, &fence_info, std::ptr::null(), &mut fence) },
        VK_SUCCESS
    );

    for (_idx, &at) in test_offsets.iter().enumerate() {
        unsafe {
            std::ptr::write_bytes(dst.mapped as *mut u8, 0, page as usize);
            assert_eq!((ctx.dev.reset_command_buffer)(cmd, 0), VK_SUCCESS);
            let begin = VkCommandBufferBeginInfo {
                sType: VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO,
                pNext: std::ptr::null(),
                flags: VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT,
                pInheritanceInfo: std::ptr::null(),
            };
            assert_eq!((ctx.dev.begin_command_buffer)(cmd, &begin), VK_SUCCESS);
            let r1 = VkBufferCopy {
                srcOffset: 0,
                dstOffset: at,
                size: page,
            };
            (ctx.dev.cmd_copy_buffer)(cmd, src.buffer, arena.buffer(), 1, &r1);
            let barrier = VkMemoryBarrier2 {
                sType: VK_STRUCTURE_TYPE_MEMORY_BARRIER_2,
                pNext: std::ptr::null(),
                srcStageMask: VK_PIPELINE_STAGE_2_COPY_BIT,
                srcAccessMask: VK_ACCESS_2_TRANSFER_WRITE_BIT,
                dstStageMask: VK_PIPELINE_STAGE_2_COPY_BIT,
                dstAccessMask: VK_ACCESS_2_TRANSFER_READ_BIT,
            };
            let dep = VkDependencyInfo {
                sType: VK_STRUCTURE_TYPE_DEPENDENCY_INFO,
                pNext: std::ptr::null(),
                dependencyFlags: 0,
                memoryBarrierCount: 1,
                pMemoryBarriers: &barrier,
                bufferMemoryBarrierCount: 0,
                pBufferMemoryBarriers: std::ptr::null(),
                imageMemoryBarrierCount: 0,
                pImageMemoryBarriers: std::ptr::null(),
            };
            (ctx.dev.cmd_pipeline_barrier2)(cmd, &dep);
            let r2 = VkBufferCopy {
                srcOffset: at,
                dstOffset: 0,
                size: page,
            };
            (ctx.dev.cmd_copy_buffer)(cmd, arena.buffer(), dst.buffer, 1, &r2);
            assert_eq!((ctx.dev.end_command_buffer)(cmd), VK_SUCCESS);

            let wait_info = VkSemaphoreSubmitInfo {
                sType: VK_STRUCTURE_TYPE_SEMAPHORE_SUBMIT_INFO,
                pNext: std::ptr::null(),
                semaphore: bind_wait.0,
                value: bind_wait.1,
                stageMask: VK_PIPELINE_STAGE_2_ALL_COMMANDS_BIT,
                deviceIndex: 0,
            };
            let cmd_info = VkCommandBufferSubmitInfo {
                sType: VK_STRUCTURE_TYPE_COMMAND_BUFFER_SUBMIT_INFO,
                pNext: std::ptr::null(),
                commandBuffer: cmd,
                deviceMask: 0,
            };
            let submit = VkSubmitInfo2 {
                sType: VK_STRUCTURE_TYPE_SUBMIT_INFO_2,
                pNext: std::ptr::null(),
                flags: 0,
                waitSemaphoreInfoCount: 0,
                pWaitSemaphoreInfos: &wait_info,
                commandBufferInfoCount: 1,
                pCommandBufferInfos: &cmd_info,
                signalSemaphoreInfoCount: 0,
                pSignalSemaphoreInfos: std::ptr::null(),
            };
            assert_eq!((ctx.dev.reset_fences)(ctx.device, 1, &fence), VK_SUCCESS);
            ctx.graphics_queue()
                .submit2(ctx, &[submit], fence)
                .expect("submit2");
            assert_eq!(
                (ctx.dev.wait_for_fences)(ctx.device, 1, &fence, VK_TRUE, 5_000_000_000),
                VK_SUCCESS
            );
            let got = std::slice::from_raw_parts(dst.mapped as *const u8, page as usize);
            assert_eq!(got, pattern.as_slice(), "mismatch at offset {at:#x}");
            eprintln!("  VERIFIED 64KiB read/write at offset {at:#x} (PASS!)");
        }
    }

    unsafe {
        (ctx.dev.destroy_fence)(ctx.device, fence, std::ptr::null());
        (ctx.dev.destroy_command_pool)(ctx.device, pool, std::ptr::null());
    }
    ctx.destroy_buffer_alloc(src);
    ctx.destroy_buffer_alloc(dst);
    unsafe { arena.destroy() };
}

#[test]
fn probe_um_require_and_paged_pool_roundtrip_on_gpu() {
    use pengvin_linux::mem::{self, Owner, Place};
    const K64: usize = 64 << 10;

    // Verifies `VkContext::global`, sparse probe (`arena_facts.missing == None`),
    // `Provider::Arena` creation, `pages_shown_in_place()`, and `arena_buffer_at()` end-to-end!
    pengvin_vk::um::require();
    assert!(
        pengvin_vk::um::arena_buffer_at(pengvin_vk::um::to_gpu_va(0x40_0000)).is_some(),
        "expected ARENA_BUFFER to resolve title GPU VAs"
    );

    let (pool_id, cpu_addr) = pengvin_vk::um::pool(2 << 20, false, true, pengvin_vk::um::Origin::TitlePages)
        .expect("um::pool(2 MiB)");
    let guest_va = mem::reserve(Place::At(0x1_6000_0000), K64, K64, Owner::Title).unwrap();
    assert!(pengvin_vk::um::alias(pool_id, 0, K64, guest_va));

    unsafe {
        ((cpu_addr + 64) as *mut u64).write_volatile(0x5566_7788_99AA_BBCC);
        assert_eq!(((guest_va + 64) as *const u64).read_volatile(), 0x5566_7788_99AA_BBCC);
    }

    pengvin_vk::um::unalias(guest_va, K64);
    pengvin_vk::um::pool_gone(pool_id);
    mem::release(guest_va).unwrap();
}
