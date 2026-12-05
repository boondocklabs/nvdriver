//! Independent bit-by-bit packing using the published QMD field ranges.
#![allow(non_camel_case_types)]

include!(env!("NV_RS_QMD_BINDINGS"));

fn put(out: &mut [u32; 64], low: u32, high: u32, value: u32) {
    for bit in low..=high {
        if value & (1 << (bit - low)) != 0 {
            out[(bit / 32) as usize] |= 1 << (bit % 32);
        }
    }
}

pub fn pack(
    code: u64,
    constants: u64,
    output: u64,
    completion: u64,
    seed: u32,
    payload: u32,
) -> ([u32; 64], [u32; 92]) {
    let mut qmd = [0; 64];
    put(
        &mut qmd,
        SM_GLOBAL_CACHING_ENABLE_LO,
        SM_GLOBAL_CACHING_ENABLE_HI,
        1,
    );
    put(
        &mut qmd,
        SEMAPHORE_RELEASE_ENABLE0_LO,
        SEMAPHORE_RELEASE_ENABLE0_HI,
        1,
    );
    put(
        &mut qmd,
        INVALIDATE_TEXTURE_HEADER_CACHE_LO,
        INVALIDATE_TEXTURE_HEADER_CACHE_HI,
        1,
    );
    put(
        &mut qmd,
        INVALIDATE_TEXTURE_SAMPLER_CACHE_LO,
        INVALIDATE_TEXTURE_SAMPLER_CACHE_HI,
        1,
    );
    put(
        &mut qmd,
        INVALIDATE_TEXTURE_DATA_CACHE_LO,
        INVALIDATE_TEXTURE_DATA_CACHE_HI,
        1,
    );
    put(
        &mut qmd,
        INVALIDATE_SHADER_DATA_CACHE_LO,
        INVALIDATE_SHADER_DATA_CACHE_HI,
        1,
    );
    put(
        &mut qmd,
        INVALIDATE_INSTRUCTION_CACHE_LO,
        INVALIDATE_INSTRUCTION_CACHE_HI,
        1,
    );
    put(
        &mut qmd,
        INVALIDATE_SHADER_CONSTANT_CACHE_LO,
        INVALIDATE_SHADER_CONSTANT_CACHE_HI,
        1,
    );
    put(
        &mut qmd,
        RELEASE_MEMBAR_TYPE_LO,
        RELEASE_MEMBAR_TYPE_HI,
        RELEASE_MEMBAR_TYPE_FE_SYSMEMBAR,
    );
    put(
        &mut qmd,
        CWD_MEMBAR_TYPE_LO,
        CWD_MEMBAR_TYPE_HI,
        CWD_MEMBAR_TYPE_L1_SYSMEMBAR,
    );
    put(
        &mut qmd,
        API_VISIBLE_CALL_LIMIT_LO,
        API_VISIBLE_CALL_LIMIT_HI,
        API_VISIBLE_CALL_LIMIT_NO_CHECK,
    );
    put(&mut qmd, CTA_RASTER_WIDTH_LO, CTA_RASTER_WIDTH_HI, 1);
    put(&mut qmd, CTA_RASTER_HEIGHT_LO, CTA_RASTER_HEIGHT_HI, 1);
    put(&mut qmd, CTA_RASTER_DEPTH_LO, CTA_RASTER_DEPTH_HI, 1);
    put(
        &mut qmd,
        MIN_SM_CONFIG_SHARED_MEM_SIZE_LO,
        MIN_SM_CONFIG_SHARED_MEM_SIZE_HI,
        3,
    );
    put(
        &mut qmd,
        MAX_SM_CONFIG_SHARED_MEM_SIZE_LO,
        MAX_SM_CONFIG_SHARED_MEM_SIZE_HI,
        25,
    );
    put(
        &mut qmd,
        TARGET_SM_CONFIG_SHARED_MEM_SIZE_LO,
        TARGET_SM_CONFIG_SHARED_MEM_SIZE_HI,
        3,
    );
    put(&mut qmd, QMD_VERSION_LO, QMD_VERSION_HI, 2);
    put(&mut qmd, QMD_MAJOR_VERSION_LO, QMD_MAJOR_VERSION_HI, 2);
    put(
        &mut qmd,
        CTA_THREAD_DIMENSION0_LO,
        CTA_THREAD_DIMENSION0_HI,
        64,
    );
    put(
        &mut qmd,
        CTA_THREAD_DIMENSION1_LO,
        CTA_THREAD_DIMENSION1_HI,
        1,
    );
    put(
        &mut qmd,
        CTA_THREAD_DIMENSION2_LO,
        CTA_THREAD_DIMENSION2_HI,
        1,
    );
    put(
        &mut qmd,
        CONSTANT_BUFFER_VALID_LO,
        CONSTANT_BUFFER_VALID_HI,
        1,
    );
    put(&mut qmd, REGISTER_COUNT_V_LO, REGISTER_COUNT_V_HI, 8);
    put(
        &mut qmd,
        RELEASE0_ADDRESS_LOWER_LO,
        RELEASE0_ADDRESS_LOWER_HI,
        completion as u32,
    );
    put(
        &mut qmd,
        RELEASE0_ADDRESS_UPPER_LO,
        RELEASE0_ADDRESS_UPPER_HI,
        (completion >> 32) as u32,
    );
    put(
        &mut qmd,
        RELEASE0_STRUCTURE_SIZE_LO,
        RELEASE0_STRUCTURE_SIZE_HI,
        RELEASE0_STRUCTURE_SIZE_ONE_WORD,
    );
    put(&mut qmd, RELEASE0_PAYLOAD_LO, RELEASE0_PAYLOAD_HI, payload);
    put(
        &mut qmd,
        CONSTANT_BUFFER_ADDR_LOWER_LO,
        CONSTANT_BUFFER_ADDR_LOWER_HI,
        constants as u32,
    );
    put(
        &mut qmd,
        CONSTANT_BUFFER_ADDR_UPPER_LO,
        CONSTANT_BUFFER_ADDR_UPPER_HI,
        (constants >> 32) as u32,
    );
    put(
        &mut qmd,
        CONSTANT_BUFFER_INVALIDATE_LO,
        CONSTANT_BUFFER_INVALIDATE_HI,
        1,
    );
    put(
        &mut qmd,
        CONSTANT_BUFFER_SIZE_SHIFTED4_LO,
        CONSTANT_BUFFER_SIZE_SHIFTED4_HI,
        23,
    );
    put(
        &mut qmd,
        PROGRAM_ADDRESS_LOWER_LO,
        PROGRAM_ADDRESS_LOWER_HI,
        code as u32,
    );
    put(
        &mut qmd,
        PROGRAM_ADDRESS_UPPER_LO,
        PROGRAM_ADDRESS_UPPER_HI,
        (code >> 32) as u32,
    );

    let mut cb = [0; 92];
    cb[..3].copy_from_slice(&[64, 1, 1]);
    cb[0x160 / 4..=0x16c / 4].copy_from_slice(&[output as u32, (output >> 32) as u32, seed, 64]);
    (qmd, cb)
}
