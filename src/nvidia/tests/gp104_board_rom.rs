//! Optional physical-board regression. Set GP104_BOARD_ROM to a raw PROM
//! capture including data after the PCI expansion image chain.

use nv_rs_core::gpu::{
    gp104_board::{self, Board},
    gp107_clock_control, gp107_clock_fll, gp107_clock_programs, gp107_voltage, gv100_pmu_tables,
    pascal_dvfs::{BoardLimits, Rail, SingleRailBoard, VoltageDeviceLimits},
    rom_bit, rom_image,
};

#[test]
fn captured_gp104_board_tables() {
    let Some(path) = std::env::var_os("GP104_BOARD_ROM") else {
        return;
    };
    let mut rom = std::fs::read(path).unwrap();
    let layout = rom_image::compact_uefi_in_place(&mut rom).unwrap();
    assert_eq!(layout.legacy_bytes, 0xf000);
    assert_eq!(layout.uefi_bytes, 0x11000);
    let mut voltage = vec![0; gp107_voltage::GROUP_BYTES];
    let board = Board::from_logical_rom(&rom[..layout.logical_bytes], &mut voltage).unwrap();
    let vid = gp107_voltage::ThermalVid::from_groups(&voltage).unwrap();
    let limits = SingleRailBoard::gp104(&rom[..layout.logical_bytes], &vid).unwrap();
    let graphics = limits.graphics_limits().unwrap();
    assert!(graphics.min_khz < graphics.nominal_khz);
    assert!(graphics.nominal_khz <= graphics.max_khz);
    assert_eq!(
        limits.voltage_device_limits(Rail::Logic),
        Some(VoltageDeviceLimits {
            min_uv: 300_000,
            max_uv: 1_300_000,
        })
    );
    assert_eq!(limits.voltage_device_limits(Rail::Sram), None);
    let bit = rom_bit::locate(&rom[..layout.logical_bytes], 0).unwrap();
    let vb = gv100_pmu_tables::Vbios::new(&rom[..layout.logical_bytes], bit.offset, 0, 0).unwrap();
    for (index, variable) in ["GP104_STOCK_PSTATE_GROUP", "GP104_STOCK_VPSTATE_GROUP"]
        .into_iter()
        .enumerate()
    {
        if let Some(path) = std::env::var_os(variable) {
            let mut group = vec![0; gv100_pmu_tables::GROUPS[index].region as usize];
            assert!(gv100_pmu_tables::emit_gp104(&vb, index, &mut |at, byte| {
                group[at as usize] = byte
            })
            .is_some());
            assert_eq!(group, std::fs::read(path).unwrap(), "{variable}");
        }
    }
    if let Some(path) = std::env::var_os("GP104_STOCK_THERMAL_DEVICE_GROUP") {
        let mut devices = vec![0; nv_rs_core::gpu::gp107_clock_thermal::DEVICE_GROUP_BYTES];
        board.thermal.serialize_devices(&mut devices).unwrap();
        let stock = std::fs::read(path).unwrap();
        assert_eq!(devices.len(), stock.len());
        // These are the only writes omitted by the GP107 serializer. The
        // stock GP104 trace writes them explicitly in all three cycles.
        let extra = [
            (0x16, 0x01),
            (0x1a, 0x04),
            (0x1e, 0xff),
            (0x1f, 0xff),
            (0x20, 0xff),
            (0x21, 0xff),
            (0x22, 0xf1),
            (0x23, 0x75),
            (0x24, 0x01),
            (0x26, 0xa8),
            (0x27, 0x02),
        ];
        for (offset, expected) in extra {
            assert_eq!(stock[offset], expected, "stock thermal byte {offset:#x}");
            devices[offset] = expected;
        }
        assert_eq!(devices, stock);
    }
    let initial_uv = gp104_board::set_live_vid_duty(&mut voltage, 0xa0, 0x57).unwrap();
    assert!(initial_uv > 0);
    if let Some(path) = std::env::var_os("GP104_STOCK_RAIL_GROUP") {
        assert_eq!(
            &voltage[gp107_voltage::DEVICE_GROUP_BYTES..][..gp107_voltage::RAIL_GROUP_BYTES],
            std::fs::read(path).unwrap(),
        );
    }
    assert_eq!(board.fll.gpc, 4);
    assert_eq!(board.fll.xbar, 1);
    assert_eq!(board.fll.sys, 1);
    assert_eq!(board.pstates.boost_clock(0).unwrap().frequency_mhz, 3012);
    let mut fll = vec![0; gp107_clock_fll::GROUP_BYTES];
    gp107_clock_fll::serialize_gp104_group(
        &rom[..layout.logical_bytes],
        &board.domains,
        0x3e,
        &mut fll,
    )
    .unwrap();
    assert_eq!(fll[2], 4);
    if let Some(path) = std::env::var_os("GP104_STOCK_FLL_GROUP") {
        assert_eq!(fll, std::fs::read(path).unwrap());
    }
    let mut control = vec![0; gp107_clock_control::GROUP_BYTES];
    gp107_clock_control::serialize_gp104_group(
        &rom[..layout.logical_bytes],
        &board.domains,
        0x3e,
        &mut control,
    )
    .unwrap();
    if let Some(path) = std::env::var_os("GP104_STOCK_CONTROL_GROUP") {
        assert_eq!(control, std::fs::read(path).unwrap());
    }
    let mut programs = vec![0; gp107_clock_programs::GROUP_BYTES];
    board
        .programs
        .serialize_gp104_group(&board.domains, gp107_clock_fll::LUT_POINTS, &mut programs)
        .unwrap();
    if let Some(path) = std::env::var_os("GP104_STOCK_PROGRAM_GROUP") {
        let stock = std::fs::read(path).unwrap();
        assert_eq!(programs.len(), stock.len());
        for (offset, (actual, expected)) in programs.into_iter().zip(stock).enumerate() {
            let within = offset.checked_sub(0x30).map(|n| n % 0xb0);
            // GP107's class-02 parser identifies byte 0x0f as alignment
            // padding. The slave-slot spare bytes also vary between stock
            // initialization cycles on this same card.
            if matches!(within, Some(0x0f | 0x5f | 0x63 | 0x67 | 0x6b)) {
                continue;
            }
            assert_eq!(actual, expected, "GP104 program byte {offset:#x}");
        }
    }
}
