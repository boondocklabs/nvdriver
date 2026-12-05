// SPDX-License-Identifier: MIT
//! Original GV100 fuse selector branches, with symbolic RM function IDs.
//! The match states preserve joins in the source-derived C control flow.

#![allow(unused_assignments, unused_parens, unused_variables)]

use super::{Input, Slots};

pub(crate) fn _nv005974rm(slots: &mut Slots, input: Input) {
    let mut b_var2: u8 = 0;
    let mut b_var4: u8 = 0;
    let mut b_var11: bool = false;
    let mut pc_var9: u32 = 0;
    let mut s_var3: i8 = 0;
    let mut u_var1: u16 = 0;
    let mut u_var5: u16 = 0;
    let mut u_var6: u32 = 0;
    let mut u_var7: u32 = 0;
    let mut u_var8: u32 = 0;
    let mut u_var10: u64 = 0;
    let mut block = 0;
    loop {
        block = match block {
            0 => {
                u_var5 = input.chip;
                u_var1 = ((u_var5 as i32).wrapping_shr((5i32) as u32) as u16);
                u_var7 = (u_var5 as u32);
                b_var2 = (u_var5 as u8);
                if ((u_var1 as i32) == 1i32) {
                    u_var6 = (u_var7 & 0x1fu32);
                    if (u_var6 == 10u32) {
                        slots[0x100 / 8] = 29_040;
                        62
                    } else {
                        if (((0x3e8u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            if (((7u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                                1
                            } else {
                                if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64)
                                {
                                    5
                                } else {
                                    3
                                }
                            }
                        } else {
                            slots[0x100 / 8] = 29_045;
                            62
                        }
                    }
                } else {
                    if ((u_var1 as i32) == 0i32) {
                        if (((0x1f000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                            == 0u64)
                        {
                            if (((0xe0000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                                == 0u64)
                            {
                                5
                            } else {
                                1
                            }
                        } else {
                            slots[0x100 / 8] = 29_043;
                            slots[0x108 / 8] = 29_034;
                            2
                        }
                    } else {
                        if (((u_var1 as i32) == 2i32)
                            && (((0x3e6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                                != 0u64))
                        {
                            3
                        } else {
                            5
                        }
                    }
                }
            }
            // LAB_06d56dd0
            1 => {
                slots[0x100 / 8] = 29_044;
                6
            }
            // LAB_06d55bd8
            2 => {
                u_var10 = ((0xff000000i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                65
            }
            // LAB_06d55ee9
            3 => {
                slots[0x100 / 8] = 29_042;
                if ((u_var1 as i32) != 2i32) {
                    7
                } else {
                    4
                }
            }
            // LAB_06d55f48
            4 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (((0x3e0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    if (((6u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        slots[0x108 / 8] = 29_034;
                        8
                    } else {
                        63
                    }
                } else {
                    slots[0x108 / 8] = 29_033;
                    if (((6u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        8
                    } else {
                        64
                    }
                }
            }
            // LAB_06d55f37
            5 => {
                slots[0x100 / 8] = 29_041;
                6
            }
            // LAB_06d55f42
            6 => {
                if ((u_var1 as i32) == 2i32) {
                    4
                } else {
                    7
                }
            }
            // LAB_06d55f00
            7 => {
                if ((u_var1 as i32) == 1i32) {
                    62
                } else {
                    slots[0x108 / 8] = 29_034;
                    if ((u_var1 as i32) == 0i32) {
                        2
                    } else {
                        8
                    }
                }
            }
            // LAB_06d55bec
            8 => {
                slots[0x110 / 8] = 28_948;
                9
            }
            // LAB_06d55bf7
            9 => {
                if ((u_var1 as i32) != 0i32) {
                    66
                } else {
                    10
                }
            }
            // LAB_06d55c00
            10 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (u_var6 != 0x1du32) {
                    if (((0x3000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                        slots[0x118 / 8] = 29_001;
                        12
                    } else {
                        if (((0x1c000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                            slots[0x118 / 8] = 29_002;
                            12
                        } else {
                            if (((0xc0000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                                67
                            } else {
                                11
                            }
                        }
                    }
                } else {
                    slots[0x118 / 8] = 29_003;
                    12
                }
            }
            // LAB_06d56e8e
            11 => {
                slots[0x118 / 8] = 29_004;
                68
            }
            // LAB_06d560f3
            12 => {
                slots[0x120 / 8] = 29_008;
                if (((u_var1 as i32) != 0i32)
                    || (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64))
                {
                    13
                } else {
                    slots[0x128 / 8] = 29_027;
                    14
                }
            }
            // LAB_06d55d08
            13 => {
                slots[0x128 / 8] = 29_026;
                77
            }
            // LAB_06d56021
            14 => {
                if ((u_var1 as i32) == 1i32) {
                    78
                } else {
                    15
                }
            }
            // LAB_06d55d1d
            15 => {
                if ((u_var1 as i32) == 0i32) {
                    s_var3 = ((u_var7 & 0x1fu32) as i8);
                    if (((0x1f000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        pc_var9 = 29_060;
                        if (((0xe0000000u64).wrapping_shr((s_var3 as i32) as u32) & 1u64) == 0u64) {
                            pc_var9 = 29_058;
                            17
                        } else {
                            17
                        }
                    } else {
                        slots[0x130 / 8] = 29_059;
                        18
                    }
                } else {
                    slots[0x130 / 8] = 29_058;
                    slots[0x138 / 8] = 28_966;
                    if ((u_var1 as i32) != 2i32) {
                        20
                    } else {
                        pc_var9 = 28_927;
                        if (((0x3e0u64).wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32) & 1u64)
                            == 0u64)
                        {
                            pc_var9 = 28_926;
                            16
                        } else {
                            16
                        }
                    }
                }
            }
            16 => {
                slots[0x140 / 8] = pc_var9;
                21
            }
            17 => {
                slots[0x130 / 8] = pc_var9;
                18
            }
            18 => {
                pc_var9 = 28_967;
                if (((0xfd000000u64).wrapping_shr((s_var3 as i32) as u32) & 1u64) == 0u64) {
                    pc_var9 = 28_966;
                    19
                } else {
                    19
                }
            }
            19 => {
                slots[0x138 / 8] = pc_var9;
                20
            }
            // LAB_06d55d69
            20 => {
                slots[0x140 / 8] = 28_926;
                21
            }
            21 => {
                slots[0x148 / 8] = 29_054;
                22
            }
            // LAB_06d55d7f
            22 => {
                slots[0x150 / 8] = 28_946;
                if ((u_var1 as i32) != 0i32) {
                    if ((u_var1 as i32) == 1i32) {
                        85
                    } else {
                        slots[0x158 / 8] = 29_051;
                        slots[0x160 / 8] = 29_020;
                        if ((u_var1 as i32) == 0i32) {
                            23
                        } else {
                            if ((u_var1 as i32) != 1i32) {
                                slots[0x168 / 8] = 29_046;
                                slots[0x170 / 8] = 28_944;
                                26
                            } else {
                                88
                            }
                        }
                    }
                } else {
                    if (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        slots[0x158 / 8] = 29_051;
                        slots[0x160 / 8] = 29_020;
                        23
                    } else {
                        slots[0x158 / 8] = 29_050;
                        slots[0x160 / 8] = 29_020;
                        23
                    }
                }
            }
            // LAB_06d55dbd
            23 => {
                pc_var9 = 29_047;
                b_var11 = (((0xff000000u64).wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32)
                    & 1u64)
                    == 0u64);
                if b_var11 {
                    pc_var9 = 29_046;
                    24
                } else {
                    24
                }
            }
            24 => {
                slots[0x168 / 8] = pc_var9;
                pc_var9 = 28_945;
                if b_var11 {
                    pc_var9 = 28_944;
                    25
                } else {
                    25
                }
            }
            25 => {
                slots[0x170 / 8] = pc_var9;
                26
            }
            // LAB_06d55dff
            26 => {
                slots[0x178 / 8] = 28_988;
                if ((u_var1 as i32) != 2i32) {
                    slots[0x180 / 8] = 28_930;
                    if ((u_var1 as i32) != 0i32) {
                        slots[0x188 / 8] = 28_989;
                        93
                    } else {
                        if (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                            == 0u64)
                        {
                            92
                        } else {
                            slots[0x188 / 8] = 28_990;
                            27
                        }
                    }
                } else {
                    slots[0x188 / 8] = 28_989;
                    pc_var9 = 28_930;
                    if (((0xfe6u64).wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32) & 1u64)
                        != 0u64)
                    {
                        pc_var9 = 28_931;
                        28
                    } else {
                        28
                    }
                }
            }
            // LAB_06d55e47
            27 => {
                slots[0x190 / 8] = 28_933;
                slots[0x198 / 8] = 28_919;
                slots[0x1a0 / 8] = 28_917;
                slots[0x1a8 / 8] = 28_915;
                slots[0x1b0 / 8] = 28_911;
                slots[0x1b8 / 8] = 28_913;
                slots[0x1c0 / 8] = 28_893;
                slots[0x1c8 / 8] = 28_897;
                slots[0x1d0 / 8] = 28_895;
                slots[0x1d8 / 8] = 28_891;
                100
            }
            28 => {
                slots[0x180 / 8] = pc_var9;
                29
            }
            // LAB_06d56874
            29 => {
                slots[0x190 / 8] = 28_932;
                slots[0x198 / 8] = 28_920;
                slots[0x1a0 / 8] = 28_918;
                slots[0x1a8 / 8] = 28_916;
                slots[0x1b0 / 8] = 28_912;
                slots[0x1b8 / 8] = 28_914;
                slots[0x1c0 / 8] = 28_894;
                slots[0x1c8 / 8] = 28_898;
                slots[0x1d0 / 8] = 28_896;
                slots[0x1d8 / 8] = 28_892;
                if ((u_var1 as i32) != 2i32) {
                    100
                } else {
                    if (((0xfe6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        slots[0x1e0 / 8] = 28_901;
                        101
                    } else {
                        slots[0x1e0 / 8] = 28_902;
                        if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            102
                        } else {
                            30
                        }
                    }
                }
            }
            // LAB_06d5691f
            30 => {
                slots[0x1e8 / 8] = 28_922;
                31
            }
            // joined_r0x06d56d4b
            31 => {
                if (((0x3e6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x1f0 / 8] = 28_889;
                    if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        32
                    } else {
                        34
                    }
                } else {
                    slots[0x1f0 / 8] = 28_890;
                    if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        34
                    } else {
                        32
                    }
                }
            }
            // LAB_06d56d70
            32 => {
                slots[0x1f8 / 8] = 28_907;
                if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    35
                } else {
                    slots[0x200 / 8] = 28_899;
                    if (((0x3e6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        36
                    } else {
                        33
                    }
                }
            }
            // LAB_06d56da9
            33 => {
                slots[0x208 / 8] = 28_909;
                if (((0x3e6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    103
                } else {
                    37
                }
            }
            // LAB_06d56953
            34 => {
                slots[0x1f8 / 8] = 28_908;
                35
            }
            // LAB_06d5695e
            35 => {
                slots[0x200 / 8] = 28_900;
                if (((0x3e6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    33
                } else {
                    36
                }
            }
            // LAB_06d56978
            36 => {
                slots[0x208 / 8] = 28_910;
                37
            }
            37 => {
                slots[0x210 / 8] = 28_904;
                slots[0x218 / 8] = 28_906;
                slots[0x220 / 8] = 28_951;
                38
            }
            // joined_r0x06d56240
            38 => {
                if ((u_var1 as i32) == 0i32) {
                    s_var3 = ((u_var7 & 0x1fu32) as i8);
                    if ((u_var7 & 0x1fu32) == 0x18u32) {
                        slots[0x228 / 8] = 28_924;
                        42
                    } else {
                        pc_var9 = 28_923;
                        if (((0xfc000000u64).wrapping_shr((s_var3 as i32) as u32) & 1u64) != 0u64) {
                            pc_var9 = 28_925;
                            41
                        } else {
                            41
                        }
                    }
                } else {
                    if ((u_var1 as i32) == 1i32) {
                        107
                    } else {
                        slots[0x228 / 8] = 28_923;
                        slots[0x230 / 8] = 29_029;
                        if ((u_var1 as i32) != 2i32) {
                            44
                        } else {
                            if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                                slots[0x238 / 8] = 29_022;
                                45
                            } else {
                                slots[0x238 / 8] = 29_023;
                                slots[0x240 / 8] = 28_972;
                                39
                            }
                        }
                    }
                }
            }
            // LAB_06d56a01
            39 => {
                slots[0x248 / 8] = 28_975;
                pc_var9 = 28_978;
                slots[0x250 / 8] = 28_981;
                slots[0x258 / 8] = 28_984;
                slots[0x260 / 8] = 28_969;
                40
            }
            // LAB_06d56a34
            40 => {
                slots[0x268 / 8] = pc_var9;
                if (((0xc00u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    110
                } else {
                    if (((0x3e6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        112
                    } else {
                        47
                    }
                }
            }
            41 => {
                slots[0x228 / 8] = pc_var9;
                42
            }
            42 => {
                pc_var9 = 29_028;
                if (((0xff000000u64).wrapping_shr((s_var3 as i32) as u32) & 1u64) == 0u64) {
                    pc_var9 = 29_029;
                    43
                } else {
                    43
                }
            }
            43 => {
                slots[0x230 / 8] = pc_var9;
                44
            }
            // LAB_06d56283
            44 => {
                slots[0x238 / 8] = 29_022;
                if ((u_var1 as i32) == 1i32) {
                    if ((u_var7 & 0x1fu32) != 0x1cu32) {
                        109
                    } else {
                        111
                    }
                } else {
                    if ((u_var1 as i32) == 2i32) {
                        45
                    } else {
                        slots[0x240 / 8] = 28_971;
                        slots[0x248 / 8] = 28_974;
                        slots[0x250 / 8] = 28_980;
                        slots[0x258 / 8] = 28_983;
                        slots[0x260 / 8] = 28_968;
                        slots[0x268 / 8] = 28_977;
                        47
                    }
                }
            }
            // LAB_06d5733b
            45 => {
                b_var11 =
                    (((6u64).wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32) & 1u64) != 0u64);
                pc_var9 = 28_972;
                if !(b_var11) {
                    pc_var9 = 28_971;
                    46
                } else {
                    46
                }
            }
            46 => {
                slots[0x240 / 8] = pc_var9;
                if b_var11 {
                    39
                } else {
                    slots[0x248 / 8] = 28_974;
                    pc_var9 = 28_977;
                    slots[0x250 / 8] = 28_980;
                    slots[0x258 / 8] = 28_983;
                    slots[0x260 / 8] = 28_968;
                    40
                }
            }
            // LAB_06d562e4
            47 => {
                slots[0x270 / 8] = 28_936;
                48
            }
            // LAB_06d562ef
            48 => {
                if ((u_var1 as i32) == 1i32) {
                    113
                } else {
                    49
                }
            }
            // LAB_06d562f9
            49 => {
                if ((u_var1 as i32) != 2i32) {
                    slots[0x278 / 8] = 28_942;
                    slots[0x280 / 8] = 29_037;
                    slots[0x288 / 8] = 29_035;
                    slots[0x290 / 8] = 29_048;
                    50
                } else {
                    u_var6 = (u_var7 & 0x1fu32);
                    s_var3 = (u_var6 as i8);
                    pc_var9 = 28_940;
                    if (((0xfe6u64).wrapping_shr((s_var3 as i32) as u32) & 1u64) == 0u64) {
                        pc_var9 = 28_942;
                        53
                    } else {
                        53
                    }
                }
            }
            // LAB_06d5632f
            50 => {
                slots[0x298 / 8] = 28_992;
                if ((u_var1 as i32) == 1i32) {
                    123
                } else {
                    if ((u_var1 as i32) == 2i32) {
                        if (((0x3e6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            57
                        } else {
                            slots[0x2a0 / 8] = 29_053;
                            if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                                58
                            } else {
                                51
                            }
                        }
                    } else {
                        slots[0x2a0 / 8] = 29_052;
                        slots[0x2a8 / 8] = 29_011;
                        52
                    }
                }
            }
            // LAB_06d5713f
            51 => {
                slots[0x2a8 / 8] = 29_011;
                122
            }
            // LAB_06d56364
            52 => {
                slots[0x2b0 / 8] = 29_014;
                slots[0x2b8 / 8] = 28_953;
                slots[0x2c0 / 8] = 28_959;
                if ((u_var1 as i32) != 1i32) {
                    slots[0x2c8 / 8] = 28_957;
                    130
                } else {
                    u_var6 =
                        ((0x60000000i64).wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32) as u32);
                    127
                }
            }
            53 => {
                slots[0x278 / 8] = pc_var9;
                if (((0x3e0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x288 / 8] = 29_035;
                    pc_var9 = 29_038;
                    if (((6u64).wrapping_shr((s_var3 as i32) as u32) & 1u64) == 0u64) {
                        pc_var9 = 29_037;
                        54
                    } else {
                        54
                    }
                } else {
                    slots[0x280 / 8] = 29_039;
                    slots[0x288 / 8] = 29_035;
                    55
                }
            }
            54 => {
                slots[0x280 / 8] = pc_var9;
                55
            }
            55 => {
                b_var11 = (((6u64).wrapping_shr((s_var3 as i32) as u32) & 1u64) == 0u64);
                pc_var9 = 29_049;
                if b_var11 {
                    pc_var9 = 29_048;
                    56
                } else {
                    56
                }
            }
            56 => {
                slots[0x290 / 8] = pc_var9;
                if b_var11 {
                    50
                } else {
                    slots[0x298 / 8] = 28_991;
                    if (((0x3e6u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        57
                    } else {
                        slots[0x2a0 / 8] = 29_053;
                        58
                    }
                }
            }
            // LAB_06d57120
            57 => {
                slots[0x2a0 / 8] = 29_052;
                if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    51
                } else {
                    58
                }
            }
            // LAB_06d56c06
            58 => {
                slots[0x2a8 / 8] = 29_012;
                u_var6 = 1u32;
                pc_var9 = 29_015;
                59
            }
            // LAB_06d56c1d
            59 => {
                slots[0x2b0 / 8] = pc_var9;
                if (((0xc00u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        pc_var9 = 28_953;
                        if (u_var6 != 0u32) {
                            pc_var9 = 28_954;
                            60
                        } else {
                            60
                        }
                    } else {
                        slots[0x2b8 / 8] = 28_955;
                        61
                    }
                } else {
                    slots[0x2b8 / 8] = 28_956;
                    61
                }
            }
            60 => {
                slots[0x2b8 / 8] = pc_var9;
                u_var6 = (((6i64).wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32) as u32) & 1u32);
                61
            }
            61 => {
                if (u_var6 == 0u32) {
                    slots[0x2c0 / 8] = 28_959;
                    128
                } else {
                    slots[0x2c0 / 8] = 28_960;
                    slots[0x2c8 / 8] = 28_958;
                    129
                }
            }
            // LAB_06d55c49
            62 => {
                if (((0x60000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    63
                } else {
                    slots[0x108 / 8] = 29_034;
                    u_var10 = ((0x3efi64).wrapping_shr(((u_var5 as i32) & 0x1fi32) as u32) as u64);
                    65
                }
            }
            // LAB_06d55f87
            63 => {
                slots[0x108 / 8] = 29_031;
                64
            }
            // LAB_06d55f92
            64 => {
                slots[0x110 / 8] = 28_949;
                9
            }
            // joined_r0x06d55c71
            65 => {
                if ((u_var10 & 1u64) == 0u64) {
                    8
                } else {
                    slots[0x110 / 8] = 28_950;
                    if ((u_var1 as i32) == 0i32) {
                        10
                    } else {
                        66
                    }
                }
            }
            // LAB_06d55c8b
            66 => {
                if ((u_var1 as i32) == 1i32) {
                    u_var6 = (u_var7 & 0x1fu32);
                    u_var10 = ((0x80000000i64).wrapping_shr(((u_var6 as i8) as i32) as u32) as u64);
                    u_var8 = ((u_var10 as u32) & 1u32);
                    if (u_var6 == 3u32) {
                        slots[0x118 / 8] = 29_006;
                        74
                    } else {
                        if (u_var6 == 10u32) {
                            slots[0x118 / 8] = 28_994;
                            74
                        } else {
                            if (u_var6 == 0x1cu32) {
                                slots[0x118 / 8] = 29_000;
                                74
                            } else {
                                if ((u_var10 & 1u64) == 0u64) {
                                    if (((6u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                                        if (((0x3e0u64).wrapping_shr((u_var6) as u32) & 1u64)
                                            == 0u64)
                                        {
                                            if (((0x8f800u64).wrapping_shr((u_var6) as u32) & 1u64)
                                                == 0u64)
                                            {
                                                if (((0x9f00000u64).wrapping_shr((u_var6) as u32)
                                                    & 1u64)
                                                    == 0u64)
                                                {
                                                    if (((u_var5 as i32) & 0x1fi32) == 0i32) {
                                                        11
                                                    } else {
                                                        67
                                                    }
                                                } else {
                                                    slots[0x118 / 8] = 28_993;
                                                    74
                                                }
                                            } else {
                                                slots[0x118 / 8] = 28_995;
                                                74
                                            }
                                        } else {
                                            slots[0x118 / 8] = 29_007;
                                            74
                                        }
                                    } else {
                                        slots[0x118 / 8] = 29_005;
                                        74
                                    }
                                } else {
                                    slots[0x118 / 8] = 28_997;
                                    74
                                }
                            }
                        }
                    }
                } else {
                    if ((u_var1 as i32) == 2i32) {
                        u_var5 = (((u_var5 as i32) & 0x1fi32) as u16);
                        b_var4 = (u_var5 as u8);
                        if (((0xc00u64).wrapping_shr((u_var5 as i32) as u32) & 1u64) == 0u64) {
                            pc_var9 = 28_996;
                            if (((0x3e0u64).wrapping_shr((b_var4 as i32) as u32) & 1u64) != 0u64) {
                                pc_var9 = 28_998;
                                71
                            } else {
                                71
                            }
                        } else {
                            slots[0x118 / 8] = 28_999;
                            72
                        }
                    } else {
                        67
                    }
                }
            }
            // LAB_06d5744a
            67 => {
                slots[0x118 / 8] = 28_996;
                68
            }
            // LAB_06d56e99
            68 => {
                if ((u_var1 as i32) == 1i32) {
                    u_var8 = (((0x80000000i64).wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32)
                        as u32)
                        & 1u32);
                    74
                } else {
                    if ((u_var1 as i32) != 2i32) {
                        12
                    } else {
                        b_var4 = (((b_var2 as i32) & 0x1fi32) as u8);
                        69
                    }
                }
            }
            // LAB_06d56eb2
            69 => {
                pc_var9 = 29_008;
                if (((6u64).wrapping_shr((b_var4 as i32) as u32) & 1u64) != 0u64) {
                    pc_var9 = 29_009;
                    70
                } else {
                    70
                }
            }
            70 => {
                slots[0x120 / 8] = pc_var9;
                73
            }
            71 => {
                slots[0x118 / 8] = pc_var9;
                72
            }
            72 => {
                if (((0xfe0u64).wrapping_shr((u_var5 as i32) as u32) & 1u64) == 0u64) {
                    69
                } else {
                    slots[0x120 / 8] = 29_010;
                    73
                }
            }
            73 => {
                if (((0xc00u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    13
                } else {
                    76
                }
            }
            // LAB_06d55fd3
            74 => {
                pc_var9 = 29_008;
                if (((0x60000000u64).wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32) & 1u64)
                    != 0u64)
                {
                    pc_var9 = 29_009;
                    75
                } else {
                    75
                }
            }
            75 => {
                slots[0x120 / 8] = pc_var9;
                if (u_var8 == 0u32) {
                    if (((0x3efu64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        slots[0x128 / 8] = 29_027;
                        14
                    } else {
                        13
                    }
                } else {
                    76
                }
            }
            76 => {
                slots[0x128 / 8] = 29_025;
                77
            }
            // LAB_06d55d13
            77 => {
                if ((u_var1 as i32) != 1i32) {
                    15
                } else {
                    78
                }
            }
            // LAB_06d5602b
            78 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (u_var6 == 10u32) {
                    slots[0x130 / 8] = 29_057;
                    80
                } else {
                    if (((0x3e8u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        pc_var9 = 29_060;
                        if (((7u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) == 0u64) {
                            pc_var9 = 29_058;
                            79
                        } else {
                            79
                        }
                    } else {
                        slots[0x130 / 8] = 29_061;
                        80
                    }
                }
            }
            79 => {
                slots[0x130 / 8] = pc_var9;
                80
            }
            80 => {
                pc_var9 = 28_966;
                if (((0x3efu64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) != 0u64) {
                    pc_var9 = 28_967;
                    81
                } else {
                    81
                }
            }
            81 => {
                slots[0x138 / 8] = pc_var9;
                if (((0x9f8f800u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x140 / 8] = 28_926;
                    82
                } else {
                    slots[0x140 / 8] = 28_927;
                    82
                }
            }
            82 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (u_var6 == 13u32) {
                    slots[0x148 / 8] = 29_056;
                    84
                } else {
                    pc_var9 = 29_054;
                    if (((0x1f00800u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64)
                        != 0u64)
                    {
                        pc_var9 = 29_055;
                        83
                    } else {
                        83
                    }
                }
            }
            83 => {
                slots[0x148 / 8] = pc_var9;
                84
            }
            84 => {
                if (((0x8080000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    22
                } else {
                    slots[0x150 / 8] = 28_947;
                    85
                }
            }
            // LAB_06d563c2
            85 => {
                u_var6 = (u_var7 & 0x1fu32);
                pc_var9 = 29_051;
                if (((15u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) != 0u64) {
                    pc_var9 = 29_050;
                    86
                } else {
                    86
                }
            }
            86 => {
                slots[0x158 / 8] = pc_var9;
                if (((0x10000400u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    if (((0x3e0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        if (((0x8f800u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            slots[0x160 / 8] = 29_020;
                            88
                        } else {
                            slots[0x160 / 8] = 29_018;
                            88
                        }
                    } else {
                        slots[0x160 / 8] = 29_019;
                        88
                    }
                } else {
                    slots[0x160 / 8] = 29_017;
                    if (((0x3efu64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                        89
                    } else {
                        87
                    }
                }
            }
            // LAB_06d5640c
            87 => {
                slots[0x168 / 8] = 29_046;
                slots[0x170 / 8] = 28_944;
                90
            }
            // joined_r0x06d567e0
            88 => {
                if (((0x3efu64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    87
                } else {
                    89
                }
            }
            // LAB_06d56455
            89 => {
                slots[0x168 / 8] = 29_047;
                slots[0x170 / 8] = 28_945;
                90
            }
            90 => {
                u_var6 = (u_var7 & 0x1fu32);
                pc_var9 = 28_988;
                if (u_var6 == 10u32) {
                    pc_var9 = 28_987;
                    91
                } else {
                    91
                }
            }
            91 => {
                slots[0x178 / 8] = pc_var9;
                if (((0xf9f8fc00u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x180 / 8] = 28_930;
                    if (((0x7efu64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                        94
                    } else {
                        slots[0x188 / 8] = 28_989;
                        96
                    }
                } else {
                    slots[0x180 / 8] = 28_931;
                    if (((0x7efu64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        92
                    } else {
                        94
                    }
                }
            }
            // LAB_06d56130
            92 => {
                slots[0x188 / 8] = 28_989;
                if ((u_var1 as i32) == 0i32) {
                    if (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        27
                    } else {
                        slots[0x190 / 8] = 28_932;
                        slots[0x198 / 8] = 28_920;
                        slots[0x1a0 / 8] = 28_918;
                        slots[0x1a8 / 8] = 28_916;
                        slots[0x1b0 / 8] = 28_912;
                        slots[0x1b8 / 8] = 28_914;
                        slots[0x1c0 / 8] = 28_894;
                        slots[0x1c8 / 8] = 28_898;
                        slots[0x1d0 / 8] = 28_896;
                        slots[0x1d8 / 8] = 28_892;
                        100
                    }
                } else {
                    93
                }
            }
            // LAB_06d56f08
            93 => {
                if ((u_var1 as i32) != 1i32) {
                    29
                } else {
                    96
                }
            }
            // LAB_06d564b0
            94 => {
                slots[0x188 / 8] = 28_990;
                if (((0x3efu64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    97
                } else {
                    95
                }
            }
            // LAB_06d56f26
            95 => {
                slots[0x190 / 8] = 28_932;
                if (((0x3efu64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    98
                } else {
                    slots[0x198 / 8] = 28_920;
                    slots[0x1a0 / 8] = 28_918;
                    slots[0x1a8 / 8] = 28_916;
                    slots[0x1b0 / 8] = 28_912;
                    slots[0x1b8 / 8] = 28_914;
                    slots[0x1c0 / 8] = 28_894;
                    slots[0x1c8 / 8] = 28_898;
                    slots[0x1d0 / 8] = 28_896;
                    slots[0x1d8 / 8] = 28_892;
                    99
                }
            }
            // LAB_06d56f12
            96 => {
                if (((0x3efu64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    95
                } else {
                    97
                }
            }
            // LAB_06d564ca
            97 => {
                slots[0x190 / 8] = 28_933;
                98
            }
            // LAB_06d564d5
            98 => {
                slots[0x198 / 8] = 28_919;
                slots[0x1a0 / 8] = 28_917;
                slots[0x1a8 / 8] = 28_915;
                slots[0x1b0 / 8] = 28_911;
                slots[0x1b8 / 8] = 28_913;
                slots[0x1c0 / 8] = 28_893;
                slots[0x1c8 / 8] = 28_897;
                slots[0x1d0 / 8] = 28_895;
                slots[0x1d8 / 8] = 28_891;
                99
            }
            99 => {
                if (((0xe0000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    100
                } else {
                    slots[0x1e0 / 8] = 28_902;
                    104
                }
            }
            // LAB_06d561c6
            100 => {
                slots[0x1e0 / 8] = 28_901;
                if ((u_var1 as i32) == 1i32) {
                    104
                } else {
                    if ((u_var1 as i32) == 2i32) {
                        101
                    } else {
                        slots[0x1e8 / 8] = 28_921;
                        slots[0x1f0 / 8] = 28_889;
                        slots[0x1f8 / 8] = 28_907;
                        slots[0x200 / 8] = 28_899;
                        slots[0x208 / 8] = 28_909;
                        103
                    }
                }
            }
            // LAB_06d5690b
            101 => {
                if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    30
                } else {
                    102
                }
            }
            // LAB_06d56d32
            102 => {
                slots[0x1e8 / 8] = 28_921;
                31
            }
            // LAB_06d5621c
            103 => {
                slots[0x210 / 8] = 28_903;
                slots[0x218 / 8] = 28_905;
                slots[0x220 / 8] = 28_951;
                38
            }
            // joined_r0x06d571fe
            104 => {
                if (((0x60000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x1e8 / 8] = 28_921;
                    if (((0x60000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        105
                    } else {
                        slots[0x1f0 / 8] = 28_889;
                        slots[0x1f8 / 8] = 28_907;
                        slots[0x200 / 8] = 28_899;
                        slots[0x208 / 8] = 28_909;
                        slots[0x210 / 8] = 28_903;
                        slots[0x218 / 8] = 28_905;
                        106
                    }
                } else {
                    slots[0x1e8 / 8] = 28_922;
                    105
                }
            }
            // LAB_06d5656c
            105 => {
                slots[0x1f0 / 8] = 28_890;
                slots[0x1f8 / 8] = 28_908;
                slots[0x200 / 8] = 28_900;
                slots[0x208 / 8] = 28_910;
                slots[0x210 / 8] = 28_904;
                slots[0x218 / 8] = 28_906;
                106
            }
            106 => {
                if ((u_var7 & 0x1fu32) == 10u32) {
                    slots[0x220 / 8] = 28_952;
                    107
                } else {
                    slots[0x220 / 8] = 28_951;
                    107
                }
            }
            // LAB_06d565c2
            107 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (((0x3efu64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x228 / 8] = 28_923;
                    pc_var9 = 29_029;
                    108
                } else {
                    slots[0x228 / 8] = 28_925;
                    pc_var9 = 29_028;
                    108
                }
            }
            108 => {
                slots[0x230 / 8] = pc_var9;
                if (u_var6 != 0x1cu32) {
                    if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        44
                    } else {
                        slots[0x238 / 8] = 29_023;
                        109
                    }
                } else {
                    slots[0x238 / 8] = 29_024;
                    111
                }
            }
            // LAB_06d56fca
            109 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x240 / 8] = 28_971;
                    slots[0x248 / 8] = 28_974;
                    slots[0x250 / 8] = 28_980;
                    slots[0x258 / 8] = 28_983;
                    slots[0x260 / 8] = 28_968;
                    slots[0x268 / 8] = 28_977;
                    if (u_var6 != 0x1fu32) {
                        47
                    } else {
                        110
                    }
                } else {
                    slots[0x240 / 8] = 28_972;
                    slots[0x248 / 8] = 28_975;
                    slots[0x250 / 8] = 28_981;
                    slots[0x258 / 8] = 28_984;
                    slots[0x260 / 8] = 28_969;
                    slots[0x268 / 8] = 28_978;
                    if (u_var6 != 0x1fu32) {
                        112
                    } else {
                        110
                    }
                }
            }
            // LAB_06d57028
            110 => {
                slots[0x270 / 8] = 28_934;
                48
            }
            // LAB_06d565fe
            111 => {
                slots[0x240 / 8] = 28_973;
                slots[0x248 / 8] = 28_976;
                slots[0x250 / 8] = 28_982;
                slots[0x258 / 8] = 28_985;
                slots[0x260 / 8] = 28_970;
                slots[0x268 / 8] = 28_979;
                if ((u_var7 & 0x1fu32) == 0x1fu32) {
                    110
                } else {
                    if (((0x60000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        47
                    } else {
                        112
                    }
                }
            }
            // LAB_06d56658
            112 => {
                slots[0x270 / 8] = 28_935;
                if ((u_var1 as i32) != 1i32) {
                    49
                } else {
                    113
                }
            }
            // LAB_06d5666d
            113 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (((0x19f8fc00u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    pc_var9 = 28_940;
                    if (((0xe0000000u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64)
                        == 0u64)
                    {
                        pc_var9 = 28_942;
                        114
                    } else {
                        114
                    }
                } else {
                    slots[0x278 / 8] = 28_941;
                    115
                }
            }
            114 => {
                slots[0x278 / 8] = pc_var9;
                115
            }
            115 => {
                pc_var9 = 29_038;
                u_var10 = ((0x60000000i64).wrapping_shr(((u_var6 as i8) as i32) as u32) as u64);
                if ((u_var10 & 1u64) == 0u64) {
                    pc_var9 = 29_037;
                    116
                } else {
                    116
                }
            }
            116 => {
                slots[0x280 / 8] = pc_var9;
                pc_var9 = 29_036;
                if (u_var6 != 0x1cu32) {
                    pc_var9 = 29_035;
                    117
                } else {
                    117
                }
            }
            117 => {
                slots[0x288 / 8] = pc_var9;
                if ((u_var10 & 1u64) == 0u64) {
                    slots[0x290 / 8] = 29_048;
                    slots[0x298 / 8] = 28_992;
                    123
                } else {
                    slots[0x290 / 8] = 29_049;
                    slots[0x298 / 8] = 28_991;
                    118
                }
            }
            // LAB_06d56ce6
            118 => {
                slots[0x2a0 / 8] = 29_053;
                if ((u_var7 & 0x1fu32) == 0x1cu32) {
                    124
                } else {
                    119
                }
            }
            // LAB_06d5672c
            119 => {
                s_var3 = ((u_var7 & 0x1fu32) as i8);
                if (((0x60000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x2a8 / 8] = 29_011;
                    if ((u_var1 as i32) != 1i32) {
                        if ((u_var1 as i32) != 2i32) {
                            52
                        } else {
                            122
                        }
                    } else {
                        s_var3 = ((u_var7 & 0x1fu32) as i8);
                        if (((0x10000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                            == 0u64)
                        {
                            120
                        } else {
                            slots[0x2b0 / 8] = 29_016;
                            125
                        }
                    }
                } else {
                    slots[0x2a8 / 8] = 29_012;
                    120
                }
            }
            // LAB_06d56746
            120 => {
                pc_var9 = 29_014;
                if (((0x60000000u64).wrapping_shr((s_var3 as i32) as u32) & 1u64) != 0u64) {
                    pc_var9 = 29_015;
                    121
                } else {
                    121
                }
            }
            121 => {
                slots[0x2b0 / 8] = pc_var9;
                125
            }
            // LAB_06d5714a
            122 => {
                pc_var9 = 29_015;
                u_var10 = ((6i64).wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32) as u64);
                u_var6 = ((u_var10 as u32) & 1u32);
                if ((u_var10 & 1u64) == 0u64) {
                    pc_var9 = 29_014;
                    59
                } else {
                    59
                }
            }
            // LAB_06d56704
            123 => {
                if (((0x60000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    118
                } else {
                    slots[0x2a0 / 8] = 29_052;
                    if ((u_var7 & 0x1fu32) != 0x1cu32) {
                        119
                    } else {
                        124
                    }
                }
            }
            // LAB_06d56cfa
            124 => {
                slots[0x2a8 / 8] = 29_013;
                slots[0x2b0 / 8] = 29_016;
                125
            }
            125 => {
                u_var10 = ((0x60000000i64).wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32) as u64);
                u_var6 = (u_var10 as u32);
                if ((u_var10 & 1u64) == 0u64) {
                    slots[0x2b8 / 8] = 28_953;
                    pc_var9 = 28_959;
                    126
                } else {
                    slots[0x2b8 / 8] = 28_954;
                    pc_var9 = 28_960;
                    126
                }
            }
            126 => {
                slots[0x2c0 / 8] = pc_var9;
                127
            }
            // LAB_06d5679c
            127 => {
                if ((u_var6 & 1u32) != 0u32) {
                    slots[0x2c8 / 8] = 28_958;
                    130
                } else {
                    128
                }
            }
            // LAB_06d5704b
            128 => {
                slots[0x2c8 / 8] = 28_957;
                if ((u_var1 as i32) != 2i32) {
                    130
                } else {
                    129
                }
            }
            129 => {
                if (((0xc00u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    slots[0x2d0 / 8] = 28_965;
                    slots[0x2d8 / 8] = 28_962;
                    return;
                } else {
                    if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        slots[0x2d0 / 8] = 28_964;
                        slots[0x2d8 / 8] = 28_961;
                        return;
                    } else {
                        130
                    }
                }
            }
            // LAB_06d5639a
            130 => {
                slots[0x2d0 / 8] = 28_963;
                slots[0x2d8 / 8] = 28_961;
                return;
            }
            _ => unreachable!(),
        };
    }
}
