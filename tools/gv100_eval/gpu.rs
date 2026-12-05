// SPDX-License-Identifier: MIT
//! Original GV100 gpu selector branches, with symbolic RM function IDs.
//! The match states preserve joins in the source-derived C control flow.

#![allow(unused_assignments, unused_parens, unused_variables)]

use super::{Input, Slots};

pub(crate) fn _nv005948rm(slots: &mut Slots, input: Input) {
    let mut b_var3: u8 = 0;
    let mut b_var5: u8 = 0;
    let mut b_var10: bool = false;
    let mut pc_var8: u32 = 0;
    let mut s_var4: i8 = 0;
    let mut u_var1: u16 = 0;
    let mut u_var2: u16 = 0;
    let mut u_var6: u32 = 0;
    let mut u_var7: u32 = 0;
    let mut u_var9: u64 = 0;
    let mut block = 0;
    loop {
        block = match block {
            0 => {
                u_var1 = input.chip;
                pc_var8 = 17_071;
                if ((((input.rm as i32) & 0xffe0i32) == 0i32)
                    && (((input.rm as i32) & 0x1fi32) == 2i32))
                {
                    pc_var8 = 17_070;
                    1
                } else {
                    1
                }
            }
            1 => {
                u_var2 = ((u_var1 as i32).wrapping_shr((5i32) as u32) as u16);
                slots[0x1a0 / 8] = pc_var8;
                u_var7 = (u_var1 as u32);
                b_var3 = (u_var1 as u8);
                if ((u_var2 as i32) == 1i32) {
                    u_var6 = (u_var7 & 0x1fu32);
                    if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        slots[0x1a8 / 8] = 17_414;
                        slots[0x1b0 / 8] = 17_416;
                        slots[0x1b8 / 8] = 17_421;
                        slots[0x1c0 / 8] = 17_419;
                        if (((0xf0000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                            85
                        } else {
                            86
                        }
                    } else {
                        slots[0x1a8 / 8] = 17_415;
                        slots[0x1b0 / 8] = 17_417;
                        slots[0x1b8 / 8] = 17_422;
                        slots[0x1c0 / 8] = 17_420;
                        if (((0xf0000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            86
                        } else {
                            85
                        }
                    }
                } else {
                    if ((u_var2 as i32) != 2i32) {
                        slots[0x1a8 / 8] = 17_414;
                        slots[0x1b0 / 8] = 17_416;
                        slots[0x1b8 / 8] = 17_421;
                        slots[0x1c0 / 8] = 17_419;
                        slots[0x1c8 / 8] = 17_578;
                        2
                    } else {
                        u_var6 = (u_var7 & 0x1fu32);
                        if (((6u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            slots[0x1a8 / 8] = 17_414;
                            slots[0x1b0 / 8] = 17_416;
                            slots[0x1b8 / 8] = 17_421;
                            slots[0x1c0 / 8] = 17_419;
                            if (((0xfe6u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                                3
                            } else {
                                4
                            }
                        } else {
                            slots[0x1a8 / 8] = 17_415;
                            slots[0x1b0 / 8] = 17_417;
                            slots[0x1b8 / 8] = 17_422;
                            slots[0x1c0 / 8] = 17_420;
                            if (((0xfe6u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                                4
                            } else {
                                3
                            }
                        }
                    }
                }
            }
            // LAB_06c88bc4
            2 => {
                slots[0x1d0 / 8] = 17_574;
                89
            }
            // LAB_06c895af
            3 => {
                slots[0x1c8 / 8] = 17_577;
                5
            }
            // LAB_06c8b4bb
            4 => {
                slots[0x1c8 / 8] = 17_578;
                5
            }
            5 => {
                if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    88
                } else {
                    if (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        2
                    } else {
                        6
                    }
                }
            }
            // LAB_06c89658
            6 => {
                slots[0x1d0 / 8] = 17_573;
                if ((u_var2 as i32) != 1i32) {
                    90
                } else {
                    7
                }
            }
            // LAB_06c8966d
            7 => {
                if (((0xf0000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x1d8 / 8] = 17_632;
                    8
                } else {
                    slots[0x1d8 / 8] = 17_631;
                    8
                }
            }
            // LAB_06c8968c
            8 => {
                if (((0x9f8ffefu64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x1e0 / 8] = 17_809;
                    if (((0x9f8ffefu64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        9
                    } else {
                        slots[0x1e8 / 8] = 17_193;
                        slots[0x1f0 / 8] = 17_707;
                        10
                    }
                } else {
                    slots[0x1e0 / 8] = 17_808;
                    9
                }
            }
            // LAB_06c896a6
            9 => {
                slots[0x1e8 / 8] = 17_192;
                slots[0x1f0 / 8] = 17_706;
                10
            }
            10 => {
                if (((0x60000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    14
                } else {
                    slots[0x1f8 / 8] = 17_637;
                    11
                }
            }
            // LAB_06c896d6
            11 => {
                if (((15u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x200 / 8] = 17_111;
                    12
                } else {
                    slots[0x200 / 8] = 17_110;
                    12
                }
            }
            12 => {
                if (((0x90000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    96
                } else {
                    if (((0x9f8ffefu64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        16
                    } else {
                        13
                    }
                }
            }
            // LAB_06c88c60
            13 => {
                slots[0x208 / 8] = 17_393;
                17
            }
            // LAB_06c88c2c
            14 => {
                slots[0x1f8 / 8] = 17_636;
                15
            }
            // joined_r0x06c8b0e3
            15 => {
                if ((u_var2 as i32) == 0i32) {
                    if (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        slots[0x200 / 8] = 17_110;
                        13
                    } else {
                        slots[0x200 / 8] = 17_111;
                        16
                    }
                } else {
                    if ((u_var2 as i32) == 1i32) {
                        11
                    } else {
                        slots[0x200 / 8] = 17_111;
                        if ((u_var2 as i32) == 2i32) {
                            95
                        } else {
                            16
                        }
                    }
                }
            }
            // LAB_06c8b08b
            16 => {
                slots[0x208 / 8] = 17_391;
                17
            }
            17 => {
                if ((u_var2 as i32) != 1i32) {
                    97
                } else {
                    18
                }
            }
            // LAB_06c897b5
            18 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (((0x9f8ffe0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    if (((0x90000000u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64)
                        != 0u64)
                    {
                        100
                    } else {
                        u_var9 = ((15i64).wrapping_shr((u_var6) as u32) as u64);
                        98
                    }
                } else {
                    slots[0x210 / 8] = 17_726;
                    19
                }
            }
            // LAB_06c897e0
            19 => {
                u_var6 = (u_var7 & 0x1fu32);
                pc_var8 = 17_598;
                if (((0x90000000u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) == 0u64) {
                    pc_var8 = 17_599;
                    20
                } else {
                    20
                }
            }
            20 => {
                slots[0x218 / 8] = pc_var8;
                if (u_var6 == 0x1cu32) {
                    slots[0x220 / 8] = 17_719;
                    21
                } else {
                    if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        slots[0x220 / 8] = 17_717;
                        21
                    } else {
                        slots[0x220 / 8] = 17_718;
                        21
                    }
                }
            }
            21 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (((0x9f8ffe0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    pc_var8 = 17_741;
                    if (((0x90000000u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64)
                        != 0u64)
                    {
                        pc_var8 = 17_742;
                        22
                    } else {
                        22
                    }
                } else {
                    slots[0x228 / 8] = 17_743;
                    23
                }
            }
            22 => {
                slots[0x228 / 8] = pc_var8;
                23
            }
            23 => {
                if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x230 / 8] = 17_737;
                    slots[0x238 / 8] = 17_593;
                    24
                } else {
                    slots[0x230 / 8] = 17_738;
                    slots[0x238 / 8] = 17_594;
                    24
                }
            }
            // LAB_06c89857
            24 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (((0x3e0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x240 / 8] = 17_721;
                    slots[0x248 / 8] = 17_746;
                    slots[0x250 / 8] = 17_555;
                    slots[0x258 / 8] = 17_553;
                    slots[0x260 / 8] = 17_619;
                    slots[0x268 / 8] = 17_607;
                    if (((0x9f8fc00u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        25
                    } else {
                        27
                    }
                } else {
                    slots[0x240 / 8] = 17_720;
                    slots[0x248 / 8] = 17_747;
                    slots[0x250 / 8] = 17_556;
                    slots[0x258 / 8] = 17_554;
                    slots[0x260 / 8] = 17_618;
                    slots[0x268 / 8] = 17_606;
                    if (((0x9f8fc00u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                        27
                    } else {
                        25
                    }
                }
            }
            // LAB_06c8b7f9
            25 => {
                slots[0x270 / 8] = 17_691;
                if (((0xf0000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x278 / 8] = 17_173;
                    pc_var8 = 17_320;
                    26
                } else {
                    slots[0x278 / 8] = 17_174;
                    pc_var8 = 17_321;
                    26
                }
            }
            26 => {
                slots[0x280 / 8] = pc_var8;
                28
            }
            // LAB_06c898b7
            27 => {
                slots[0x270 / 8] = 17_690;
                slots[0x278 / 8] = 17_172;
                slots[0x280 / 8] = 17_319;
                28
            }
            28 => {
                if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    29
                } else {
                    u_var9 = ((0x90000000i64).wrapping_shr((u_var6) as u32) as u64);
                    30
                }
            }
            // LAB_06c8b83b
            29 => {
                slots[0x288 / 8] = 17_497;
                110
            }
            // joined_r0x06c8b26d
            30 => {
                if ((u_var9 & 1u64) == 0u64) {
                    109
                } else {
                    slots[0x288 / 8] = 17_498;
                    if ((u_var2 as i32) != 1i32) {
                        111
                    } else {
                        31
                    }
                }
            }
            // LAB_06c8990b
            31 => {
                if (((0x60000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    112
                } else {
                    if (((0x90000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        33
                    } else {
                        32
                    }
                }
            }
            // LAB_06c8a2d7
            32 => {
                slots[0x290 / 8] = 17_501;
                34
            }
            // LAB_06c88d84
            33 => {
                slots[0x290 / 8] = 17_502;
                34
            }
            34 => {
                if ((u_var2 as i32) != 1i32) {
                    113
                } else {
                    35
                }
            }
            // LAB_06c89934
            35 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    115
                } else {
                    if (((0x9f8ffe0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        u_var9 = ((0x90000000i64).wrapping_shr((u_var6) as u32) as u64);
                        36
                    } else {
                        slots[0x298 / 8] = 17_506;
                        37
                    }
                }
            }
            // joined_r0x06c8b6a9
            36 => {
                if ((u_var9 & 1u64) == 0u64) {
                    114
                } else {
                    slots[0x298 / 8] = 17_505;
                    116
                }
            }
            // LAB_06c8a2a2
            37 => {
                u_var9 = ((0x90000000i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                38
            }
            // joined_r0x06c8addd
            38 => {
                if ((u_var9 & 1u64) == 0u64) {
                    39
                } else {
                    slots[0x2a0 / 8] = 17_509;
                    40
                }
            }
            // LAB_06c88dc2
            39 => {
                slots[0x2a0 / 8] = 17_507;
                40
            }
            40 => {
                if ((u_var2 as i32) != 1i32) {
                    118
                } else {
                    41
                }
            }
            // LAB_06c89986
            41 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    120
                } else {
                    slots[0x2a8 / 8] = 17_510;
                    if (((0x9f8ffe0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        u_var9 = ((0x90000000i64).wrapping_shr((u_var6) as u32) as u64);
                        121
                    } else {
                        slots[0x2b0 / 8] = 17_702;
                        42
                    }
                }
            }
            // LAB_06c899c2
            42 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (((0x9f8ffe0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    if (u_var6 == 0x1cu32) {
                        43
                    } else {
                        u_var9 = ((15i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                        44
                    }
                } else {
                    slots[0x2b8 / 8] = 17_283;
                    if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                        46
                    } else {
                        48
                    }
                }
            }
            // LAB_06c8b72b
            43 => {
                slots[0x2b8 / 8] = 17_280;
                125
            }
            // joined_r0x06c88e1d
            44 => {
                if ((u_var9 & 1u64) == 0u64) {
                    123
                } else {
                    slots[0x2b8 / 8] = 17_282;
                    if ((u_var2 as i32) != 1i32) {
                        126
                    } else {
                        45
                    }
                }
            }
            // LAB_06c88e40
            45 => {
                u_var6 = (((u_var1 as i32) & 0x1fi32) as u32);
                if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    46
                } else {
                    if (((0x9f8ffe0u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                        48
                    } else {
                        if (((0x90000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            127
                        } else {
                            47
                        }
                    }
                }
            }
            // LAB_06c88e54
            46 => {
                slots[0x2c0 / 8] = 17_345;
                128
            }
            // LAB_06c89aca
            47 => {
                slots[0x2c0 / 8] = 17_346;
                if ((u_var2 as i32) == 1i32) {
                    133
                } else {
                    129
                }
            }
            // LAB_06c899f0
            48 => {
                slots[0x2c0 / 8] = 17_348;
                slots[0x2c8 / 8] = 17_341;
                49
            }
            // LAB_06c89a06
            49 => {
                u_var9 = ((0x90000000i64).wrapping_shr((u_var6) as u32) as u64);
                50
            }
            // joined_r0x06c8ac6d
            50 => {
                if ((u_var9 & 1u64) == 0u64) {
                    51
                } else {
                    slots[0x2d0 / 8] = 17_343;
                    52
                }
            }
            // LAB_06c88eab
            51 => {
                slots[0x2d0 / 8] = 17_344;
                52
            }
            52 => {
                if ((u_var2 as i32) != 1i32) {
                    136
                } else {
                    53
                }
            }
            // LAB_06c89b40
            53 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    138
                } else {
                    if (((0x9f8ffe0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        u_var9 = ((0x90000000i64).wrapping_shr((u_var6) as u32) as u64);
                        139
                    } else {
                        slots[0x2d8 / 8] = 17_404;
                        54
                    }
                }
            }
            // LAB_06c8a1f2
            54 => {
                if (((0x9f8ffe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    slots[0x2e0 / 8] = 17_408;
                    144
                } else {
                    u_var9 = ((0x90000000i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                    55
                }
            }
            // joined_r0x06c8ae3d
            55 => {
                if ((u_var9 & 1u64) == 0u64) {
                    141
                } else {
                    slots[0x2e0 / 8] = 17_407;
                    56
                }
            }
            // LAB_06c88ef4
            56 => {
                if ((u_var2 as i32) == 1i32) {
                    143
                } else {
                    57
                }
            }
            // LAB_06c88efe
            57 => {
                if ((u_var2 as i32) == 2i32) {
                    if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        146
                    } else {
                        u_var9 = ((0xfe0i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                        145
                    }
                } else {
                    58
                }
            }
            // LAB_06c88f08
            58 => {
                slots[0x2e8 / 8] = 17_409;
                59
            }
            // LAB_06c88f13
            59 => {
                if ((u_var2 as i32) == 1i32) {
                    147
                } else {
                    60
                }
            }
            // LAB_06c88f1d
            60 => {
                if ((u_var2 as i32) != 2i32) {
                    slots[0x2f0 / 8] = 17_412;
                    if ((u_var2 as i32) != 0i32) {
                        62
                    } else {
                        pc_var8 = 17_786;
                        if (((0xff000000u64)
                            .wrapping_shr((((u_var7 & 0x1fu32) as i8) as i32) as u32)
                            & 1u64)
                            == 0u64)
                        {
                            pc_var8 = 17_785;
                            61
                        } else {
                            61
                        }
                    }
                } else {
                    if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        slots[0x2f0 / 8] = 17_412;
                        62
                    } else {
                        slots[0x2f0 / 8] = 17_413;
                        slots[0x2f8 / 8] = 17_785;
                        63
                    }
                }
            }
            61 => {
                slots[0x2f8 / 8] = pc_var8;
                if (((0xe0000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    63
                } else {
                    150
                }
            }
            // LAB_06c89fcf
            62 => {
                slots[0x2f8 / 8] = 17_785;
                63
            }
            // LAB_06c89fda
            63 => {
                slots[0x300 / 8] = 17_778;
                64
            }
            // joined_r0x06c89fe9
            64 => {
                if ((u_var2 as i32) == 1i32) {
                    if (((0xf0000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        151
                    } else {
                        65
                    }
                } else {
                    if ((u_var2 as i32) == 2i32) {
                        pc_var8 = 17_697;
                        b_var10 = (((0xfe6u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32)
                            & 1u64)
                            == 0u64);
                        if b_var10 {
                            pc_var8 = 17_698;
                            66
                        } else {
                            66
                        }
                    } else {
                        slots[0x308 / 8] = 17_698;
                        slots[0x310 / 8] = 17_827;
                        if ((u_var2 as i32) != 0i32) {
                            153
                        } else {
                            if (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                                == 0u64)
                            {
                                slots[0x318 / 8] = 17_751;
                                154
                            } else {
                                slots[0x318 / 8] = 17_752;
                                68
                            }
                        }
                    }
                }
            }
            // LAB_06c89c27
            65 => {
                slots[0x308 / 8] = 17_697;
                slots[0x310 / 8] = 17_826;
                152
            }
            66 => {
                slots[0x308 / 8] = pc_var8;
                pc_var8 = 17_826;
                if b_var10 {
                    pc_var8 = 17_827;
                    67
                } else {
                    67
                }
            }
            67 => {
                slots[0x310 / 8] = pc_var8;
                153
            }
            // LAB_06c88fd0
            68 => {
                slots[0x320 / 8] = 17_200;
                69
            }
            // LAB_06c88fdb
            69 => {
                u_var9 = ((0xff000000i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                70
            }
            // joined_r0x06c88fe9
            70 => {
                if ((u_var9 & 1u64) == 0u64) {
                    71
                } else {
                    slots[0x328 / 8] = 17_309;
                    72
                }
            }
            // LAB_06c88fef
            71 => {
                slots[0x328 / 8] = 17_306;
                72
            }
            // joined_r0x06c88ffd
            72 => {
                if ((u_var2 as i32) != 0i32) {
                    if ((u_var2 as i32) == 1i32) {
                        u_var9 = ((0x90000000i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                        161
                    } else {
                        if ((u_var2 as i32) != 2i32) {
                            if ((u_var2 as i32) != 1i32) {
                                73
                            } else {
                                163
                            }
                        } else {
                            if (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64)
                            {
                                162
                            } else {
                                73
                            }
                        }
                    }
                } else {
                    u_var6 = (u_var7 & 0x1fu32);
                    b_var5 = (u_var6 as u8);
                    if (((0x3000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        u_var9 = ((0xfc000000i64).wrapping_shr((u_var6) as u32) as u64);
                        164
                    } else {
                        slots[0x330 / 8] = 17_286;
                        74
                    }
                }
            }
            // LAB_06c89ced
            73 => {
                slots[0x330 / 8] = 17_284;
                165
            }
            // LAB_06c89022
            74 => {
                pc_var8 = 17_732;
                if (((0xfc000000u64).wrapping_shr((b_var5 as i32) as u32) & 1u64) != 0u64) {
                    pc_var8 = 17_733;
                    75
                } else {
                    75
                }
            }
            75 => {
                slots[0x338 / 8] = pc_var8;
                76
            }
            // LAB_06c89046
            76 => {
                slots[0x340 / 8] = 17_197;
                if ((u_var2 as i32) == 1i32) {
                    80
                } else {
                    slots[0x348 / 8] = 17_155;
                    77
                }
            }
            // LAB_06c89066
            77 => {
                pc_var8 = 17_644;
                78
            }
            // LAB_06c8906d
            78 => {
                slots[0x350 / 8] = pc_var8;
                if ((u_var2 as i32) == 0i32) {
                    pc_var8 = 17_076;
                    if (((0xff000000u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) & 1u64)
                        != 0u64)
                    {
                        pc_var8 = 17_077;
                        79
                    } else {
                        79
                    }
                } else {
                    if ((u_var2 as i32) == 1i32) {
                        82
                    } else {
                        slots[0x358 / 8] = 17_076;
                        if ((u_var2 as i32) == 2i32) {
                            169
                        } else {
                            84
                        }
                    }
                }
            }
            79 => {
                slots[0x358 / 8] = pc_var8;
                84
            }
            // LAB_06c89d4e
            80 => {
                u_var6 = (u_var7 & 0x1fu32);
                pc_var8 = 17_155;
                if (u_var6 == 0x1cu32) {
                    pc_var8 = 17_156;
                    81
                } else {
                    81
                }
            }
            81 => {
                slots[0x348 / 8] = pc_var8;
                if (((0x9f8fc00u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    pc_var8 = 17_642;
                    if (((0xf0000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        77
                    } else {
                        78
                    }
                } else {
                    slots[0x350 / 8] = 17_643;
                    82
                }
            }
            // LAB_06c8aee6
            82 => {
                u_var6 = (u_var7 & 0x1fu32);
                pc_var8 = 17_076;
                if (((7u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) != 0u64) {
                    pc_var8 = 17_077;
                    83
                } else {
                    83
                }
            }
            83 => {
                slots[0x358 / 8] = pc_var8;
                if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    170
                } else {
                    if (u_var6 == 0x1cu32) {
                        171
                    } else {
                        84
                    }
                }
            }
            // LAB_06c890a6
            84 => {
                slots[0x360 / 8] = 17_122;
                172
            }
            // LAB_06c8962f
            85 => {
                slots[0x1c8 / 8] = 17_577;
                87
            }
            // LAB_06c8b30b
            86 => {
                slots[0x1c8 / 8] = 17_578;
                87
            }
            87 => {
                if (((0x60000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    if (((0x90000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        6
                    } else {
                        2
                    }
                } else {
                    88
                }
            }
            // LAB_06c8b32a
            88 => {
                slots[0x1d0 / 8] = 17_572;
                89
            }
            // LAB_06c88bcf
            89 => {
                if ((u_var2 as i32) == 1i32) {
                    7
                } else {
                    90
                }
            }
            // LAB_06c88bd9
            90 => {
                if ((u_var2 as i32) != 2i32) {
                    slots[0x1d8 / 8] = 17_632;
                    if ((u_var2 as i32) != 0i32) {
                        if ((u_var2 as i32) != 1i32) {
                            92
                        } else {
                            8
                        }
                    } else {
                        if (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                            == 0u64)
                        {
                            slots[0x1e0 / 8] = 17_809;
                            93
                        } else {
                            slots[0x1e0 / 8] = 17_808;
                            91
                        }
                    }
                } else {
                    if (((0xfe6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        slots[0x1d8 / 8] = 17_632;
                        92
                    } else {
                        slots[0x1d8 / 8] = 17_631;
                        slots[0x1e0 / 8] = 17_809;
                        94
                    }
                }
            }
            // LAB_06c88c16
            91 => {
                slots[0x1e8 / 8] = 17_192;
                slots[0x1f0 / 8] = 17_706;
                14
            }
            // LAB_06c8b4eb
            92 => {
                slots[0x1e0 / 8] = 17_809;
                if ((u_var2 as i32) != 0i32) {
                    94
                } else {
                    93
                }
            }
            // LAB_06c8b0ab
            93 => {
                if (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    91
                } else {
                    slots[0x1e8 / 8] = 17_193;
                    slots[0x1f0 / 8] = 17_707;
                    slots[0x1f8 / 8] = 17_636;
                    15
                }
            }
            // LAB_06c89742
            94 => {
                slots[0x1e8 / 8] = 17_193;
                slots[0x1f0 / 8] = 17_707;
                if (((u_var2 as i32) != 2i32)
                    || (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64))
                {
                    14
                } else {
                    slots[0x1f8 / 8] = 17_637;
                    slots[0x200 / 8] = 17_111;
                    95
                }
            }
            // LAB_06c8978c
            95 => {
                if (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    16
                } else {
                    96
                }
            }
            // LAB_06c897a0
            96 => {
                slots[0x208 / 8] = 17_392;
                if ((u_var2 as i32) == 1i32) {
                    18
                } else {
                    97
                }
            }
            // LAB_06c88c75
            97 => {
                if ((u_var2 as i32) == 2i32) {
                    if (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        99
                    } else {
                        100
                    }
                } else {
                    if ((u_var2 as i32) == 0i32) {
                        u_var9 = ((0xff000000i64).wrapping_shr(((u_var1 as i32) & 0x1fi32) as u32)
                            as u64);
                        98
                    } else {
                        99
                    }
                }
            }
            // joined_r0x06c89a32
            98 => {
                if ((u_var9 & 1u64) != 0u64) {
                    slots[0x210 / 8] = 17_725;
                    101
                } else {
                    99
                }
            }
            // LAB_06c88c98
            99 => {
                slots[0x210 / 8] = 17_722;
                101
            }
            // LAB_06c8a274
            100 => {
                slots[0x210 / 8] = 17_723;
                101
            }
            // joined_r0x06c88ca7
            101 => {
                if ((u_var2 as i32) == 1i32) {
                    19
                } else {
                    if ((u_var2 as i32) != 2i32) {
                        slots[0x218 / 8] = 17_599;
                        slots[0x220 / 8] = 17_717;
                        slots[0x228 / 8] = 17_741;
                        slots[0x230 / 8] = 17_737;
                        102
                    } else {
                        b_var5 = (((b_var3 as i32) & 0x1fi32) as u8);
                        pc_var8 = 17_599;
                        if (((0xfe0u64).wrapping_shr((b_var5 as i32) as u32) & 1u64) != 0u64) {
                            pc_var8 = 17_598;
                            103
                        } else {
                            103
                        }
                    }
                }
            }
            // LAB_06c88ce3
            102 => {
                slots[0x238 / 8] = 17_593;
                if ((u_var2 as i32) != 1i32) {
                    107
                } else {
                    24
                }
            }
            103 => {
                slots[0x218 / 8] = pc_var8;
                if (((6u64).wrapping_shr((b_var5 as i32) as u32) & 1u64) == 0u64) {
                    slots[0x220 / 8] = 17_717;
                    104
                } else {
                    slots[0x220 / 8] = 17_718;
                    104
                }
            }
            104 => {
                pc_var8 = 17_741;
                if (((0xfe0u64).wrapping_shr((b_var5 as i32) as u32) & 1u64) != 0u64) {
                    pc_var8 = 17_742;
                    105
                } else {
                    105
                }
            }
            105 => {
                b_var10 = (((6u64).wrapping_shr((b_var5 as i32) as u32) & 1u64) == 0u64);
                slots[0x228 / 8] = pc_var8;
                pc_var8 = 17_738;
                if b_var10 {
                    pc_var8 = 17_737;
                    106
                } else {
                    106
                }
            }
            106 => {
                slots[0x230 / 8] = pc_var8;
                if b_var10 {
                    102
                } else {
                    slots[0x238 / 8] = 17_594;
                    107
                }
            }
            // LAB_06c88cf8
            107 => {
                slots[0x240 / 8] = 17_721;
                slots[0x248 / 8] = 17_746;
                slots[0x250 / 8] = 17_555;
                slots[0x258 / 8] = 17_553;
                slots[0x260 / 8] = 17_619;
                slots[0x268 / 8] = 17_607;
                slots[0x270 / 8] = 17_691;
                if ((u_var2 as i32) == 2i32) {
                    u_var6 = (u_var7 & 0x1fu32);
                    if (((0xfe6u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        slots[0x278 / 8] = 17_173;
                        pc_var8 = 17_320;
                        108
                    } else {
                        slots[0x278 / 8] = 17_174;
                        pc_var8 = 17_321;
                        108
                    }
                } else {
                    slots[0x278 / 8] = 17_173;
                    slots[0x280 / 8] = 17_320;
                    109
                }
            }
            108 => {
                slots[0x280 / 8] = pc_var8;
                if (((6u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    29
                } else {
                    u_var9 = ((0xfe0i64).wrapping_shr((u_var6) as u32) as u64);
                    30
                }
            }
            // LAB_06c88d65
            109 => {
                slots[0x288 / 8] = 17_499;
                110
            }
            // LAB_06c88d70
            110 => {
                if ((u_var2 as i32) == 1i32) {
                    31
                } else {
                    111
                }
            }
            // LAB_06c88d7a
            111 => {
                if ((u_var2 as i32) != 2i32) {
                    33
                } else {
                    if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            33
                        } else {
                            32
                        }
                    } else {
                        112
                    }
                }
            }
            // LAB_06c8991f
            112 => {
                slots[0x290 / 8] = 17_500;
                if ((u_var2 as i32) == 1i32) {
                    35
                } else {
                    113
                }
            }
            // LAB_06c88d99
            113 => {
                if ((u_var2 as i32) != 2i32) {
                    114
                } else {
                    if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        u_var9 = ((0xfe0i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                        36
                    } else {
                        115
                    }
                }
            }
            // LAB_06c88da3
            114 => {
                slots[0x298 / 8] = 17_503;
                116
            }
            // LAB_06c89948
            115 => {
                slots[0x298 / 8] = 17_504;
                116
            }
            // joined_r0x06c88db2
            116 => {
                if ((u_var2 as i32) != 1i32) {
                    if ((u_var2 as i32) == 2i32) {
                        if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                            117
                        } else {
                            u_var9 = ((0xfe0i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                            38
                        }
                    } else {
                        39
                    }
                } else {
                    if (((0x60000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        37
                    } else {
                        117
                    }
                }
            }
            // LAB_06c89971
            117 => {
                slots[0x2a0 / 8] = 17_508;
                if ((u_var2 as i32) == 1i32) {
                    41
                } else {
                    118
                }
            }
            // LAB_06c88dd7
            118 => {
                if ((u_var2 as i32) == 2i32) {
                    if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        slots[0x2a8 / 8] = 17_510;
                        u_var9 = ((0xfe0i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                        121
                    } else {
                        120
                    }
                } else {
                    slots[0x2a8 / 8] = 17_510;
                    119
                }
            }
            // LAB_06c88dec
            119 => {
                slots[0x2b0 / 8] = 17_701;
                122
            }
            // LAB_06c8a244
            120 => {
                slots[0x2a8 / 8] = 17_511;
                slots[0x2b0 / 8] = 17_699;
                122
            }
            // joined_r0x06c8b444
            121 => {
                if ((u_var9 & 1u64) == 0u64) {
                    119
                } else {
                    slots[0x2b0 / 8] = 17_700;
                    122
                }
            }
            122 => {
                if ((u_var2 as i32) == 0i32) {
                    if (((0x1f000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        u_var9 = ((0xe0000000i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                        44
                    } else {
                        slots[0x2b8 / 8] = 17_281;
                        127
                    }
                } else {
                    if ((u_var2 as i32) == 1i32) {
                        if (((0x60000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                            == 0u64)
                        {
                            42
                        } else {
                            124
                        }
                    } else {
                        if ((u_var2 as i32) == 2i32) {
                            if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                                124
                            } else {
                                if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                                    != 0u64)
                                {
                                    43
                                } else {
                                    123
                                }
                            }
                        } else {
                            123
                        }
                    }
                }
            }
            // LAB_06c8b760
            123 => {
                slots[0x2b8 / 8] = 17_278;
                125
            }
            // LAB_06c89a88
            124 => {
                slots[0x2b8 / 8] = 17_279;
                125
            }
            // LAB_06c89a93
            125 => {
                if ((u_var2 as i32) == 1i32) {
                    45
                } else {
                    126
                }
            }
            // LAB_06c89a9d
            126 => {
                if ((u_var2 as i32) == 2i32) {
                    if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        46
                    } else {
                        if (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                            47
                        } else {
                            127
                        }
                    }
                } else {
                    127
                }
            }
            // LAB_06c8a09b
            127 => {
                slots[0x2c0 / 8] = 17_347;
                128
            }
            // LAB_06c88e5f
            128 => {
                if ((u_var2 as i32) != 1i32) {
                    129
                } else {
                    133
                }
            }
            // LAB_06c88e69
            129 => {
                if ((u_var2 as i32) == 2i32) {
                    if (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        slots[0x2c8 / 8] = 17_339;
                        132
                    } else {
                        131
                    }
                } else {
                    if ((u_var2 as i32) == 0i32) {
                        u_var9 = ((0xff000000i64).wrapping_shr(((u_var1 as i32) & 0x1fi32) as u32)
                            as u64);
                        130
                    } else {
                        131
                    }
                }
            }
            // joined_r0x06c89d99
            130 => {
                if ((u_var9 & 1u64) != 0u64) {
                    slots[0x2c8 / 8] = 17_340;
                    132
                } else {
                    131
                }
            }
            131 => {
                slots[0x2c8 / 8] = 17_338;
                132
            }
            // joined_r0x06c89b11
            132 => {
                if ((u_var2 as i32) == 1i32) {
                    134
                } else {
                    if ((u_var2 as i32) == 2i32) {
                        if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                            135
                        } else {
                            u_var9 = ((0xfe0i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                            50
                        }
                    } else {
                        51
                    }
                }
            }
            // LAB_06c89adf
            133 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (((0x9f8ffe0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    if (((0x90000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        u_var9 = ((15i64).wrapping_shr((u_var6) as u32) as u64);
                        130
                    } else {
                        slots[0x2c8 / 8] = 17_339;
                        132
                    }
                } else {
                    slots[0x2c8 / 8] = 17_341;
                    134
                }
            }
            // joined_r0x06c8b784
            134 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (((0x60000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    49
                } else {
                    135
                }
            }
            // LAB_06c89b2b
            135 => {
                slots[0x2d0 / 8] = 17_342;
                if ((u_var2 as i32) == 1i32) {
                    53
                } else {
                    136
                }
            }
            // LAB_06c88ec0
            136 => {
                if ((u_var2 as i32) == 2i32) {
                    if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        u_var9 = ((0xfe0i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                        139
                    } else {
                        138
                    }
                } else {
                    137
                }
            }
            // LAB_06c88eca
            137 => {
                slots[0x2d8 / 8] = 17_401;
                140
            }
            // LAB_06c89b54
            138 => {
                slots[0x2d8 / 8] = 17_402;
                140
            }
            // joined_r0x06c8b691
            139 => {
                if ((u_var9 & 1u64) == 0u64) {
                    137
                } else {
                    slots[0x2d8 / 8] = 17_403;
                    140
                }
            }
            140 => {
                if ((u_var2 as i32) != 1i32) {
                    if ((u_var2 as i32) == 2i32) {
                        if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                            142
                        } else {
                            u_var9 = ((0xfe0i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                            55
                        }
                    } else {
                        141
                    }
                } else {
                    if (((0x60000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        54
                    } else {
                        142
                    }
                }
            }
            // LAB_06c88ee9
            141 => {
                slots[0x2e0 / 8] = 17_405;
                56
            }
            // LAB_06c89b7d
            142 => {
                slots[0x2e0 / 8] = 17_406;
                if ((u_var2 as i32) != 1i32) {
                    57
                } else {
                    143
                }
            }
            // LAB_06c89b92
            143 => {
                if (((0x60000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    144
                } else {
                    146
                }
            }
            // LAB_06c8a20c
            144 => {
                u_var9 = ((0x90000000i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                145
            }
            // joined_r0x06c8ae0d
            145 => {
                if ((u_var9 & 1u64) == 0u64) {
                    58
                } else {
                    slots[0x2e8 / 8] = 17_411;
                    59
                }
            }
            // LAB_06c89ba6
            146 => {
                slots[0x2e8 / 8] = 17_410;
                if ((u_var2 as i32) != 1i32) {
                    60
                } else {
                    147
                }
            }
            // LAB_06c89bbb
            147 => {
                u_var6 = (u_var7 & 0x1fu32);
                pc_var8 = 17_413;
                if (((0x60000000u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) == 0u64) {
                    pc_var8 = 17_412;
                    148
                } else {
                    148
                }
            }
            148 => {
                slots[0x2f0 / 8] = pc_var8;
                if (((0x9f8ffe0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    pc_var8 = 17_786;
                    if (((15u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) == 0u64) {
                        pc_var8 = 17_785;
                        149
                    } else {
                        149
                    }
                } else {
                    slots[0x2f8 / 8] = 17_787;
                    if (((7u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                        150
                    } else {
                        slots[0x300 / 8] = 17_780;
                        if (((0xf0000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                            65
                        } else {
                            151
                        }
                    }
                }
            }
            149 => {
                slots[0x2f8 / 8] = pc_var8;
                if (((7u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    150
                } else {
                    slots[0x300 / 8] = 17_778;
                    64
                }
            }
            // LAB_06c88f73
            150 => {
                slots[0x300 / 8] = 17_779;
                64
            }
            // LAB_06c8a003
            151 => {
                slots[0x308 / 8] = 17_698;
                slots[0x310 / 8] = 17_827;
                152
            }
            // joined_r0x06c89c46
            152 => {
                if (((15u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    153
                } else {
                    slots[0x318 / 8] = 17_752;
                    157
                }
            }
            // LAB_06c8a030
            153 => {
                slots[0x318 / 8] = 17_751;
                if ((u_var2 as i32) != 2i32) {
                    if ((u_var2 as i32) == 0i32) {
                        154
                    } else {
                        if ((u_var2 as i32) == 1i32) {
                            157
                        } else {
                            slots[0x320 / 8] = 17_198;
                            155
                        }
                    }
                } else {
                    if (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        slots[0x320 / 8] = 17_198;
                        156
                    } else {
                        slots[0x320 / 8] = 17_199;
                        slots[0x328 / 8] = 17_308;
                        72
                    }
                }
            }
            // LAB_06c8afdb
            154 => {
                if (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    68
                } else {
                    158
                }
            }
            // LAB_06c89c8a
            155 => {
                if ((u_var2 as i32) == 0i32) {
                    69
                } else {
                    if ((u_var2 as i32) == 1i32) {
                        160
                    } else {
                        71
                    }
                }
            }
            // LAB_06c8a064
            156 => {
                if (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    71
                } else {
                    slots[0x328 / 8] = 17_308;
                    72
                }
            }
            // LAB_06c89c57
            157 => {
                if (((0x9f8ffefu64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    158
                } else {
                    slots[0x320 / 8] = 17_200;
                    159
                }
            }
            // LAB_06c8afef
            158 => {
                slots[0x320 / 8] = 17_198;
                if ((u_var2 as i32) != 1i32) {
                    if ((u_var2 as i32) == 2i32) {
                        156
                    } else {
                        155
                    }
                } else {
                    159
                }
            }
            159 => {
                u_var9 = ((0x90000000i64).wrapping_shr((((u_var7 & 0x1fu32) as i8) as i32) as u32)
                    as u64);
                if (((0x9f00000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    if ((u_var9 & 1u64) != 0u64) {
                        slots[0x328 / 8] = 17_308;
                        72
                    } else {
                        160
                    }
                } else {
                    slots[0x328 / 8] = 17_307;
                    161
                }
            }
            // LAB_06c89c9d
            160 => {
                u_var9 = ((0x8ffefi64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                70
            }
            // joined_r0x06c8b02e
            161 => {
                if ((u_var9 & 1u64) == 0u64) {
                    163
                } else {
                    162
                }
            }
            // LAB_06c8a7b8
            162 => {
                slots[0x330 / 8] = 17_285;
                165
            }
            // LAB_06c8b034
            163 => {
                u_var9 = ((0x9f8ffe9i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                164
            }
            // joined_r0x06c8b042
            164 => {
                if ((u_var9 & 1u64) == 0u64) {
                    73
                } else {
                    slots[0x330 / 8] = 17_287;
                    165
                }
            }
            // joined_r0x06c89cfb
            165 => {
                if ((u_var2 as i32) == 0i32) {
                    b_var5 = (((b_var3 as i32) & 0x1fi32) as u8);
                    74
                } else {
                    if ((u_var2 as i32) == 1i32) {
                        pc_var8 = 17_732;
                        if (((0x9f8ffe9u64)
                            .wrapping_shr((((u_var7 & 0x1fu32) as i8) as i32) as u32)
                            & 1u64)
                            != 0u64)
                        {
                            pc_var8 = 17_733;
                            166
                        } else {
                            166
                        }
                    } else {
                        slots[0x338 / 8] = 17_732;
                        if ((u_var2 as i32) != 2i32) {
                            76
                        } else {
                            if (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64)
                            {
                                slots[0x340 / 8] = 17_197;
                                slots[0x348 / 8] = 17_155;
                                167
                            } else {
                                slots[0x340 / 8] = 17_196;
                                slots[0x348 / 8] = 17_155;
                                167
                            }
                        }
                    }
                }
            }
            166 => {
                slots[0x338 / 8] = pc_var8;
                if (((0x90000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x340 / 8] = 17_197;
                    80
                } else {
                    slots[0x340 / 8] = 17_196;
                    80
                }
            }
            167 => {
                slots[0x358 / 8] = 17_076;
                pc_var8 = 17_644;
                if (((0xfe6u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) & 1u64) != 0u64) {
                    pc_var8 = 17_642;
                    168
                } else {
                    168
                }
            }
            168 => {
                slots[0x350 / 8] = pc_var8;
                169
            }
            // joined_r0x06c8b191
            169 => {
                if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    if (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        84
                    } else {
                        171
                    }
                } else {
                    170
                }
            }
            // LAB_06c8af1a
            170 => {
                slots[0x360 / 8] = 17_120;
                172
            }
            // LAB_06c8af39
            171 => {
                slots[0x360 / 8] = 17_121;
                172
            }
            172 => {
                if ((u_var2 as i32) == 1i32) {
                    u_var6 = (u_var7 & 0x1fu32);
                    if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        if (u_var6 != 0x1cu32) {
                            u_var9 = ((0x9f8ffefi64).wrapping_shr((u_var6) as u32) as u64);
                            173
                        } else {
                            176
                        }
                    } else {
                        175
                    }
                } else {
                    if ((u_var2 as i32) == 2i32) {
                        if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                            175
                        } else {
                            if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64)
                            {
                                176
                            } else {
                                174
                            }
                        }
                    } else {
                        if ((u_var2 as i32) == 0i32) {
                            u_var9 =
                                ((0xff000000i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                            173
                        } else {
                            174
                        }
                    }
                }
            }
            // joined_r0x06c8b599
            173 => {
                if ((u_var9 & 1u64) != 0u64) {
                    slots[0x368 / 8] = 17_454;
                    177
                } else {
                    174
                }
            }
            174 => {
                slots[0x368 / 8] = 17_451;
                177
            }
            // LAB_06c8a5d0
            175 => {
                slots[0x368 / 8] = 17_452;
                177
            }
            // LAB_06c8a5e9
            176 => {
                slots[0x368 / 8] = 17_453;
                177
            }
            // LAB_06c890e9
            177 => {
                if ((u_var2 as i32) == 1i32) {
                    u_var6 = (u_var7 & 0x1fu32);
                    if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        if (u_var6 != 0x1cu32) {
                            u_var9 = ((0x9f8ffefi64).wrapping_shr((u_var6) as u32) as u64);
                            178
                        } else {
                            221
                        }
                    } else {
                        222
                    }
                } else {
                    if ((u_var2 as i32) == 2i32) {
                        if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                            222
                        } else {
                            if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64)
                            {
                                221
                            } else {
                                179
                            }
                        }
                    } else {
                        if ((u_var2 as i32) == 0i32) {
                            u_var9 =
                                ((0xff000000i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                            178
                        } else {
                            179
                        }
                    }
                }
            }
            // joined_r0x06c8b579
            178 => {
                if ((u_var9 & 1u64) != 0u64) {
                    slots[0x370 / 8] = 17_378;
                    180
                } else {
                    179
                }
            }
            179 => {
                slots[0x370 / 8] = 17_375;
                180
            }
            // LAB_06c89121
            180 => {
                if ((u_var2 as i32) != 1i32) {
                    223
                } else {
                    181
                }
            }
            // LAB_06c8a319
            181 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    226
                } else {
                    if (u_var6 == 0x1cu32) {
                        225
                    } else {
                        if (((0x9f8ffefu64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                            224
                        } else {
                            182
                        }
                    }
                }
            }
            // LAB_06c8914e
            182 => {
                slots[0x378 / 8] = 17_485;
                183
            }
            // LAB_06c89159
            183 => {
                if ((u_var2 as i32) != 1i32) {
                    227
                } else {
                    184
                }
            }
            // LAB_06c8a342
            184 => {
                u_var6 = (u_var7 & 0x1fu32);
                pc_var8 = 17_394;
                if (((0xf0000000u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) == 0u64) {
                    pc_var8 = 17_395;
                    185
                } else {
                    185
                }
            }
            185 => {
                slots[0x380 / 8] = pc_var8;
                if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    231
                } else {
                    if (u_var6 == 0x1cu32) {
                        230
                    } else {
                        if (((0x9f8ffefu64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                            228
                        } else {
                            186
                        }
                    }
                }
            }
            // LAB_06c89191
            186 => {
                slots[0x388 / 8] = 17_129;
                187
            }
            // LAB_06c8919c
            187 => {
                if ((u_var2 as i32) != 1i32) {
                    232
                } else {
                    188
                }
            }
            // LAB_06c8a38f
            188 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (u_var6 == 0x1fu32) {
                    235
                } else {
                    if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                        233
                    } else {
                        if (u_var6 == 0x1cu32) {
                            234
                        } else {
                            189
                        }
                    }
                }
            }
            // LAB_06c891b0
            189 => {
                slots[0x390 / 8] = 17_119;
                190
            }
            // LAB_06c891bb
            190 => {
                if ((u_var2 as i32) != 1i32) {
                    236
                } else {
                    191
                }
            }
            // LAB_06c8a3b2
            191 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (u_var6 == 0x1fu32) {
                    239
                } else {
                    if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                        237
                    } else {
                        if (u_var6 == 0x1cu32) {
                            238
                        } else {
                            192
                        }
                    }
                }
            }
            // LAB_06c891cf
            192 => {
                slots[0x398 / 8] = 17_136;
                193
            }
            // LAB_06c891da
            193 => {
                if ((u_var2 as i32) != 1i32) {
                    240
                } else {
                    194
                }
            }
            // LAB_06c8a3d5
            194 => {
                u_var6 = (u_var7 & 0x1fu32);
                pc_var8 = 17_123;
                if (((0xf0000000u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) == 0u64) {
                    pc_var8 = 17_124;
                    195
                } else {
                    195
                }
            }
            195 => {
                slots[0x3a0 / 8] = pc_var8;
                if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    243
                } else {
                    if (((0x90000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                        242
                    } else {
                        196
                    }
                }
            }
            // LAB_06c891f9
            196 => {
                slots[0x3a8 / 8] = 17_374;
                197
            }
            // LAB_06c89204
            197 => {
                if ((u_var2 as i32) != 1i32) {
                    244
                } else {
                    198
                }
            }
            // LAB_06c8a422
            198 => {
                if (((0x60000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    246
                } else {
                    if (((0x90000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        245
                    } else {
                        199
                    }
                }
            }
            // LAB_06c89218
            199 => {
                slots[0x3b0 / 8] = 17_494;
                200
            }
            // LAB_06c89223
            200 => {
                if ((u_var2 as i32) != 1i32) {
                    247
                } else {
                    201
                }
            }
            // LAB_06c8a44b
            201 => {
                if (((0x60000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    249
                } else {
                    if (((0x90000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        248
                    } else {
                        202
                    }
                }
            }
            // LAB_06c89237
            202 => {
                slots[0x3b8 / 8] = 17_398;
                203
            }
            // LAB_06c89242
            203 => {
                if ((u_var2 as i32) != 1i32) {
                    250
                } else {
                    204
                }
            }
            // LAB_06c8a474
            204 => {
                if (((0x60000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    252
                } else {
                    if (((0x90000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        251
                    } else {
                        205
                    }
                }
            }
            // LAB_06c89256
            205 => {
                slots[0x3c0 / 8] = 17_545;
                206
            }
            // LAB_06c89261
            206 => {
                if ((u_var2 as i32) != 1i32) {
                    253
                } else {
                    207
                }
            }
            // LAB_06c8a49d
            207 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (u_var6 == 0x1fu32) {
                    255
                } else {
                    if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                        256
                    } else {
                        if (((0x9f8ffe0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            if (u_var6 == 0x1cu32) {
                                257
                            } else {
                                254
                            }
                        } else {
                            slots[0x3c8 / 8] = 17_520;
                            208
                        }
                    }
                }
            }
            // LAB_06c8a6c5
            208 => {
                if (((0x60000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    if ((u_var7 & 0x1fu32) == 0x1cu32) {
                        211
                    } else {
                        210
                    }
                } else {
                    209
                }
            }
            // LAB_06c8a6d4
            209 => {
                slots[0x3d0 / 8] = 17_141;
                212
            }
            // LAB_06c89294
            210 => {
                slots[0x3d0 / 8] = 17_145;
                212
            }
            // LAB_06c8aa92
            211 => {
                slots[0x3d0 / 8] = 17_143;
                212
            }
            212 => {
                if ((u_var2 as i32) != 1i32) {
                    260
                } else {
                    213
                }
            }
            // LAB_06c8a4e3
            213 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    263
                } else {
                    if (u_var6 == 0x1cu32) {
                        262
                    } else {
                        if (((0x9f8ffefu64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                            261
                        } else {
                            214
                        }
                    }
                }
            }
            // LAB_06c892cc
            214 => {
                slots[0x3d8 / 8] = 17_528;
                215
            }
            // LAB_06c892d7
            215 => {
                if ((u_var2 as i32) != 1i32) {
                    264
                } else {
                    216
                }
            }
            // LAB_06c8a50c
            216 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    slots[0x3e0 / 8] = 17_539;
                    slots[0x3e8 / 8] = 17_535;
                    slots[0x3f0 / 8] = 17_537;
                    slots[0x3f8 / 8] = 17_541;
                    slots[0x400 / 8] = 17_460;
                    if (((0x9f8ffefu64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        219
                    } else {
                        217
                    }
                } else {
                    slots[0x3e0 / 8] = 17_538;
                    slots[0x3e8 / 8] = 17_534;
                    slots[0x3f0 / 8] = 17_536;
                    slots[0x3f8 / 8] = 17_540;
                    slots[0x400 / 8] = 17_459;
                    if (((0x9f8ffefu64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                        217
                    } else {
                        219
                    }
                }
            }
            // LAB_06c8a566
            217 => {
                slots[0x408 / 8] = 17_147;
                if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    220
                } else {
                    218
                }
            }
            // LAB_06c8a580
            218 => {
                u_var9 = ((0x90000000i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                268
            }
            // LAB_06c8b386
            219 => {
                slots[0x408 / 8] = 17_146;
                if (((0x60000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    218
                } else {
                    220
                }
            }
            // LAB_06c8b3a5
            220 => {
                slots[0x410 / 8] = 17_325;
                269
            }
            // LAB_06c8a5a9
            221 => {
                slots[0x370 / 8] = 17_377;
                180
            }
            // LAB_06c8a304
            222 => {
                slots[0x370 / 8] = 17_376;
                if ((u_var2 as i32) == 1i32) {
                    181
                } else {
                    223
                }
            }
            // LAB_06c8912b
            223 => {
                if ((u_var2 as i32) != 2i32) {
                    if (((u_var2 as i32) != 0i32)
                        || (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                            == 0u64))
                    {
                        182
                    } else {
                        224
                    }
                } else {
                    if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            182
                        } else {
                            225
                        }
                    } else {
                        226
                    }
                }
            }
            // LAB_06c8b55f
            224 => {
                slots[0x378 / 8] = 17_488;
                183
            }
            // LAB_06c8a669
            225 => {
                slots[0x378 / 8] = 17_487;
                183
            }
            // LAB_06c8a32d
            226 => {
                slots[0x378 / 8] = 17_486;
                if ((u_var2 as i32) == 1i32) {
                    184
                } else {
                    227
                }
            }
            // LAB_06c89163
            227 => {
                if ((u_var2 as i32) != 2i32) {
                    slots[0x380 / 8] = 17_395;
                    if (((u_var2 as i32) != 0i32)
                        || (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                            == 0u64))
                    {
                        186
                    } else {
                        228
                    }
                } else {
                    u_var6 = (u_var7 & 0x1fu32);
                    pc_var8 = 17_394;
                    if (((0xfe6u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) == 0u64) {
                        pc_var8 = 17_395;
                        229
                    } else {
                        229
                    }
                }
            }
            // LAB_06c8b53f
            228 => {
                slots[0x388 / 8] = 17_132;
                187
            }
            229 => {
                slots[0x380 / 8] = pc_var8;
                if (((6u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    if (((0x3e0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        186
                    } else {
                        230
                    }
                } else {
                    231
                }
            }
            // LAB_06c8a649
            230 => {
                slots[0x388 / 8] = 17_131;
                187
            }
            // LAB_06c8a37a
            231 => {
                slots[0x388 / 8] = 17_130;
                if ((u_var2 as i32) == 1i32) {
                    188
                } else {
                    232
                }
            }
            // LAB_06c891a6
            232 => {
                if ((u_var2 as i32) != 2i32) {
                    189
                } else {
                    u_var6 = (u_var7 & 0x1fu32);
                    if (((0xc00u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        if (((6u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            if (((0x3e0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                                189
                            } else {
                                234
                            }
                        } else {
                            233
                        }
                    } else {
                        235
                    }
                }
            }
            // LAB_06c8a62f
            233 => {
                slots[0x390 / 8] = 17_117;
                190
            }
            // LAB_06c8a952
            234 => {
                slots[0x390 / 8] = 17_118;
                190
            }
            // LAB_06c8a39d
            235 => {
                slots[0x390 / 8] = 17_116;
                if ((u_var2 as i32) == 1i32) {
                    191
                } else {
                    236
                }
            }
            // LAB_06c891c5
            236 => {
                if ((u_var2 as i32) != 2i32) {
                    192
                } else {
                    u_var6 = (u_var7 & 0x1fu32);
                    if (((0xc00u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        if (((6u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            if (((0x3e0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                                192
                            } else {
                                238
                            }
                        } else {
                            237
                        }
                    } else {
                        239
                    }
                }
            }
            // LAB_06c8a60f
            237 => {
                slots[0x398 / 8] = 17_134;
                193
            }
            // LAB_06c8a8e2
            238 => {
                slots[0x398 / 8] = 17_135;
                193
            }
            // LAB_06c8a3c0
            239 => {
                slots[0x398 / 8] = 17_133;
                if ((u_var2 as i32) == 1i32) {
                    194
                } else {
                    240
                }
            }
            // LAB_06c891e4
            240 => {
                if ((u_var2 as i32) != 2i32) {
                    slots[0x3a0 / 8] = 17_124;
                    196
                } else {
                    u_var6 = (u_var7 & 0x1fu32);
                    pc_var8 = 17_123;
                    if (((0xfe6u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) == 0u64) {
                        pc_var8 = 17_124;
                        241
                    } else {
                        241
                    }
                }
            }
            241 => {
                slots[0x3a0 / 8] = pc_var8;
                if (((6u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    if (((0xfe0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        196
                    } else {
                        242
                    }
                } else {
                    243
                }
            }
            // LAB_06c8a76f
            242 => {
                slots[0x3a8 / 8] = 17_373;
                197
            }
            // LAB_06c8a40d
            243 => {
                slots[0x3a8 / 8] = 17_372;
                if ((u_var2 as i32) == 1i32) {
                    198
                } else {
                    244
                }
            }
            // LAB_06c8920e
            244 => {
                if ((u_var2 as i32) != 2i32) {
                    199
                } else {
                    if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            199
                        } else {
                            245
                        }
                    } else {
                        246
                    }
                }
            }
            // LAB_06c8a74f
            245 => {
                slots[0x3b0 / 8] = 17_493;
                200
            }
            // LAB_06c8a436
            246 => {
                slots[0x3b0 / 8] = 17_492;
                if ((u_var2 as i32) == 1i32) {
                    201
                } else {
                    247
                }
            }
            // LAB_06c8922d
            247 => {
                if ((u_var2 as i32) != 2i32) {
                    202
                } else {
                    if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            202
                        } else {
                            248
                        }
                    } else {
                        249
                    }
                }
            }
            // LAB_06c8a72f
            248 => {
                slots[0x3b8 / 8] = 17_397;
                203
            }
            // LAB_06c8a45f
            249 => {
                slots[0x3b8 / 8] = 17_396;
                if ((u_var2 as i32) == 1i32) {
                    204
                } else {
                    250
                }
            }
            // LAB_06c8924c
            250 => {
                if ((u_var2 as i32) != 2i32) {
                    205
                } else {
                    if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            205
                        } else {
                            251
                        }
                    } else {
                        252
                    }
                }
            }
            // LAB_06c8a70f
            251 => {
                slots[0x3c0 / 8] = 17_544;
                206
            }
            // LAB_06c8a488
            252 => {
                slots[0x3c0 / 8] = 17_543;
                if ((u_var2 as i32) == 1i32) {
                    207
                } else {
                    253
                }
            }
            // LAB_06c8926b
            253 => {
                if ((u_var2 as i32) == 2i32) {
                    u_var6 = (u_var7 & 0x1fu32);
                    if (((0xc00u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        if (((6u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            if (((0x3e0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                                254
                            } else {
                                257
                            }
                        } else {
                            256
                        }
                    } else {
                        255
                    }
                } else {
                    254
                }
            }
            // LAB_06c89275
            254 => {
                slots[0x3c8 / 8] = 17_519;
                258
            }
            // LAB_06c8a4ab
            255 => {
                slots[0x3c8 / 8] = 17_516;
                258
            }
            // LAB_06c8a6e8
            256 => {
                slots[0x3c8 / 8] = 17_515;
                258
            }
            // LAB_06c8abb2
            257 => {
                slots[0x3c8 / 8] = 17_517;
                258
            }
            258 => {
                if ((u_var2 as i32) != 1i32) {
                    if ((u_var2 as i32) != 2i32) {
                        210
                    } else {
                        u_var6 = (u_var7 & 0x1fu32);
                        if (((0xc00u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                            259
                        } else {
                            if (((6u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                                if (((0x3e0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                                    210
                                } else {
                                    211
                                }
                            } else {
                                209
                            }
                        }
                    }
                } else {
                    if ((u_var7 & 0x1fu32) != 0x1fu32) {
                        208
                    } else {
                        259
                    }
                }
            }
            // LAB_06c8a4ce
            259 => {
                slots[0x3d0 / 8] = 17_142;
                if ((u_var2 as i32) == 1i32) {
                    213
                } else {
                    260
                }
            }
            // LAB_06c892a9
            260 => {
                if ((u_var2 as i32) != 2i32) {
                    if (((u_var2 as i32) != 0i32)
                        || (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                            == 0u64))
                    {
                        214
                    } else {
                        261
                    }
                } else {
                    if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            214
                        } else {
                            262
                        }
                    } else {
                        263
                    }
                }
            }
            // LAB_06c8b517
            261 => {
                slots[0x3d8 / 8] = 17_531;
                215
            }
            // LAB_06c8a689
            262 => {
                slots[0x3d8 / 8] = 17_530;
                215
            }
            // LAB_06c8a4f7
            263 => {
                slots[0x3d8 / 8] = 17_529;
                if ((u_var2 as i32) == 1i32) {
                    216
                } else {
                    264
                }
            }
            // LAB_06c892e1
            264 => {
                if (((u_var2 as i32) == 2i32)
                    && (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64))
                {
                    slots[0x3e0 / 8] = 17_539;
                    slots[0x3e8 / 8] = 17_535;
                    slots[0x3f0 / 8] = 17_537;
                    slots[0x3f8 / 8] = 17_541;
                    slots[0x400 / 8] = 17_460;
                    slots[0x408 / 8] = 17_146;
                    267
                } else {
                    slots[0x3e0 / 8] = 17_538;
                    slots[0x3e8 / 8] = 17_534;
                    slots[0x3f0 / 8] = 17_536;
                    slots[0x3f8 / 8] = 17_540;
                    slots[0x400 / 8] = 17_459;
                    if ((u_var2 as i32) == 0i32) {
                        pc_var8 = 17_147;
                        if (((0xff000000u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32)
                            & 1u64)
                            == 0u64)
                        {
                            pc_var8 = 17_146;
                            265
                        } else {
                            265
                        }
                    } else {
                        slots[0x408 / 8] = 17_146;
                        if ((u_var2 as i32) == 2i32) {
                            267
                        } else {
                            266
                        }
                    }
                }
            }
            265 => {
                slots[0x408 / 8] = pc_var8;
                266
            }
            // LAB_06c89354
            266 => {
                slots[0x410 / 8] = 17_328;
                269
            }
            // LAB_06c8a856
            267 => {
                if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    220
                } else {
                    u_var9 = ((0xfe0i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                    268
                }
            }
            // joined_r0x06c8a873
            268 => {
                if ((u_var9 & 1u64) == 0u64) {
                    266
                } else {
                    slots[0x410 / 8] = 17_326;
                    269
                }
            }
            269 => {
                if ((u_var2 as i32) == 1i32) {
                    u_var6 = (u_var7 & 0x1fu32);
                    if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                        270
                    } else {
                        if (((0x9f8ffe0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            if (u_var6 == 0x1cu32) {
                                295
                            } else {
                                u_var9 = ((15i64).wrapping_shr((u_var6) as u32) as u64);
                                301
                            }
                        } else {
                            slots[0x418 / 8] = 17_527;
                            271
                        }
                    }
                } else {
                    if ((u_var2 as i32) == 2i32) {
                        if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                            270
                        } else {
                            if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64)
                            {
                                300
                            } else {
                                295
                            }
                        }
                    } else {
                        if ((u_var2 as i32) != 0i32) {
                            300
                        } else {
                            u_var9 =
                                ((0xff000000i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                            301
                        }
                    }
                }
            }
            // LAB_06c8a16c
            270 => {
                slots[0x418 / 8] = 17_524;
                296
            }
            // LAB_06c8b61b
            271 => {
                slots[0x420 / 8] = 17_521;
                slots[0x428 / 8] = 17_399;
                u_var6 = (u_var7 & 0x1fu32);
                if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    304
                } else {
                    if (u_var6 == 0x1cu32) {
                        299
                    } else {
                        u_var9 = ((0x9f8ffefi64).wrapping_shr((u_var6) as u32) as u64);
                        272
                    }
                }
            }
            // joined_r0x06c89e33
            272 => {
                if ((u_var9 & 1u64) == 0u64) {
                    273
                } else {
                    slots[0x430 / 8] = 17_115;
                    274
                }
            }
            // LAB_06c89e39
            273 => {
                slots[0x430 / 8] = 17_112;
                274
            }
            // LAB_06c89e44
            274 => {
                if ((u_var2 as i32) != 1i32) {
                    305
                } else {
                    275
                }
            }
            // LAB_06c893e7
            275 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    307
                } else {
                    if (u_var6 == 0x1cu32) {
                        277
                    } else {
                        if (((0x9f8ffefu64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            306
                        } else {
                            276
                        }
                    }
                }
            }
            // LAB_06c8b5ff
            276 => {
                slots[0x438 / 8] = 17_140;
                278
            }
            // LAB_06c8a141
            277 => {
                slots[0x438 / 8] = 17_139;
                278
            }
            // LAB_06c89e7c
            278 => {
                if ((u_var2 as i32) != 1i32) {
                    308
                } else {
                    279
                }
            }
            // LAB_06c89410
            279 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    310
                } else {
                    if (u_var6 == 0x1cu32) {
                        281
                    } else {
                        if (((0x9f8ffefu64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            309
                        } else {
                            280
                        }
                    }
                }
            }
            // LAB_06c8b5df
            280 => {
                slots[0x440 / 8] = 17_128;
                282
            }
            // LAB_06c8a121
            281 => {
                slots[0x440 / 8] = 17_127;
                282
            }
            // LAB_06c89eb4
            282 => {
                if ((u_var2 as i32) != 1i32) {
                    311
                } else {
                    283
                }
            }
            // LAB_06c89439
            283 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    313
                } else {
                    if (u_var6 == 0x1cu32) {
                        285
                    } else {
                        if (((0x9f8ffefu64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            312
                        } else {
                            284
                        }
                    }
                }
            }
            // LAB_06c8b5bf
            284 => {
                slots[0x448 / 8] = 17_152;
                286
            }
            // LAB_06c8a1c1
            285 => {
                slots[0x448 / 8] = 17_151;
                286
            }
            // LAB_06c89eec
            286 => {
                if ((u_var2 as i32) != 1i32) {
                    314
                } else {
                    287
                }
            }
            // LAB_06c89462
            287 => {
                u_var6 = (u_var7 & 0x1fu32);
                s_var4 = (u_var6 as i8);
                pc_var8 = 17_748;
                if (((0xf0000000u64).wrapping_shr((s_var4 as i32) as u32) & 1u64) == 0u64) {
                    pc_var8 = 17_749;
                    288
                } else {
                    288
                }
            }
            288 => {
                slots[0x450 / 8] = pc_var8;
                if (((0x9f8ffe0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    pc_var8 = 17_628;
                    if (((15u64).wrapping_shr((s_var4 as i32) as u32) & 1u64) == 0u64) {
                        pc_var8 = 17_627;
                        289
                    } else {
                        289
                    }
                } else {
                    slots[0x458 / 8] = 17_629;
                    290
                }
            }
            289 => {
                slots[0x458 / 8] = pc_var8;
                290
            }
            290 => {
                pc_var8 = 17_768;
                if (((0x9f8ffefu64).wrapping_shr((s_var4 as i32) as u32) & 1u64) != 0u64) {
                    pc_var8 = 17_769;
                    291
                } else {
                    291
                }
            }
            291 => {
                slots[0x460 / 8] = pc_var8;
                if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    319
                } else {
                    if (((0x9f8ffe0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        u_var9 = ((0x90000000i64).wrapping_shr((u_var6) as u32) as u64);
                        292
                    } else {
                        slots[0x468 / 8] = 17_756;
                        293
                    }
                }
            }
            // joined_r0x06c8b1e8
            292 => {
                if ((u_var9 & 1u64) == 0u64) {
                    316
                } else {
                    slots[0x468 / 8] = 17_754;
                    320
                }
            }
            // LAB_06c8a19a
            293 => {
                slots[0x470 / 8] = 17_106;
                294
            }
            // LAB_06c8a1a5
            294 => {
                slots[0x478 / 8] = 17_102;
                return;
            }
            // LAB_06c8b417
            295 => {
                slots[0x418 / 8] = 17_525;
                296
            }
            // LAB_06c89df6
            296 => {
                if ((u_var2 as i32) == 1i32) {
                    302
                } else {
                    297
                }
            }
            // LAB_06c89e00
            297 => {
                if ((u_var2 as i32) != 2i32) {
                    slots[0x420 / 8] = 17_521;
                    slots[0x428 / 8] = 17_399;
                    if ((u_var2 as i32) == 0i32) {
                        u_var9 = ((0xff000000i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                        272
                    } else {
                        273
                    }
                } else {
                    b_var10 = (((6u64).wrapping_shr((((u_var7 & 0x1fu32) as i8) as i32) as u32)
                        & 1u64)
                        != 0u64);
                    pc_var8 = 17_522;
                    if !(b_var10) {
                        pc_var8 = 17_521;
                        298
                    } else {
                        298
                    }
                }
            }
            298 => {
                slots[0x420 / 8] = pc_var8;
                if b_var10 {
                    303
                } else {
                    slots[0x428 / 8] = 17_399;
                    if (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        273
                    } else {
                        299
                    }
                }
            }
            // LAB_06c8aec9
            299 => {
                slots[0x430 / 8] = 17_114;
                274
            }
            // LAB_06c89deb
            300 => {
                slots[0x418 / 8] = 17_523;
                296
            }
            // joined_r0x06c89de5
            301 => {
                if ((u_var9 & 1u64) == 0u64) {
                    300
                } else {
                    slots[0x418 / 8] = 17_526;
                    if ((u_var2 as i32) != 1i32) {
                        297
                    } else {
                        302
                    }
                }
            }
            // LAB_06c893a8
            302 => {
                if (((0x60000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    271
                } else {
                    slots[0x420 / 8] = 17_522;
                    303
                }
            }
            // LAB_06c893c7
            303 => {
                slots[0x428 / 8] = 17_400;
                304
            }
            // LAB_06c893d2
            304 => {
                slots[0x430 / 8] = 17_113;
                if ((u_var2 as i32) == 1i32) {
                    275
                } else {
                    305
                }
            }
            // LAB_06c89e4e
            305 => {
                if ((u_var2 as i32) != 2i32) {
                    if (((u_var2 as i32) == 0i32)
                        && (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                            != 0u64))
                    {
                        276
                    } else {
                        306
                    }
                } else {
                    if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            306
                        } else {
                            277
                        }
                    } else {
                        307
                    }
                }
            }
            // LAB_06c89e71
            306 => {
                slots[0x438 / 8] = 17_137;
                278
            }
            // LAB_06c893fb
            307 => {
                slots[0x438 / 8] = 17_138;
                if ((u_var2 as i32) == 1i32) {
                    279
                } else {
                    308
                }
            }
            // LAB_06c89e86
            308 => {
                if ((u_var2 as i32) != 2i32) {
                    if (((u_var2 as i32) == 0i32)
                        && (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                            != 0u64))
                    {
                        280
                    } else {
                        309
                    }
                } else {
                    if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            309
                        } else {
                            281
                        }
                    } else {
                        310
                    }
                }
            }
            // LAB_06c89ea9
            309 => {
                slots[0x440 / 8] = 17_125;
                282
            }
            // LAB_06c89424
            310 => {
                slots[0x440 / 8] = 17_126;
                if ((u_var2 as i32) == 1i32) {
                    283
                } else {
                    311
                }
            }
            // LAB_06c89ebe
            311 => {
                if ((u_var2 as i32) != 2i32) {
                    if (((u_var2 as i32) == 0i32)
                        && (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                            != 0u64))
                    {
                        284
                    } else {
                        312
                    }
                } else {
                    if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            312
                        } else {
                            285
                        }
                    } else {
                        313
                    }
                }
            }
            // LAB_06c89ee1
            312 => {
                slots[0x448 / 8] = 17_149;
                286
            }
            // LAB_06c8944d
            313 => {
                slots[0x448 / 8] = 17_150;
                if ((u_var2 as i32) == 1i32) {
                    287
                } else {
                    314
                }
            }
            // LAB_06c89ef6
            314 => {
                if ((u_var2 as i32) != 2i32) {
                    slots[0x450 / 8] = 17_749;
                    if ((u_var2 as i32) != 0i32) {
                        317
                    } else {
                        if (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                            == 0u64)
                        {
                            slots[0x458 / 8] = 17_627;
                            pc_var8 = 17_768;
                            315
                        } else {
                            slots[0x458 / 8] = 17_628;
                            pc_var8 = 17_769;
                            315
                        }
                    }
                } else {
                    if (((0xfe6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        slots[0x450 / 8] = 17_749;
                        317
                    } else {
                        slots[0x450 / 8] = 17_748;
                        slots[0x458 / 8] = 17_627;
                        318
                    }
                }
            }
            315 => {
                slots[0x460 / 8] = pc_var8;
                316
            }
            // LAB_06c89f48
            316 => {
                slots[0x468 / 8] = 17_755;
                320
            }
            // LAB_06c8b1ab
            317 => {
                slots[0x458 / 8] = 17_627;
                318
            }
            318 => {
                slots[0x460 / 8] = 17_768;
                if ((u_var2 as i32) != 2i32) {
                    316
                } else {
                    if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        u_var9 = ((0xfe0i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                        292
                    } else {
                        319
                    }
                }
            }
            // LAB_06c894f1
            319 => {
                slots[0x468 / 8] = 17_753;
                320
            }
            // joined_r0x06c89f57
            320 => {
                if ((u_var2 as i32) == 1i32) {
                    u_var6 = (u_var7 & 0x1fu32);
                    if (((0x9f8ffe0u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                        293
                    } else {
                        if (u_var6 == 0x1cu32) {
                            slots[0x470 / 8] = 17_104;
                            323
                        } else {
                            if (((15u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                                321
                            } else {
                                322
                            }
                        }
                    }
                } else {
                    if ((u_var2 as i32) == 2i32) {
                        if (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                            slots[0x470 / 8] = 17_104;
                            323
                        } else {
                            321
                        }
                    } else {
                        if (((u_var2 as i32) == 0i32)
                            && (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                                != 0u64))
                        {
                            322
                        } else {
                            321
                        }
                    }
                }
            }
            // LAB_06c89f80
            321 => {
                slots[0x470 / 8] = 17_103;
                323
            }
            // LAB_06c8a0bf
            322 => {
                slots[0x470 / 8] = 17_105;
                323
            }
            // joined_r0x06c89f8f
            323 => {
                if ((u_var2 as i32) == 1i32) {
                    if (((0x9f8ffe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        294
                    } else {
                        if ((u_var7 & 0x1fu32) == 0x1cu32) {
                            slots[0x478 / 8] = 17_101;
                            return;
                        } else {
                            324
                        }
                    }
                } else {
                    if (((u_var2 as i32) == 2i32)
                        && (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64))
                    {
                        slots[0x478 / 8] = 17_101;
                        return;
                    } else {
                        324
                    }
                }
            }
            324 => {
                slots[0x478 / 8] = 17_100;
                return;
            }
            _ => unreachable!(),
        };
    }
}

pub(crate) fn _nv005949rm(slots: &mut Slots, input: Input) {
    let mut b_var2: u8 = 0;
    let mut b_var4: u8 = 0;
    let mut b_var12: bool = false;
    let mut pc_var9: u32 = 0;
    let mut pc_var11: u32 = 0;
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
                if ((u_var1 as i32) == 1i32) {
                    slots[0x488 / 8] = 17_571;
                    slots[0x490 / 8] = 17_569;
                    u_var6 = (u_var7 & 0x1fu32);
                    slots[0x498 / 8] = 17_825;
                    b_var12 = (((0x9f00000u64).wrapping_shr(((u_var6 as i8) as i32) as u32)
                        & 1u64)
                        == 0u64);
                    pc_var9 = 17_069;
                    if !(b_var12) {
                        pc_var9 = 17_068;
                        10
                    } else {
                        10
                    }
                } else {
                    slots[0x480 / 8] = 17_069;
                    if (((u_var1 as i32) == 2i32)
                        && (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64))
                    {
                        slots[0x488 / 8] = 17_570;
                        slots[0x490 / 8] = 17_568;
                        slots[0x498 / 8] = 17_824;
                        5
                    } else {
                        slots[0x488 / 8] = 17_571;
                        slots[0x490 / 8] = 17_569;
                        slots[0x498 / 8] = 17_825;
                        if ((u_var1 as i32) == 2i32) {
                            5
                        } else {
                            slots[0x4a0 / 8] = 17_290;
                            1
                        }
                    }
                }
            }
            // LAB_06c8d4c0
            1 => {
                slots[0x4a8 / 8] = 17_297;
                2
            }
            // LAB_06c8d4cb
            2 => {
                if ((u_var1 as i32) != 1i32) {
                    8
                } else {
                    3
                }
            }
            // LAB_06c8f87e
            3 => {
                if (((0x60000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    13
                } else {
                    4
                }
            }
            // LAB_06c8f204
            4 => {
                slots[0x4b0 / 8] = 17_299;
                15
            }
            // LAB_06c8f831
            5 => {
                u_var6 = (u_var7 & 0x1fu32);
                pc_var9 = 17_290;
                if (((0xfe6u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) != 0u64) {
                    pc_var9 = 17_288;
                    6
                } else {
                    6
                }
            }
            6 => {
                slots[0x4a0 / 8] = pc_var9;
                if (((6u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    if (((0xfe0u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                        12
                    } else {
                        1
                    }
                } else {
                    7
                }
            }
            // LAB_06c8f869
            7 => {
                slots[0x4a8 / 8] = 17_295;
                if ((u_var1 as i32) == 1i32) {
                    3
                } else {
                    8
                }
            }
            // LAB_06c8d4d5
            8 => {
                if ((u_var1 as i32) == 2i32) {
                    if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        4
                    } else {
                        if (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                            14
                        } else {
                            9
                        }
                    }
                } else {
                    9
                }
            }
            // LAB_06c8d4df
            9 => {
                slots[0x4b0 / 8] = 17_298;
                15
            }
            10 => {
                slots[0x480 / 8] = pc_var9;
                if b_var12 {
                    pc_var9 = 17_290;
                    if (((0xf0000000u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64)
                        != 0u64)
                    {
                        pc_var9 = 17_288;
                        11
                    } else {
                        11
                    }
                } else {
                    slots[0x4a0 / 8] = 17_289;
                    slots[0x4a8 / 8] = 17_294;
                    if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                        4
                    } else {
                        13
                    }
                }
            }
            11 => {
                slots[0x4a0 / 8] = pc_var9;
                if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    7
                } else {
                    if (((0x90000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        1
                    } else {
                        12
                    }
                }
            }
            // LAB_06c8fc9f
            12 => {
                slots[0x4a8 / 8] = 17_296;
                2
            }
            // LAB_06c8f0d3
            13 => {
                if (((0x90000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    9
                } else {
                    14
                }
            }
            // LAB_06c8f0e2
            14 => {
                slots[0x4b0 / 8] = 17_300;
                15
            }
            15 => {
                if ((u_var1 as i32) == 1i32) {
                    if (((0x60000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((0x90000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                            == 0u64)
                        {
                            16
                        } else {
                            18
                        }
                    } else {
                        17
                    }
                } else {
                    if ((u_var1 as i32) == 2i32) {
                        if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                            17
                        } else {
                            if (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64)
                            {
                                18
                            } else {
                                16
                            }
                        }
                    } else {
                        16
                    }
                }
            }
            // LAB_06c8d4fe
            16 => {
                slots[0x4b8 / 8] = 17_434;
                19
            }
            // LAB_06c8f030
            17 => {
                slots[0x4b8 / 8] = 17_435;
                19
            }
            // LAB_06c8f04f
            18 => {
                slots[0x4b8 / 8] = 17_436;
                19
            }
            19 => {
                u_var6 = (u_var5 as u32);
                if ((u_var1 as i32) == 1i32) {
                    u_var8 = (u_var7 & 0x1fu32);
                    pc_var9 = 17_438;
                    if (((0xf0000000u64).wrapping_shr(((u_var8 as i8) as i32) as u32) & 1u64)
                        == 0u64)
                    {
                        pc_var9 = 17_437;
                        22
                    } else {
                        22
                    }
                } else {
                    if ((u_var1 as i32) == 2i32) {
                        u_var8 = (u_var6 & 0x1fu32);
                        pc_var9 = 17_438;
                        if (((0xfe6u64).wrapping_shr(((u_var8 as i8) as i32) as u32) & 1u64)
                            == 0u64)
                        {
                            pc_var9 = 17_437;
                            20
                        } else {
                            20
                        }
                    } else {
                        slots[0x4c0 / 8] = 17_437;
                        21
                    }
                }
            }
            20 => {
                slots[0x4c0 / 8] = pc_var9;
                if (((6u64).wrapping_shr((u_var8) as u32) & 1u64) != 0u64) {
                    23
                } else {
                    if (((0xfe0u64).wrapping_shr((u_var8) as u32) & 1u64) != 0u64) {
                        24
                    } else {
                        21
                    }
                }
            }
            // LAB_06c8d528
            21 => {
                slots[0x4c8 / 8] = 17_291;
                25
            }
            22 => {
                slots[0x4c0 / 8] = pc_var9;
                if (((0x60000000u64).wrapping_shr((u_var8) as u32) & 1u64) == 0u64) {
                    if (((0x90000000u64).wrapping_shr((u_var8) as u32) & 1u64) == 0u64) {
                        21
                    } else {
                        24
                    }
                } else {
                    23
                }
            }
            // LAB_06c8efe4
            23 => {
                slots[0x4c8 / 8] = 17_292;
                25
            }
            // LAB_06c8f007
            24 => {
                slots[0x4c8 / 8] = 17_293;
                25
            }
            25 => {
                if ((u_var1 as i32) == 1i32) {
                    if (((0x60000000u64).wrapping_shr((u_var6 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((0x90000000u64).wrapping_shr((u_var6 & 0x1fu32) as u32) & 1u64)
                            == 0u64)
                        {
                            26
                        } else {
                            28
                        }
                    } else {
                        27
                    }
                } else {
                    if ((u_var1 as i32) == 2i32) {
                        if (((6u64).wrapping_shr((u_var6 & 0x1fu32) as u32) & 1u64) != 0u64) {
                            27
                        } else {
                            if (((0xfe0u64).wrapping_shr((u_var6 & 0x1fu32) as u32) & 1u64) != 0u64)
                            {
                                28
                            } else {
                                26
                            }
                        }
                    } else {
                        26
                    }
                }
            }
            // LAB_06c8d547
            26 => {
                slots[0x4d0 / 8] = 17_431;
                29
            }
            // LAB_06c8ef80
            27 => {
                slots[0x4d0 / 8] = 17_432;
                29
            }
            // LAB_06c8ef9f
            28 => {
                slots[0x4d0 / 8] = 17_433;
                29
            }
            29 => {
                if ((u_var1 as i32) == 1i32) {
                    if (((0x60000000u64).wrapping_shr((u_var6 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((0x90000000u64).wrapping_shr((u_var6 & 0x1fu32) as u32) & 1u64)
                            == 0u64)
                        {
                            30
                        } else {
                            32
                        }
                    } else {
                        31
                    }
                } else {
                    if ((u_var1 as i32) == 2i32) {
                        if (((6u64).wrapping_shr((u_var6 & 0x1fu32) as u32) & 1u64) != 0u64) {
                            31
                        } else {
                            if (((0xfe0u64).wrapping_shr((u_var6 & 0x1fu32) as u32) & 1u64) != 0u64)
                            {
                                32
                            } else {
                                30
                            }
                        }
                    } else {
                        30
                    }
                }
            }
            // LAB_06c8d566
            30 => {
                slots[0x4d8 / 8] = 17_559;
                33
            }
            // LAB_06c8ef40
            31 => {
                slots[0x4d8 / 8] = 17_557;
                33
            }
            // LAB_06c8ef5f
            32 => {
                slots[0x4d8 / 8] = 17_558;
                33
            }
            33 => {
                if ((u_var1 as i32) == 1i32) {
                    u_var8 = (u_var6 & 0x1fu32);
                    if (((0x60000000u64).wrapping_shr((u_var8) as u32) & 1u64) != 0u64) {
                        38
                    } else {
                        if (((0x9f8ffe0u64).wrapping_shr((u_var8) as u32) & 1u64) == 0u64) {
                            u_var10 = ((0x90000000i64).wrapping_shr((u_var8) as u32) as u64);
                            34
                        } else {
                            slots[0x4e0 / 8] = 17_352;
                            39
                        }
                    }
                } else {
                    if ((u_var1 as i32) == 2i32) {
                        if (((6u64).wrapping_shr((u_var6 & 0x1fu32) as u32) & 1u64) != 0u64) {
                            38
                        } else {
                            u_var10 = ((0xfe0i64).wrapping_shr((u_var6 & 0x1fu32) as u32) as u64);
                            34
                        }
                    } else {
                        35
                    }
                }
            }
            // joined_r0x06c8fbd9
            34 => {
                if ((u_var10 & 1u64) != 0u64) {
                    slots[0x4e0 / 8] = 17_350;
                    36
                } else {
                    35
                }
            }
            35 => {
                slots[0x4e0 / 8] = 17_351;
                36
            }
            // joined_r0x06c8eec7
            36 => {
                if ((u_var1 as i32) != 1i32) {
                    if ((u_var1 as i32) == 2i32) {
                        if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                            37
                        } else {
                            u_var10 = ((0xfe0i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                            40
                        }
                    } else {
                        41
                    }
                } else {
                    if (((0x60000000u64).wrapping_shr((u_var6 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        39
                    } else {
                        37
                    }
                }
            }
            // LAB_06c8eedd
            37 => {
                slots[0x4e8 / 8] = 17_332;
                42
            }
            // LAB_06c8eeb8
            38 => {
                slots[0x4e0 / 8] = 17_349;
                36
            }
            // LAB_06c8ef0a
            39 => {
                u_var10 = ((0x90000000i64).wrapping_shr((u_var6 & 0x1fu32) as u32) as u64);
                40
            }
            // joined_r0x06c8f435
            40 => {
                if ((u_var10 & 1u64) == 0u64) {
                    41
                } else {
                    slots[0x4e8 / 8] = 17_333;
                    42
                }
            }
            // LAB_06c8d5a4
            41 => {
                slots[0x4e8 / 8] = 17_334;
                42
            }
            42 => {
                if ((u_var1 as i32) == 1i32) {
                    u_var6 = (u_var7 & 0x1fu32);
                    if (((0x9f8ffe0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        pc_var9 = 17_590;
                        if (((15u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) == 0u64) {
                            pc_var9 = 17_589;
                            57
                        } else {
                            57
                        }
                    } else {
                        slots[0x4f0 / 8] = 17_591;
                        58
                    }
                } else {
                    if (((u_var1 as i32) == 0i32)
                        && (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                            != 0u64))
                    {
                        slots[0x4f0 / 8] = 17_590;
                        slots[0x4f8 / 8] = 17_581;
                        43
                    } else {
                        slots[0x4f0 / 8] = 17_589;
                        slots[0x4f8 / 8] = 17_581;
                        if ((u_var1 as i32) == 0i32) {
                            43
                        } else {
                            49
                        }
                    }
                }
            }
            // LAB_06c8d5ec
            43 => {
                u_var6 = (((u_var5 as i32) & 0x1fi32) as u32);
                if (u_var6 == 0x1du32) {
                    slots[0x500 / 8] = 17_585;
                    44
                } else {
                    if (((0x1f000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        if (((0xc0000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                            61
                        } else {
                            49
                        }
                    } else {
                        slots[0x500 / 8] = 17_584;
                        44
                    }
                }
            }
            44 => {
                slots[0x508 / 8] = 17_583;
                45
            }
            // LAB_06c8d610
            45 => {
                if (((0x1c000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    if (((0xe0000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        47
                    } else {
                        46
                    }
                } else {
                    slots[0x510 / 8] = 17_611;
                    67
                }
            }
            // LAB_06c8fb60
            46 => {
                slots[0x510 / 8] = 17_612;
                48
            }
            // LAB_06c8d633
            47 => {
                slots[0x510 / 8] = 17_608;
                48
            }
            // joined_r0x06c8fb6f
            48 => {
                if ((u_var1 as i32) == 1i32) {
                    64
                } else {
                    if ((u_var1 as i32) == 2i32) {
                        52
                    } else {
                        67
                    }
                }
            }
            // LAB_06c8dd0f
            49 => {
                slots[0x500 / 8] = 17_588;
                50
            }
            // joined_r0x06c8ddee
            50 => {
                if ((u_var1 as i32) == 1i32) {
                    62
                } else {
                    slots[0x508 / 8] = 17_583;
                    if ((u_var1 as i32) != 2i32) {
                        if ((u_var1 as i32) == 0i32) {
                            45
                        } else {
                            47
                        }
                    } else {
                        if (((0xc00u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            if (((0x3e6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64)
                            {
                                47
                            } else {
                                51
                            }
                        } else {
                            slots[0x510 / 8] = 17_610;
                            52
                        }
                    }
                }
            }
            // LAB_06c8fb4f
            51 => {
                slots[0x510 / 8] = 17_609;
                48
            }
            // LAB_06c8de28
            52 => {
                if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    u_var10 = ((0xfe0i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                    66
                } else {
                    53
                }
            }
            // LAB_06c8f9be
            53 => {
                slots[0x518 / 8] = 17_655;
                54
            }
            // LAB_06c8d65d
            54 => {
                if ((u_var1 as i32) == 1i32) {
                    68
                } else {
                    55
                }
            }
            // LAB_06c8d667
            55 => {
                if ((u_var1 as i32) != 2i32) {
                    70
                } else {
                    if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            70
                        } else {
                            69
                        }
                    } else {
                        56
                    }
                }
            }
            // LAB_06c8dd9e
            56 => {
                slots[0x520 / 8] = 17_652;
                71
            }
            57 => {
                slots[0x4f0 / 8] = pc_var9;
                58
            }
            58 => {
                if (((0xe0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    pc_var9 = 17_581;
                    if (((0x8ff00u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) != 0u64)
                    {
                        pc_var9 = 17_580;
                        59
                    } else {
                        59
                    }
                } else {
                    slots[0x4f8 / 8] = 17_579;
                    60
                }
            }
            59 => {
                slots[0x4f8 / 8] = pc_var9;
                60
            }
            60 => {
                if (((7u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    61
                } else {
                    if (((0x9f8ffe8u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        49
                    } else {
                        slots[0x500 / 8] = 17_587;
                        62
                    }
                }
            }
            // LAB_06c8dddf
            61 => {
                slots[0x500 / 8] = 17_586;
                50
            }
            // LAB_06c8dd29
            62 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (((0x300u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x508 / 8] = 17_583;
                    if (u_var6 != 3u32) {
                        63
                    } else {
                        slots[0x510 / 8] = 17_613;
                        64
                    }
                } else {
                    slots[0x508 / 8] = 17_582;
                    if (u_var6 != 3u32) {
                        63
                    } else {
                        slots[0x510 / 8] = 17_613;
                        65
                    }
                }
            }
            // LAB_06c8ff30
            63 => {
                if (((7u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    46
                } else {
                    if (((0x9f8ffe0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        if (((0xe0000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                            51
                        } else {
                            47
                        }
                    } else {
                        slots[0x510 / 8] = 17_614;
                        64
                    }
                }
            }
            // LAB_06c8f9af
            64 => {
                if (((0x60000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    53
                } else {
                    65
                }
            }
            65 => {
                u_var10 = ((0x90000000i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                66
            }
            // joined_r0x06c8dd6f
            66 => {
                if ((u_var10 & 1u64) == 0u64) {
                    67
                } else {
                    slots[0x518 / 8] = 17_656;
                    if ((u_var1 as i32) != 1i32) {
                        55
                    } else {
                        68
                    }
                }
            }
            // LAB_06c8d652
            67 => {
                slots[0x518 / 8] = 17_657;
                54
            }
            // LAB_06c8dd8a
            68 => {
                if (((0x60000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    56
                } else {
                    if (((0x90000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        70
                    } else {
                        69
                    }
                }
            }
            // LAB_06c8edcf
            69 => {
                slots[0x520 / 8] = 17_653;
                71
            }
            // LAB_06c8d671
            70 => {
                slots[0x520 / 8] = 17_654;
                71
            }
            71 => {
                b_var2 = (u_var5 as u8);
                if ((u_var1 as i32) == 1i32) {
                    if (((0x90000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        200
                    } else {
                        if (((0x9f8ffefu64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64)
                        {
                            72
                        } else {
                            201
                        }
                    }
                } else {
                    if ((u_var1 as i32) == 2i32) {
                        if (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                            200
                        } else {
                            72
                        }
                    } else {
                        if (((u_var1 as i32) == 0i32)
                            && (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                                != 0u64))
                        {
                            201
                        } else {
                            72
                        }
                    }
                }
            }
            // LAB_06c8d6a9
            72 => {
                slots[0x528 / 8] = 17_316;
                73
            }
            // LAB_06c8d6b4
            73 => {
                if ((u_var1 as i32) == 1i32) {
                    202
                } else {
                    74
                }
            }
            // LAB_06c8d6be
            74 => {
                if ((u_var1 as i32) != 2i32) {
                    if (((u_var1 as i32) != 0i32)
                        || (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                            == 0u64))
                    {
                        204
                    } else {
                        203
                    }
                } else {
                    if (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        204
                    } else {
                        slots[0x530 / 8] = 17_322;
                        75
                    }
                }
            }
            // LAB_06c8daaf
            75 => {
                if ((u_var1 as i32) == 2i32) {
                    206
                } else {
                    76
                }
            }
            // LAB_06c8d6f6
            76 => {
                if ((u_var1 as i32) == 0i32) {
                    u_var6 = (u_var7 & 0x1fu32);
                    if (((0x3f000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                        slots[0x538 / 8] = 17_832;
                        if (((0xc0000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            78
                        } else {
                            77
                        }
                    } else {
                        if (((0xc0000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                            slots[0x538 / 8] = 17_833;
                            77
                        } else {
                            slots[0x538 / 8] = 17_834;
                            78
                        }
                    }
                } else {
                    if ((u_var1 as i32) != 1i32) {
                        81
                    } else {
                        u_var6 = (u_var7 & 0x1fu32);
                        b_var4 = (u_var6 as u8);
                        if (((0x9f8f800u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            if (((0x7efu64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                                81
                            } else {
                                slots[0x538 / 8] = 17_833;
                                82
                            }
                        } else {
                            slots[0x538 / 8] = 17_830;
                            83
                        }
                    }
                }
            }
            // LAB_06c8f7fa
            77 => {
                slots[0x540 / 8] = 17_828;
                208
            }
            // LAB_06c8d72d
            78 => {
                slots[0x540 / 8] = 17_829;
                slots[0x548 / 8] = 17_425;
                79
            }
            // LAB_06c8d748
            79 => {
                if (((0x3f000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    u_var10 = ((0xc0000000i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                    80
                } else {
                    slots[0x550 / 8] = 17_448;
                    213
                }
            }
            // joined_r0x06c8fd28
            80 => {
                if ((u_var10 & 1u64) == 0u64) {
                    211
                } else {
                    slots[0x550 / 8] = 17_449;
                    212
                }
            }
            // LAB_06c90000
            81 => {
                slots[0x538 / 8] = 17_834;
                if ((u_var1 as i32) == 1i32) {
                    82
                } else {
                    207
                }
            }
            // LAB_06c8f178
            82 => {
                b_var4 = (((b_var2 as i32) & 0x1fi32) as u8);
                83
            }
            // LAB_06c8f17d
            83 => {
                pc_var9 = 17_828;
                b_var12 = (((0x9f8ffefu64).wrapping_shr((b_var4 as i32) as u32) & 1u64) == 0u64);
                if b_var12 {
                    pc_var9 = 17_829;
                    84
                } else {
                    84
                }
            }
            84 => {
                slots[0x540 / 8] = pc_var9;
                if b_var12 {
                    209
                } else {
                    slots[0x548 / 8] = 17_426;
                    85
                }
            }
            // LAB_06c8fd90
            85 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (((0x9f8f800u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        u_var10 = ((0x7efi64).wrapping_shr((u_var6) as u32) as u64);
                        80
                    } else {
                        218
                    }
                } else {
                    slots[0x550 / 8] = 17_445;
                    86
                }
            }
            // LAB_06c8db34
            86 => {
                u_var10 = ((0xf0000000i64).wrapping_shr((((u_var7 & 0x1fu32) as i8) as i32) as u32)
                    as u64);
                if (((0x1f0f800u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    220
                } else {
                    slots[0x558 / 8] = 17_185;
                    87
                }
            }
            // LAB_06c8db5a
            87 => {
                pc_var9 = 17_182;
                if (((0xf0000000u64).wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32) & 1u64)
                    != 0u64)
                {
                    pc_var9 = 17_183;
                    88
                } else {
                    88
                }
            }
            88 => {
                slots[0x560 / 8] = pc_var9;
                89
            }
            // LAB_06c8db7e
            89 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (((0x9f00000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    pc_var9 = 17_383;
                    if (((0xf0000000u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64)
                        != 0u64)
                    {
                        pc_var9 = 17_384;
                        90
                    } else {
                        90
                    }
                } else {
                    slots[0x568 / 8] = 17_381;
                    91
                }
            }
            90 => {
                slots[0x568 / 8] = pc_var9;
                91
            }
            91 => {
                if (((0x9f8fc00u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    pc_var9 = 17_175;
                    if (((0xf0000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        216
                    } else {
                        92
                    }
                } else {
                    slots[0x570 / 8] = 17_176;
                    97
                }
            }
            // LAB_06c8d7ca
            92 => {
                slots[0x570 / 8] = pc_var9;
                if ((u_var1 as i32) != 0i32) {
                    if ((u_var1 as i32) != 1i32) {
                        228
                    } else {
                        97
                    }
                } else {
                    slots[0x580 / 8] = 17_386;
                    pc_var9 = 17_379;
                    if (((0xff000000u64).wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32) & 1u64)
                        != 0u64)
                    {
                        pc_var9 = 17_380;
                        93
                    } else {
                        93
                    }
                }
            }
            93 => {
                slots[0x578 / 8] = pc_var9;
                94
            }
            // LAB_06c8d80e
            94 => {
                slots[0x588 / 8] = 17_180;
                slots[0x590 / 8] = 17_811;
                if ((u_var1 as i32) == 0i32) {
                    u_var10 = ((0xff000000i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                    95
                } else {
                    96
                }
            }
            // joined_r0x06c8d837
            95 => {
                if ((u_var10 & 1u64) != 0u64) {
                    slots[0x598 / 8] = 17_567;
                    234
                } else {
                    96
                }
            }
            // LAB_06c8d83d
            96 => {
                slots[0x598 / 8] = 17_564;
                234
            }
            // LAB_06c8f532
            97 => {
                pc_var9 = 17_379;
                if (((0x9f8ffefu64).wrapping_shr((((u_var7 & 0x1fu32) as i8) as i32) as u32)
                    & 1u64)
                    != 0u64)
                {
                    pc_var9 = 17_380;
                    98
                } else {
                    98
                }
            }
            98 => {
                slots[0x578 / 8] = pc_var9;
                if (((0xf0000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x580 / 8] = 17_386;
                    229
                } else {
                    slots[0x580 / 8] = 17_385;
                    99
                }
            }
            // LAB_06c8fb9b
            99 => {
                slots[0x588 / 8] = 17_179;
                if (((0xf9f00000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    101
                } else {
                    100
                }
            }
            // LAB_06c8f5a3
            100 => {
                slots[0x590 / 8] = 17_810;
                102
            }
            // LAB_06c8fbb5
            101 => {
                slots[0x590 / 8] = 17_811;
                102
            }
            102 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (((0x9f8f800u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    if (u_var6 != 0x1cu32) {
                        u_var10 = ((0x7efi64).wrapping_shr((u_var6) as u32) as u64);
                        95
                    } else {
                        233
                    }
                } else {
                    slots[0x598 / 8] = 17_565;
                    103
                }
            }
            // LAB_06c8f5c8
            103 => {
                slots[0x5a0 / 8] = 17_730;
                104
            }
            // joined_r0x06c8f5dc
            104 => {
                if (((0x9f8ffe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x5a8 / 8] = 17_313;
                    if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        105
                    } else {
                        107
                    }
                } else {
                    slots[0x5a8 / 8] = 17_312;
                    if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        107
                    } else {
                        105
                    }
                }
            }
            // LAB_06c8f5fc
            105 => {
                slots[0x5b0 / 8] = 17_314;
                if (((0x90000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    108
                } else {
                    106
                }
            }
            // LAB_06c8f616
            106 => {
                slots[0x5b8 / 8] = 17_153;
                slots[0x5c0 / 8] = 17_310;
                109
            }
            // LAB_06c8dcae
            107 => {
                slots[0x5b0 / 8] = 17_315;
                if (((0x90000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    106
                } else {
                    108
                }
            }
            // LAB_06c8dcc8
            108 => {
                slots[0x5b8 / 8] = 17_154;
                slots[0x5c0 / 8] = 17_311;
                109
            }
            // LAB_06c8f62c
            109 => {
                pc_var9 = 17_807;
                if ((u_var7 & 0x1fu32) == 0x1cu32) {
                    pc_var9 = 17_806;
                    110
                } else {
                    110
                }
            }
            110 => {
                slots[0x5c8 / 8] = pc_var9;
                if (((0xf0000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    114
                } else {
                    slots[0x5d0 / 8] = 17_600;
                    111
                }
            }
            // LAB_06c8f662
            111 => {
                slots[0x5d8 / 8] = 17_638;
                slots[0x5e0 / 8] = 17_804;
                112
            }
            // LAB_06c8f678
            112 => {
                if (((0x70000400u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    248
                } else {
                    slots[0x5e8 / 8] = 17_576;
                    113
                }
            }
            // LAB_06c8f692
            113 => {
                if (((0x60000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    115
                } else {
                    slots[0x5f0 / 8] = 17_688;
                    116
                }
            }
            // LAB_06c8d8cd
            114 => {
                slots[0x5d0 / 8] = 17_601;
                if ((u_var1 as i32) != 0i32) {
                    if ((u_var1 as i32) == 1i32) {
                        if (((0xf0000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                            != 0u64)
                        {
                            111
                        } else {
                            slots[0x5d8 / 8] = 17_639;
                            slots[0x5e0 / 8] = 17_805;
                            112
                        }
                    } else {
                        if ((u_var1 as i32) == 2i32) {
                            b_var12 = (((0xfe6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                                != 0u64);
                            240
                        } else {
                            slots[0x5d8 / 8] = 17_639;
                            slots[0x5e0 / 8] = 17_805;
                            slots[0x5e8 / 8] = 17_575;
                            249
                        }
                    }
                } else {
                    if ((u_var7 & 0x1fu32) != 0x19u32) {
                        slots[0x5d8 / 8] = 17_639;
                        slots[0x5e0 / 8] = 17_805;
                        248
                    } else {
                        slots[0x5d8 / 8] = 17_638;
                        slots[0x5e0 / 8] = 17_804;
                        slots[0x5e8 / 8] = 17_576;
                        115
                    }
                }
            }
            // LAB_06c8d910
            115 => {
                slots[0x5f0 / 8] = 17_687;
                if ((u_var1 as i32) != 1i32) {
                    250
                } else {
                    116
                }
            }
            116 => {
                u_var6 = (u_var7 & 0x1fu32);
                u_var10 = ((0xf0000000i64).wrapping_shr(((u_var6 as i8) as i32) as u32) as u64);
                if (((0x1f0f800u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    pc_var9 = 17_712;
                    if ((u_var10 & 1u64) == 0u64) {
                        pc_var9 = 17_714;
                        117
                    } else {
                        117
                    }
                } else {
                    slots[0x5f8 / 8] = 17_713;
                    118
                }
            }
            117 => {
                slots[0x5f8 / 8] = pc_var9;
                118
            }
            118 => {
                pc_var9 = 17_301;
                if ((u_var10 & 1u64) == 0u64) {
                    pc_var9 = 17_302;
                    119
                } else {
                    119
                }
            }
            119 => {
                slots[0x600 / 8] = pc_var9;
                if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    120
                } else {
                    if (((0x90000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        251
                    } else {
                        121
                    }
                }
            }
            // LAB_06c8fc78
            120 => {
                slots[0x608 / 8] = 17_684;
                252
            }
            // LAB_06c8d98a
            121 => {
                slots[0x608 / 8] = 17_685;
                if ((u_var1 as i32) != 1i32) {
                    253
                } else {
                    122
                }
            }
            // LAB_06c8d99f
            122 => {
                if (((0x60000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    254
                } else {
                    if (((0x90000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        124
                    } else {
                        123
                    }
                }
            }
            // LAB_06c8edaf
            123 => {
                slots[0x610 / 8] = 17_681;
                125
            }
            // LAB_06c8decf
            124 => {
                slots[0x610 / 8] = 17_682;
                125
            }
            125 => {
                if ((u_var1 as i32) != 1i32) {
                    255
                } else {
                    126
                }
            }
            // LAB_06c8d9c8
            126 => {
                pc_var9 = 17_820;
                s_var3 = ((u_var7 & 0x1fu32) as i8);
                u_var10 = ((0xf0000000i64).wrapping_shr((s_var3 as i32) as u32) as u64);
                if ((u_var10 & 1u64) == 0u64) {
                    pc_var9 = 17_821;
                    127
                } else {
                    127
                }
            }
            127 => {
                slots[0x618 / 8] = pc_var9;
                pc_var9 = 17_822;
                if (((0x9f8ffe0u64).wrapping_shr((s_var3 as i32) as u32) & 1u64) != 0u64) {
                    pc_var9 = 17_823;
                    128
                } else {
                    128
                }
            }
            128 => {
                pc_var11 = 17_777;
                slots[0x620 / 8] = pc_var9;
                if ((u_var10 & 1u64) == 0u64) {
                    pc_var11 = 17_776;
                    129
                } else {
                    129
                }
            }
            129 => {
                slots[0x628 / 8] = pc_var11;
                u_var10 = ((0x9f8ffefi64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                130
            }
            // joined_r0x06c8df30
            130 => {
                if ((u_var10 & 1u64) == 0u64) {
                    slots[0x630 / 8] = 17_817;
                    131
                } else {
                    slots[0x630 / 8] = 17_819;
                    131
                }
            }
            131 => {
                slots[0x638 / 8] = 17_814;
                if (((u_var1 as i32) != 1i32)
                    || (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64))
                {
                    132
                } else {
                    slots[0x640 / 8] = 17_816;
                    140
                }
            }
            // LAB_06c8e3c0
            132 => {
                slots[0x640 / 8] = 17_815;
                if ((u_var1 as i32) == 0i32) {
                    u_var10 =
                        ((0xff000000i64).wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32) as u64);
                    pc_var9 = 17_474;
                    u_var6 = (u_var10 as u32);
                    if ((u_var10 & 1u64) == 0u64) {
                        pc_var9 = 17_472;
                        133
                    } else {
                        133
                    }
                } else {
                    if ((u_var1 as i32) == 1i32) {
                        140
                    } else {
                        slots[0x648 / 8] = 17_472;
                        if ((u_var1 as i32) == 2i32) {
                            263
                        } else {
                            if ((u_var1 as i32) == 0i32) {
                                u_var6 = ((0xff000000i64)
                                    .wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32)
                                    as u32);
                                134
                            } else {
                                if ((u_var1 as i32) == 1i32) {
                                    142
                                } else {
                                    slots[0x650 / 8] = 17_647;
                                    if ((u_var1 as i32) == 2i32) {
                                        264
                                    } else {
                                        if ((u_var1 as i32) == 1i32) {
                                            144
                                        } else {
                                            slots[0x658 / 8] = 17_635;
                                            if ((u_var1 as i32) == 2i32) {
                                                265
                                            } else {
                                                if ((u_var1 as i32) == 1i32) {
                                                    146
                                                } else {
                                                    slots[0x660 / 8] = 17_466;
                                                    if ((u_var1 as i32) == 2i32) {
                                                        266
                                                    } else {
                                                        if ((u_var1 as i32) == 1i32) {
                                                            148
                                                        } else {
                                                            slots[0x668 / 8] = 17_469;
                                                            if ((u_var1 as i32) == 2i32) {
                                                                if (((0x3e0u64).wrapping_shr(
                                                                    (u_var7 & 0x1fu32) as u32,
                                                                ) & 1u64)
                                                                    != 0u64)
                                                                {
                                                                    slots[0x670 / 8] = 17_772;
                                                                    268
                                                                } else {
                                                                    139
                                                                }
                                                            } else {
                                                                if ((u_var1 as i32) == 1i32) {
                                                                    150
                                                                } else {
                                                                    139
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            133 => {
                slots[0x648 / 8] = pc_var9;
                134
            }
            // LAB_06c8e400
            134 => {
                b_var12 = ((u_var6 & 1u32) == 0u32);
                pc_var9 = 17_646;
                if b_var12 {
                    pc_var9 = 17_647;
                    135
                } else {
                    135
                }
            }
            135 => {
                slots[0x650 / 8] = pc_var9;
                pc_var9 = 17_634;
                if b_var12 {
                    pc_var9 = 17_635;
                    136
                } else {
                    136
                }
            }
            136 => {
                slots[0x658 / 8] = pc_var9;
                pc_var9 = 17_468;
                if b_var12 {
                    pc_var9 = 17_466;
                    137
                } else {
                    137
                }
            }
            137 => {
                slots[0x660 / 8] = pc_var9;
                pc_var9 = 17_471;
                if b_var12 {
                    pc_var9 = 17_469;
                    138
                } else {
                    138
                }
            }
            138 => {
                slots[0x668 / 8] = pc_var9;
                if b_var12 {
                    slots[0x670 / 8] = 17_771;
                    268
                } else {
                    slots[0x670 / 8] = 17_773;
                    pc_var9 = 17_709;
                    269
                }
            }
            // LAB_06c8e9a6
            139 => {
                slots[0x670 / 8] = 17_771;
                if ((u_var1 as i32) != 0i32) {
                    slots[0x678 / 8] = 17_708;
                    slots[0x680 / 8] = 17_710;
                    270
                } else {
                    if (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        slots[0x678 / 8] = 17_708;
                        slots[0x680 / 8] = 17_710;
                        280
                    } else {
                        slots[0x678 / 8] = 17_709;
                        slots[0x680 / 8] = 17_710;
                        280
                    }
                }
            }
            // LAB_06c8df75
            140 => {
                pc_var9 = 17_472;
                if (((0x9f8ffefu64).wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32) & 1u64)
                    != 0u64)
                {
                    pc_var9 = 17_474;
                    141
                } else {
                    141
                }
            }
            141 => {
                slots[0x648 / 8] = pc_var9;
                142
            }
            // LAB_06c8df9e
            142 => {
                pc_var9 = 17_647;
                if (((0x9f8ffefu64).wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32) & 1u64)
                    != 0u64)
                {
                    pc_var9 = 17_646;
                    143
                } else {
                    143
                }
            }
            143 => {
                slots[0x650 / 8] = pc_var9;
                144
            }
            // LAB_06c8dfc7
            144 => {
                pc_var9 = 17_635;
                if (((0x9f8ffefu64).wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32) & 1u64)
                    != 0u64)
                {
                    pc_var9 = 17_634;
                    145
                } else {
                    145
                }
            }
            145 => {
                slots[0x658 / 8] = pc_var9;
                146
            }
            // LAB_06c8dff0
            146 => {
                pc_var9 = 17_466;
                if (((0x9f8ffefu64).wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32) & 1u64)
                    != 0u64)
                {
                    pc_var9 = 17_468;
                    147
                } else {
                    147
                }
            }
            147 => {
                slots[0x660 / 8] = pc_var9;
                148
            }
            // LAB_06c8e019
            148 => {
                pc_var9 = 17_469;
                if (((0x9f8ffefu64).wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32) & 1u64)
                    != 0u64)
                {
                    pc_var9 = 17_471;
                    149
                } else {
                    149
                }
            }
            149 => {
                slots[0x668 / 8] = pc_var9;
                150
            }
            // LAB_06c8e042
            150 => {
                s_var3 = ((u_var7 & 0x1fu32) as i8);
                pc_var9 = 17_771;
                if (((0x9f8ffefu64).wrapping_shr((s_var3 as i32) as u32) & 1u64) != 0u64) {
                    pc_var9 = 17_773;
                    151
                } else {
                    151
                }
            }
            151 => {
                slots[0x670 / 8] = pc_var9;
                pc_var9 = 17_708;
                if (((0x7efu64).wrapping_shr((s_var3 as i32) as u32) & 1u64) != 0u64) {
                    pc_var9 = 17_709;
                    152
                } else {
                    152
                }
            }
            152 => {
                slots[0x678 / 8] = pc_var9;
                if (((0x9f8f800u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x680 / 8] = 17_710;
                    153
                } else {
                    slots[0x680 / 8] = 17_711;
                    153
                }
            }
            // LAB_06c8e0b3
            153 => {
                pc_var9 = 17_640;
                if (((0x9f8ffefu64).wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32) & 1u64)
                    != 0u64)
                {
                    pc_var9 = 17_641;
                    154
                } else {
                    154
                }
            }
            154 => {
                slots[0x688 / 8] = pc_var9;
                if (((0x9f8ffefu64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    155
                } else {
                    slots[0x690 / 8] = 17_626;
                    158
                }
            }
            // LAB_06c8e4b9
            155 => {
                slots[0x690 / 8] = 17_624;
                if ((u_var1 as i32) != 2i32) {
                    if ((u_var1 as i32) != 1i32) {
                        if ((u_var1 as i32) != 0i32) {
                            271
                        } else {
                            281
                        }
                    } else {
                        158
                    }
                } else {
                    if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        slots[0x698 / 8] = 17_620;
                        273
                    } else {
                        156
                    }
                }
            }
            // LAB_06c8ea27
            156 => {
                slots[0x698 / 8] = 17_622;
                157
            }
            // LAB_06c8ea32
            157 => {
                slots[0x6a0 / 8] = 17_443;
                275
            }
            // joined_r0x06c8e4e2
            158 => {
                if (((0x9f8fc00u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    u_var10 = ((0x3efi64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                    282
                } else {
                    slots[0x698 / 8] = 17_621;
                    159
                }
            }
            // LAB_06c8e536
            159 => {
                pc_var9 = 17_442;
                if (((0x9f8ffefu64).wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32) & 1u64)
                    != 0u64)
                {
                    pc_var9 = 17_444;
                    160
                } else {
                    160
                }
            }
            160 => {
                slots[0x6a0 / 8] = pc_var9;
                161
            }
            // LAB_06c8e55f
            161 => {
                pc_var9 = 17_439;
                if (((0x9f8ffefu64).wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32) & 1u64)
                    != 0u64)
                {
                    pc_var9 = 17_441;
                    162
                } else {
                    162
                }
            }
            162 => {
                slots[0x6a8 / 8] = pc_var9;
                163
            }
            // LAB_06c8e588
            163 => {
                b_var12 = (((0x9f8ffefu64)
                    .wrapping_shr((((u_var7 & 0x1fu32) as i8) as i32) as u32)
                    & 1u64)
                    != 0u64);
                pc_var9 = 17_427;
                if b_var12 {
                    pc_var9 = 17_429;
                    164
                } else {
                    164
                }
            }
            164 => {
                slots[0x6b0 / 8] = pc_var9;
                pc_var9 = 17_764;
                if b_var12 {
                    pc_var9 = 17_766;
                    165
                } else {
                    165
                }
            }
            165 => {
                slots[0x6b8 / 8] = pc_var9;
                if (((0xf0000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x6c0 / 8] = 17_604;
                    slots[0x6c8 / 8] = 17_788;
                    166
                } else {
                    slots[0x6c0 / 8] = 17_603;
                    slots[0x6c8 / 8] = 17_788;
                    166
                }
            }
            // LAB_06c8ec86
            166 => {
                u_var10 = ((7i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                167
            }
            // joined_r0x06c8ebe9
            167 => {
                if ((u_var10 & 1u64) == 0u64) {
                    pc_var9 = 17_067;
                    168
                } else {
                    pc_var9 = 17_066;
                    168
                }
            }
            168 => {
                slots[0x6d0 / 8] = pc_var9;
                169
            }
            // LAB_06c8ebfd
            169 => {
                if ((u_var1 as i32) == 0i32) {
                    172
                } else {
                    if ((u_var1 as i32) != 1i32) {
                        slots[0x6d8 / 8] = 17_168;
                        if ((u_var1 as i32) == 2i32) {
                            if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64)
                            {
                                slots[0x6e0 / 8] = 17_159;
                                slots[0x6e8 / 8] = 17_165;
                                slots[0x6f0 / 8] = 17_163;
                                293
                            } else {
                                292
                            }
                        } else {
                            slots[0x6e0 / 8] = 17_161;
                            slots[0x6e8 / 8] = 17_165;
                            slots[0x6f0 / 8] = 17_163;
                            175
                        }
                    } else {
                        b_var12 = (((0x9f8ffefu64)
                            .wrapping_shr((((u_var7 & 0x1fu32) as i8) as i32) as u32)
                            & 1u64)
                            != 0u64);
                        pc_var9 = 17_168;
                        if b_var12 {
                            pc_var9 = 17_167;
                            170
                        } else {
                            170
                        }
                    }
                }
            }
            170 => {
                slots[0x6d8 / 8] = pc_var9;
                pc_var9 = 17_161;
                if b_var12 {
                    pc_var9 = 17_160;
                    171
                } else {
                    171
                }
            }
            171 => {
                slots[0x6e0 / 8] = pc_var9;
                if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x6e8 / 8] = 17_165;
                    slots[0x6f0 / 8] = 17_163;
                    176
                } else {
                    slots[0x6e8 / 8] = 17_164;
                    slots[0x6f0 / 8] = 17_162;
                    176
                }
            }
            // LAB_06c8e1de
            172 => {
                if (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    291
                } else {
                    slots[0x6d8 / 8] = 17_167;
                    pc_var9 = 17_160;
                    173
                }
            }
            // LAB_06c8e1ff
            173 => {
                slots[0x6e0 / 8] = pc_var9;
                slots[0x6e8 / 8] = 17_165;
                slots[0x6f0 / 8] = 17_163;
                if ((u_var1 as i32) == 0i32) {
                    pc_var9 = 17_561;
                    if (((0xc0000000u64).wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32) & 1u64)
                        != 0u64)
                    {
                        pc_var9 = 17_560;
                        174
                    } else {
                        174
                    }
                } else {
                    175
                }
            }
            174 => {
                slots[0x6f8 / 8] = pc_var9;
                294
            }
            // LAB_06c8e62e
            175 => {
                if ((u_var1 as i32) != 1i32) {
                    293
                } else {
                    176
                }
            }
            176 => {
                u_var5 = (((u_var5 as i32) & 0x1fi32) as u16);
                if ((u_var5 as i32) == 0i32) {
                    slots[0x6f8 / 8] = 17_560;
                    294
                } else {
                    slots[0x6f8 / 8] = 17_561;
                    if (((0x60000000u64).wrapping_shr((u_var5 as i32) as u32) & 1u64) == 0u64) {
                        if (((0x90000000u64).wrapping_shr((u_var5 as i32) as u32) & 1u64) == 0u64) {
                            294
                        } else {
                            177
                        }
                    } else {
                        178
                    }
                }
            }
            // LAB_06c8eb24
            177 => {
                slots[0x700 / 8] = 17_490;
                295
            }
            // LAB_06c8e66d
            178 => {
                slots[0x700 / 8] = 17_489;
                if ((u_var1 as i32) == 1i32) {
                    296
                } else {
                    179
                }
            }
            // LAB_06c8e263
            179 => {
                if ((u_var1 as i32) != 2i32) {
                    297
                } else {
                    if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            297
                        } else {
                            180
                        }
                    } else {
                        181
                    }
                }
            }
            // LAB_06c8ed07
            180 => {
                slots[0x708 / 8] = 17_463;
                298
            }
            // LAB_06c8e696
            181 => {
                slots[0x708 / 8] = 17_462;
                if ((u_var1 as i32) == 1i32) {
                    299
                } else {
                    182
                }
            }
            // LAB_06c8e282
            182 => {
                if ((u_var1 as i32) == 2i32) {
                    if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        u_var10 = ((0xfe0i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                        185
                    } else {
                        184
                    }
                } else {
                    183
                }
            }
            // LAB_06c8e28c
            183 => {
                slots[0x710 / 8] = 17_475;
                186
            }
            // LAB_06c8e6bf
            184 => {
                slots[0x710 / 8] = 17_476;
                186
            }
            // joined_r0x06c8f3bd
            185 => {
                if ((u_var10 & 1u64) == 0u64) {
                    183
                } else {
                    slots[0x710 / 8] = 17_477;
                    186
                }
            }
            186 => {
                if ((u_var1 as i32) == 1i32) {
                    if ((u_var7 & 0x1fu32) == 3u32) {
                        slots[0x718 / 8] = 17_562;
                        188
                    } else {
                        187
                    }
                } else {
                    slots[0x718 / 8] = 17_563;
                    if ((u_var1 as i32) != 0i32) {
                        slots[0x720 / 8] = 17_616;
                        if ((u_var1 as i32) == 1i32) {
                            301
                        } else {
                            slots[0x728 / 8] = 17_075;
                            if ((u_var1 as i32) != 2i32) {
                                192
                            } else {
                                if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64)
                                {
                                    303
                                } else {
                                    u_var10 =
                                        ((0xfe0i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                                    304
                                }
                            }
                        }
                    } else {
                        pc_var9 = 17_615;
                        b_var12 = (((0xff000000u64)
                            .wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32)
                            & 1u64)
                            == 0u64);
                        if b_var12 {
                            pc_var9 = 17_616;
                            190
                        } else {
                            190
                        }
                    }
                }
            }
            // LAB_06c8e6e2
            187 => {
                slots[0x718 / 8] = 17_563;
                188
            }
            188 => {
                if (((0x9f8ffe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    300
                } else {
                    pc_var9 = 17_616;
                    if (((15u64).wrapping_shr((((u_var7 & 0x1fu32) as i8) as i32) as u32) & 1u64)
                        != 0u64)
                    {
                        pc_var9 = 17_615;
                        189
                    } else {
                        189
                    }
                }
            }
            189 => {
                slots[0x720 / 8] = pc_var9;
                301
            }
            190 => {
                slots[0x720 / 8] = pc_var9;
                pc_var9 = 17_075;
                if !(b_var12) {
                    pc_var9 = 17_074;
                    191
                } else {
                    191
                }
            }
            191 => {
                slots[0x728 / 8] = pc_var9;
                192
            }
            // LAB_06c8e2f7
            192 => {
                slots[0x730 / 8] = 17_734;
                193
            }
            // LAB_06c8e302
            193 => {
                if ((u_var1 as i32) != 1i32) {
                    305
                } else {
                    194
                }
            }
            // LAB_06c8e77c
            194 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (((0x90000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x738 / 8] = 17_744;
                    slots[0x740 / 8] = 17_739;
                    if (((15u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        195
                    } else {
                        196
                    }
                } else {
                    slots[0x738 / 8] = 17_745;
                    slots[0x740 / 8] = 17_740;
                    if (((15u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                        196
                    } else {
                        195
                    }
                }
            }
            // LAB_06c8f9f5
            195 => {
                slots[0x748 / 8] = 17_458;
                197
            }
            // LAB_06c8e7b5
            196 => {
                slots[0x748 / 8] = 17_457;
                197
            }
            197 => {
                u_var6 = (u_var7 & 0x1fu32);
                pc_var9 = 17_774;
                if (((0x3e0u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) != 0u64) {
                    pc_var9 = 17_775;
                    198
                } else {
                    198
                }
            }
            198 => {
                slots[0x750 / 8] = pc_var9;
                if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    u_var10 = ((0x99f8f800i64).wrapping_shr((u_var6) as u32) as u64);
                    307
                } else {
                    199
                }
            }
            // LAB_06c8ece4
            199 => {
                slots[0x758 / 8] = 17_390;
                309
            }
            // LAB_06c8edf4
            200 => {
                slots[0x528 / 8] = 17_317;
                73
            }
            // LAB_06c8da7b
            201 => {
                slots[0x528 / 8] = 17_318;
                if ((u_var1 as i32) != 1i32) {
                    74
                } else {
                    202
                }
            }
            // LAB_06c8da90
            202 => {
                if (((0x90000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    slots[0x530 / 8] = 17_322;
                    75
                } else {
                    if (((0x9f8ffefu64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        204
                    } else {
                        203
                    }
                }
            }
            // LAB_06c8dbcf
            203 => {
                slots[0x530 / 8] = 17_323;
                205
            }
            // LAB_06c8d6e1
            204 => {
                slots[0x530 / 8] = 17_324;
                205
            }
            205 => {
                if ((u_var1 as i32) != 2i32) {
                    76
                } else {
                    206
                }
            }
            // LAB_06c8dab9
            206 => {
                if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x538 / 8] = 17_834;
                    207
                } else {
                    slots[0x538 / 8] = 17_831;
                    slots[0x540 / 8] = 17_829;
                    slots[0x548 / 8] = 17_425;
                    217
                }
            }
            // LAB_06c8fa1b
            207 => {
                slots[0x540 / 8] = 17_829;
                if ((u_var1 as i32) == 0i32) {
                    if (((0xc0000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        208
                    } else {
                        209
                    }
                } else {
                    slots[0x548 / 8] = 17_425;
                    if ((u_var1 as i32) == 2i32) {
                        217
                    } else {
                        210
                    }
                }
            }
            // LAB_06c8fa43
            208 => {
                slots[0x548 / 8] = 17_426;
                79
            }
            // LAB_06c8fd68
            209 => {
                slots[0x548 / 8] = 17_425;
                if ((u_var1 as i32) != 2i32) {
                    if ((u_var1 as i32) == 0i32) {
                        79
                    } else {
                        210
                    }
                } else {
                    217
                }
            }
            // LAB_06c8fd86
            210 => {
                if ((u_var1 as i32) == 1i32) {
                    85
                } else {
                    211
                }
            }
            // LAB_06c8d766
            211 => {
                slots[0x550 / 8] = 17_450;
                212
            }
            // joined_r0x06c8db1f
            212 => {
                if ((u_var1 as i32) != 0i32) {
                    if ((u_var1 as i32) == 1i32) {
                        86
                    } else {
                        if ((u_var1 as i32) == 2i32) {
                            219
                        } else {
                            slots[0x558 / 8] = 17_188;
                            222
                        }
                    }
                } else {
                    213
                }
            }
            // joined_r0x06c8dbf4
            213 => {
                if (((0x1f000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x558 / 8] = 17_188;
                    if (((0x1f000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        214
                    } else {
                        slots[0x560 / 8] = 17_182;
                        223
                    }
                } else {
                    slots[0x558 / 8] = 17_187;
                    214
                }
            }
            // LAB_06c8dc05
            214 => {
                slots[0x560 / 8] = 17_181;
                215
            }
            // LAB_06c8dc10
            215 => {
                slots[0x568 / 8] = 17_382;
                216
            }
            // LAB_06c8d7c3
            216 => {
                pc_var9 = 17_177;
                92
            }
            // LAB_06c8daee
            217 => {
                if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        211
                    } else {
                        218
                    }
                } else {
                    slots[0x550 / 8] = 17_447;
                    219
                }
            }
            // LAB_06c8db11
            218 => {
                slots[0x550 / 8] = 17_446;
                212
            }
            // LAB_06c8f6c2
            219 => {
                u_var10 = ((0xfe6i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                220
            }
            // joined_r0x06c8fe4b
            220 => {
                if ((u_var10 & 1u64) == 0u64) {
                    pc_var9 = 17_188;
                    221
                } else {
                    pc_var9 = 17_184;
                    221
                }
            }
            221 => {
                slots[0x558 / 8] = pc_var9;
                222
            }
            // LAB_06c8f6e4
            222 => {
                if ((u_var1 as i32) == 1i32) {
                    87
                } else {
                    if ((u_var1 as i32) != 2i32) {
                        slots[0x560 / 8] = 17_182;
                        if ((u_var1 as i32) == 0i32) {
                            if (((0x1f000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                                != 0u64)
                            {
                                215
                            } else {
                                223
                            }
                        } else {
                            if ((u_var1 as i32) == 1i32) {
                                89
                            } else {
                                if ((u_var1 as i32) == 2i32) {
                                    225
                                } else {
                                    223
                                }
                            }
                        }
                    } else {
                        pc_var9 = 17_182;
                        if (((0xfe6u64).wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32) & 1u64)
                            != 0u64)
                        {
                            pc_var9 = 17_183;
                            224
                        } else {
                            224
                        }
                    }
                }
            }
            // LAB_06c8d7b8
            223 => {
                slots[0x568 / 8] = 17_383;
                216
            }
            224 => {
                slots[0x560 / 8] = pc_var9;
                225
            }
            // LAB_06c8f721
            225 => {
                pc_var9 = 17_383;
                b_var12 =
                    (((0xfe6u64).wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32) & 1u64) != 0u64);
                if b_var12 {
                    pc_var9 = 17_384;
                    226
                } else {
                    226
                }
            }
            226 => {
                slots[0x568 / 8] = pc_var9;
                pc_var9 = 17_177;
                if b_var12 {
                    pc_var9 = 17_175;
                    227
                } else {
                    227
                }
            }
            227 => {
                slots[0x570 / 8] = pc_var9;
                228
            }
            // LAB_06c8f763
            228 => {
                slots[0x578 / 8] = 17_379;
                if ((u_var1 as i32) == 2i32) {
                    if (((0xfe6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        slots[0x580 / 8] = 17_386;
                        230
                    } else {
                        slots[0x580 / 8] = 17_385;
                        231
                    }
                } else {
                    slots[0x580 / 8] = 17_386;
                    if ((u_var1 as i32) == 1i32) {
                        229
                    } else {
                        if ((u_var1 as i32) != 2i32) {
                            94
                        } else {
                            230
                        }
                    }
                }
            }
            // LAB_06c8f575
            229 => {
                if (((0xf0000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    99
                } else {
                    slots[0x588 / 8] = 17_180;
                    if (((0xf9f00000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        101
                    } else {
                        100
                    }
                }
            }
            // LAB_06c8f797
            230 => {
                if (((0xfe6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    231
                } else {
                    slots[0x588 / 8] = 17_180;
                    slots[0x590 / 8] = 17_811;
                    232
                }
            }
            // LAB_06c8fb1b
            231 => {
                slots[0x588 / 8] = 17_179;
                slots[0x590 / 8] = 17_810;
                232
            }
            232 => {
                if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    96
                } else {
                    233
                }
            }
            // LAB_06c8f7d0
            233 => {
                slots[0x598 / 8] = 17_566;
                234
            }
            // joined_r0x06c8d84c
            234 => {
                if ((u_var1 as i32) == 1i32) {
                    if (((0x9f8f800u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        103
                    } else {
                        pc_var9 = 17_729;
                        if (((0x3efu64).wrapping_shr((((u_var7 & 0x1fu32) as i8) as i32) as u32)
                            & 1u64)
                            != 0u64)
                        {
                            pc_var9 = 17_731;
                            235
                        } else {
                            235
                        }
                    }
                } else {
                    pc_var9 = 17_729;
                    if (((u_var1 as i32) == 0i32)
                        && (((0xfd000000u64).wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32)
                            & 1u64)
                            != 0u64))
                    {
                        pc_var9 = 17_731;
                        236
                    } else {
                        236
                    }
                }
            }
            235 => {
                slots[0x5a0 / 8] = pc_var9;
                104
            }
            236 => {
                slots[0x5a0 / 8] = pc_var9;
                slots[0x5a8 / 8] = 17_313;
                slots[0x5b0 / 8] = 17_315;
                if ((u_var1 as i32) != 2i32) {
                    slots[0x5b8 / 8] = 17_154;
                    slots[0x5c0 / 8] = 17_311;
                    if ((u_var1 as i32) == 1i32) {
                        109
                    } else {
                        slots[0x5c8 / 8] = 17_807;
                        114
                    }
                } else {
                    slots[0x5c8 / 8] = 17_807;
                    b_var12 = (((0xfe0u64).wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32)
                        & 1u64)
                        == 0u64);
                    pc_var9 = 17_153;
                    if b_var12 {
                        pc_var9 = 17_154;
                        237
                    } else {
                        237
                    }
                }
            }
            237 => {
                slots[0x5b8 / 8] = pc_var9;
                pc_var9 = 17_310;
                if b_var12 {
                    pc_var9 = 17_311;
                    238
                } else {
                    238
                }
            }
            238 => {
                slots[0x5c0 / 8] = pc_var9;
                pc_var9 = 17_600;
                b_var12 =
                    (((0xfe6u64).wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32) & 1u64) != 0u64);
                if !(b_var12) {
                    pc_var9 = 17_601;
                    239
                } else {
                    239
                }
            }
            239 => {
                slots[0x5d0 / 8] = pc_var9;
                240
            }
            // joined_r0x06c900f6
            240 => {
                if b_var12 {
                    slots[0x5d8 / 8] = 17_638;
                    241
                } else {
                    slots[0x5d8 / 8] = 17_639;
                    241
                }
            }
            241 => {
                if (((0xfe6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x5e0 / 8] = 17_805;
                    242
                } else {
                    slots[0x5e0 / 8] = 17_804;
                    242
                }
            }
            242 => {
                if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    248
                } else {
                    slots[0x5e8 / 8] = 17_576;
                    u_var10 = ((0x3e0i64).wrapping_shr((((u_var7 & 0x1fu32) as i8) as i32) as u32)
                        as u64);
                    u_var6 = (u_var10 as u32);
                    if ((u_var10 & 1u64) == 0u64) {
                        244
                    } else {
                        243
                    }
                }
            }
            // LAB_06c8fc3b
            243 => {
                slots[0x5f0 / 8] = 17_689;
                246
            }
            // LAB_06c8f8e9
            244 => {
                slots[0x5f0 / 8] = 17_688;
                245
            }
            // LAB_06c8f8f4
            245 => {
                u_var6 = ((6i64).wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32) as u32);
                246
            }
            246 => {
                if (((0xfe6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x5f8 / 8] = 17_714;
                    slots[0x600 / 8] = 17_302;
                    247
                } else {
                    slots[0x5f8 / 8] = 17_712;
                    slots[0x600 / 8] = 17_301;
                    247
                }
            }
            247 => {
                if ((u_var6 & 1u32) != 0u32) {
                    120
                } else {
                    if (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        121
                    } else {
                        251
                    }
                }
            }
            // LAB_06c8de66
            248 => {
                slots[0x5e8 / 8] = 17_575;
                if ((u_var1 as i32) == 2i32) {
                    u_var10 =
                        ((6i64).wrapping_shr((((u_var7 & 0x1fu32) as i8) as i32) as u32) as u64);
                    u_var6 = (u_var10 as u32);
                    if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if ((u_var10 & 1u64) == 0u64) {
                            115
                        } else {
                            244
                        }
                    } else {
                        243
                    }
                } else {
                    249
                }
            }
            // LAB_06c8de7b
            249 => {
                if ((u_var1 as i32) == 1i32) {
                    113
                } else {
                    slots[0x5f0 / 8] = 17_687;
                    250
                }
            }
            // LAB_06c8de90
            250 => {
                if ((u_var1 as i32) == 2i32) {
                    245
                } else {
                    slots[0x5f8 / 8] = 17_714;
                    slots[0x600 / 8] = 17_302;
                    251
                }
            }
            // LAB_06c8deb0
            251 => {
                slots[0x608 / 8] = 17_686;
                252
            }
            // LAB_06c8debb
            252 => {
                if ((u_var1 as i32) == 1i32) {
                    122
                } else {
                    253
                }
            }
            // LAB_06c8dec5
            253 => {
                if ((u_var1 as i32) != 2i32) {
                    124
                } else {
                    if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            124
                        } else {
                            123
                        }
                    } else {
                        254
                    }
                }
            }
            // LAB_06c8d9b3
            254 => {
                slots[0x610 / 8] = 17_680;
                if ((u_var1 as i32) == 1i32) {
                    126
                } else {
                    255
                }
            }
            // LAB_06c8dee4
            255 => {
                if (((u_var1 as i32) != 2i32)
                    || (((0xfe6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64))
                {
                    slots[0x618 / 8] = 17_821;
                    slots[0x620 / 8] = 17_822;
                    if ((u_var1 as i32) == 2i32) {
                        256
                    } else {
                        slots[0x628 / 8] = 17_776;
                        if ((u_var1 as i32) == 0i32) {
                            u_var10 =
                                ((0xff000000i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                            130
                        } else {
                            slots[0x630 / 8] = 17_817;
                            if ((u_var1 as i32) == 2i32) {
                                262
                            } else {
                                slots[0x638 / 8] = 17_814;
                                132
                            }
                        }
                    }
                } else {
                    slots[0x618 / 8] = 17_820;
                    slots[0x620 / 8] = 17_822;
                    256
                }
            }
            // LAB_06c8e8b2
            256 => {
                pc_var9 = 17_776;
                if (((0xfe6u64).wrapping_shr((((u_var7 & 0x1fu32) as i8) as i32) as u32) & 1u64)
                    != 0u64)
                {
                    pc_var9 = 17_777;
                    257
                } else {
                    257
                }
            }
            257 => {
                slots[0x628 / 8] = pc_var9;
                if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x630 / 8] = 17_817;
                    262
                } else {
                    slots[0x630 / 8] = 17_818;
                    slots[0x638 / 8] = 17_813;
                    slots[0x640 / 8] = 17_815;
                    258
                }
            }
            // LAB_06c8fa79
            258 => {
                slots[0x648 / 8] = 17_473;
                259
            }
            // LAB_06c8fa84
            259 => {
                slots[0x650 / 8] = 17_645;
                260
            }
            // LAB_06c8fa8f
            260 => {
                slots[0x658 / 8] = 17_633;
                261
            }
            // LAB_06c8fa9a
            261 => {
                slots[0x660 / 8] = 17_467;
                267
            }
            // LAB_06c8e8f5
            262 => {
                if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    slots[0x638 / 8] = 17_813;
                    slots[0x640 / 8] = 17_815;
                    258
                } else {
                    slots[0x638 / 8] = 17_814;
                    slots[0x640 / 8] = 17_815;
                    slots[0x648 / 8] = 17_472;
                    263
                }
            }
            // LAB_06c8e92a
            263 => {
                if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    259
                } else {
                    slots[0x650 / 8] = 17_647;
                    264
                }
            }
            // LAB_06c8e949
            264 => {
                if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    260
                } else {
                    slots[0x658 / 8] = 17_635;
                    265
                }
            }
            // LAB_06c8e968
            265 => {
                if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    261
                } else {
                    slots[0x660 / 8] = 17_466;
                    266
                }
            }
            // LAB_06c8e987
            266 => {
                if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x668 / 8] = 17_469;
                    139
                } else {
                    267
                }
            }
            267 => {
                slots[0x668 / 8] = 17_470;
                slots[0x670 / 8] = 17_772;
                268
            }
            // LAB_06c8f95b
            268 => {
                pc_var9 = 17_708;
                269
            }
            // LAB_06c8e47f
            269 => {
                slots[0x678 / 8] = pc_var9;
                slots[0x680 / 8] = 17_710;
                if ((u_var1 as i32) == 0i32) {
                    280
                } else {
                    270
                }
            }
            // LAB_06c8e9d0
            270 => {
                if ((u_var1 as i32) == 1i32) {
                    153
                } else {
                    if ((u_var1 as i32) != 2i32) {
                        slots[0x688 / 8] = 17_640;
                        slots[0x690 / 8] = 17_624;
                        271
                    } else {
                        pc_var9 = 17_640;
                        if (((0xfe0u64).wrapping_shr((((u_var7 & 0x1fu32) as i8) as i32) as u32)
                            & 1u64)
                            != 0u64)
                        {
                            pc_var9 = 17_641;
                            272
                        } else {
                            272
                        }
                    }
                }
            }
            // LAB_06c8ff0e
            271 => {
                slots[0x698 / 8] = 17_620;
                if ((u_var1 as i32) == 2i32) {
                    273
                } else {
                    283
                }
            }
            272 => {
                slots[0x688 / 8] = pc_var9;
                if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    slots[0x690 / 8] = 17_625;
                    156
                } else {
                    slots[0x690 / 8] = 17_624;
                    slots[0x698 / 8] = 17_620;
                    273
                }
            }
            // LAB_06c8eb4e
            273 => {
                if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    157
                } else {
                    slots[0x6a0 / 8] = 17_442;
                    274
                }
            }
            // LAB_06c8eb6d
            274 => {
                if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x6a8 / 8] = 17_439;
                    276
                } else {
                    275
                }
            }
            // LAB_06c8ea3d
            275 => {
                slots[0x6a8 / 8] = 17_440;
                277
            }
            // LAB_06c8eb8c
            276 => {
                if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    288
                } else {
                    277
                }
            }
            277 => {
                slots[0x6b0 / 8] = 17_428;
                slots[0x6b8 / 8] = 17_765;
                278
            }
            // LAB_06c8ea5e
            278 => {
                pc_var9 = 17_604;
                if (((0xfe6u64).wrapping_shr((((u_var7 & 0x1fu32) as i8) as i32) as u32) & 1u64)
                    != 0u64)
                {
                    pc_var9 = 17_603;
                    279
                } else {
                    279
                }
            }
            279 => {
                slots[0x6c0 / 8] = pc_var9;
                if (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x6c8 / 8] = 17_788;
                    slots[0x6d0 / 8] = 17_067;
                    290
                } else {
                    slots[0x6c8 / 8] = 17_789;
                    slots[0x6d0 / 8] = 17_067;
                    290
                }
            }
            // LAB_06c8e49a
            280 => {
                if (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x688 / 8] = 17_640;
                    155
                } else {
                    slots[0x688 / 8] = 17_641;
                    slots[0x690 / 8] = 17_626;
                    281
                }
            }
            // LAB_06c8e501
            281 => {
                u_var10 = ((0xff000000i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                282
            }
            // joined_r0x06c8e50f
            282 => {
                if ((u_var10 & 1u64) != 0u64) {
                    slots[0x698 / 8] = 17_623;
                    if ((u_var1 as i32) == 0i32) {
                        284
                    } else {
                        283
                    }
                } else {
                    slots[0x698 / 8] = 17_620;
                    if ((u_var1 as i32) != 0i32) {
                        283
                    } else {
                        284
                    }
                }
            }
            // LAB_06c8e52c
            283 => {
                if ((u_var1 as i32) == 1i32) {
                    159
                } else {
                    slots[0x6a0 / 8] = 17_442;
                    if ((u_var1 as i32) == 2i32) {
                        274
                    } else {
                        if ((u_var1 as i32) == 0i32) {
                            u_var6 = ((0xff000000i64)
                                .wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32)
                                as u32);
                            286
                        } else {
                            if ((u_var1 as i32) == 1i32) {
                                161
                            } else {
                                slots[0x6a8 / 8] = 17_439;
                                if ((u_var1 as i32) != 2i32) {
                                    if ((u_var1 as i32) == 1i32) {
                                        163
                                    } else {
                                        288
                                    }
                                } else {
                                    276
                                }
                            }
                        }
                    }
                }
            }
            // LAB_06c8e12f
            284 => {
                u_var10 = ((0xff000000i64).wrapping_shr(((b_var2 as i32) & 0x1fi32) as u32) as u64);
                pc_var9 = 17_444;
                u_var6 = (u_var10 as u32);
                if ((u_var10 & 1u64) == 0u64) {
                    pc_var9 = 17_442;
                    285
                } else {
                    285
                }
            }
            285 => {
                slots[0x6a0 / 8] = pc_var9;
                286
            }
            // LAB_06c8e15b
            286 => {
                b_var12 = ((u_var6 & 1u32) == 0u32);
                pc_var9 = 17_441;
                if b_var12 {
                    pc_var9 = 17_439;
                    287
                } else {
                    287
                }
            }
            287 => {
                slots[0x6a8 / 8] = pc_var9;
                if b_var12 {
                    288
                } else {
                    slots[0x6b0 / 8] = 17_429;
                    pc_var9 = 17_766;
                    289
                }
            }
            // LAB_06c8eba0
            288 => {
                slots[0x6b0 / 8] = 17_427;
                pc_var9 = 17_764;
                289
            }
            289 => {
                slots[0x6b8 / 8] = pc_var9;
                if ((u_var1 as i32) == 2i32) {
                    278
                } else {
                    slots[0x6c0 / 8] = 17_604;
                    slots[0x6c8 / 8] = 17_788;
                    if ((u_var1 as i32) == 0i32) {
                        if (((0x1c000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                            == 0u64)
                        {
                            u_var10 =
                                ((0xc0000000i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                            167
                        } else {
                            slots[0x6d0 / 8] = 17_065;
                            172
                        }
                    } else {
                        if ((u_var1 as i32) == 1i32) {
                            166
                        } else {
                            slots[0x6d0 / 8] = 17_067;
                            if ((u_var1 as i32) != 2i32) {
                                169
                            } else {
                                290
                            }
                        }
                    }
                }
            }
            290 => {
                if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    291
                } else {
                    slots[0x6d8 / 8] = 17_166;
                    slots[0x6e0 / 8] = 17_159;
                    slots[0x6e8 / 8] = 17_165;
                    slots[0x6f0 / 8] = 17_163;
                    293
                }
            }
            // LAB_06c8ebc0
            291 => {
                slots[0x6d8 / 8] = 17_168;
                292
            }
            // LAB_06c8ebcb
            292 => {
                pc_var9 = 17_161;
                173
            }
            // LAB_06c8eaec
            293 => {
                slots[0x6f8 / 8] = 17_561;
                if ((u_var1 as i32) == 2i32) {
                    if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        178
                    } else {
                        if (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                            177
                        } else {
                            294
                        }
                    }
                } else {
                    294
                }
            }
            // LAB_06c8e24e
            294 => {
                slots[0x700 / 8] = 17_491;
                295
            }
            // LAB_06c8e259
            295 => {
                if ((u_var1 as i32) != 1i32) {
                    179
                } else {
                    296
                }
            }
            // LAB_06c8e682
            296 => {
                if (((0x60000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    181
                } else {
                    if (((0x90000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        180
                    } else {
                        297
                    }
                }
            }
            // LAB_06c8e26d
            297 => {
                slots[0x708 / 8] = 17_464;
                298
            }
            // LAB_06c8e278
            298 => {
                if ((u_var1 as i32) != 1i32) {
                    182
                } else {
                    299
                }
            }
            // LAB_06c8e6ab
            299 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    184
                } else {
                    if (((0x9f8ffe0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        u_var10 = ((0x90000000i64).wrapping_shr((u_var6) as u32) as u64);
                        185
                    } else {
                        slots[0x710 / 8] = 17_478;
                        if (u_var6 != 3u32) {
                            187
                        } else {
                            slots[0x718 / 8] = 17_562;
                            300
                        }
                    }
                }
            }
            // LAB_06c8ed86
            300 => {
                slots[0x720 / 8] = 17_617;
                301
            }
            // LAB_06c8e720
            301 => {
                u_var6 = (u_var7 & 0x1fu32);
                pc_var9 = 17_075;
                if (((15u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) != 0u64) {
                    pc_var9 = 17_074;
                    302
                } else {
                    302
                }
            }
            302 => {
                slots[0x728 / 8] = pc_var9;
                if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    303
                } else {
                    u_var10 = ((0x90000000i64).wrapping_shr((u_var6) as u32) as u64);
                    304
                }
            }
            // LAB_06c8fdb8
            303 => {
                slots[0x730 / 8] = 17_735;
                193
            }
            // joined_r0x06c8fed7
            304 => {
                if ((u_var10 & 1u64) == 0u64) {
                    192
                } else {
                    slots[0x730 / 8] = 17_736;
                    if ((u_var1 as i32) == 1i32) {
                        194
                    } else {
                        305
                    }
                }
            }
            // LAB_06c8e30c
            305 => {
                if (((u_var1 as i32) == 2i32)
                    && (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64))
                {
                    slots[0x738 / 8] = 17_745;
                    slots[0x740 / 8] = 17_740;
                    slots[0x748 / 8] = 17_458;
                    306
                } else {
                    slots[0x738 / 8] = 17_744;
                    slots[0x740 / 8] = 17_739;
                    if (((u_var1 as i32) != 0i32)
                        || (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                            == 0u64))
                    {
                        slots[0x748 / 8] = 17_458;
                        306
                    } else {
                        slots[0x748 / 8] = 17_457;
                        slots[0x750 / 8] = 17_774;
                        308
                    }
                }
            }
            // LAB_06c8ecbb
            306 => {
                slots[0x750 / 8] = 17_774;
                if ((u_var1 as i32) == 2i32) {
                    if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        199
                    } else {
                        u_var10 = ((0xfe0i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                        307
                    }
                } else {
                    308
                }
            }
            // joined_r0x06c8fac9
            307 => {
                if ((u_var10 & 1u64) != 0u64) {
                    slots[0x758 / 8] = 17_389;
                    309
                } else {
                    308
                }
            }
            308 => {
                slots[0x758 / 8] = 17_388;
                309
            }
            // joined_r0x06c8e36e
            309 => {
                if ((u_var1 as i32) == 1i32) {
                    u_var7 = (u_var7 & 0x1fu32);
                    pc_var9 = 17_760;
                    if (((0x9f8fc00u64).wrapping_shr(((u_var7 as i8) as i32) as u32) & 1u64)
                        != 0u64)
                    {
                        pc_var9 = 17_761;
                        310
                    } else {
                        310
                    }
                } else {
                    slots[0x760 / 8] = 17_760;
                    slots[0x768 / 8] = 17_757;
                    if ((u_var1 as i32) != 2i32) {
                        314
                    } else {
                        if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                            312
                        } else {
                            u_var10 = ((0xfe0i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                            313
                        }
                    }
                }
            }
            310 => {
                slots[0x760 / 8] = pc_var9;
                if (((0x7e0u64).wrapping_shr((u_var7) as u32) & 1u64) == 0u64) {
                    if (((0x9f8f800u64).wrapping_shr((u_var7) as u32) & 1u64) == 0u64) {
                        slots[0x768 / 8] = 17_757;
                        311
                    } else {
                        slots[0x768 / 8] = 17_758;
                        311
                    }
                } else {
                    slots[0x768 / 8] = 17_759;
                    311
                }
            }
            311 => {
                if (((0x60000000u64).wrapping_shr((u_var7) as u32) & 1u64) != 0u64) {
                    312
                } else {
                    u_var10 = ((0x99f8fc00i64).wrapping_shr((u_var7) as u32) as u64);
                    313
                }
            }
            // LAB_06c8ed49
            312 => {
                slots[0x770 / 8] = 17_551;
                return;
            }
            313 => {
                if ((u_var10 & 1u64) != 0u64) {
                    slots[0x770 / 8] = 17_550;
                    return;
                } else {
                    314
                }
            }
            // LAB_06c8e394
            314 => {
                slots[0x770 / 8] = 17_549;
                return;
            }
            _ => unreachable!(),
        };
    }
}

pub(crate) fn _nv005950rm(slots: &mut Slots, input: Input) {
    let mut b_var3: u8 = 0;
    let mut b_var5: u8 = 0;
    let mut b_var11: bool = false;
    let mut pc_var7: u32 = 0;
    let mut s_var4: i8 = 0;
    let mut u_var1: u16 = 0;
    let mut u_var2: u16 = 0;
    let mut u_var6: u32 = 0;
    let mut u_var8: u32 = 0;
    let mut u_var9: u64 = 0;
    let mut u_var10: u32 = 0;
    let mut block = 0;
    loop {
        block = match block {
            0 => {
                u_var1 = input.chip;
                u_var2 = ((u_var1 as i32).wrapping_shr((5i32) as u32) as u16);
                u_var8 = (u_var1 as u32);
                if ((u_var2 as i32) == 2i32) {
                    if (((0xfe0u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((6u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            1
                        } else {
                            slots[0x778 / 8] = 17_547;
                            10
                        }
                    } else {
                        slots[0x778 / 8] = 17_548;
                        10
                    }
                } else {
                    if ((u_var2 as i32) != 1i32) {
                        1
                    } else {
                        u_var6 = (((u_var1 as i32) & 0x1fi32) as u32);
                        pc_var7 = 17_547;
                        if (((0x60000000u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64)
                            == 0u64)
                        {
                            pc_var7 = 17_546;
                            2
                        } else {
                            2
                        }
                    }
                }
            }
            // LAB_06c8bb5f
            1 => {
                slots[0x778 / 8] = 17_546;
                10
            }
            2 => {
                slots[0x778 / 8] = pc_var7;
                pc_var7 = 17_195;
                if (((6u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) != 0u64) {
                    pc_var7 = 17_194;
                    3
                } else {
                    3
                }
            }
            3 => {
                slots[0x780 / 8] = pc_var7;
                if (((0x9f8f800u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x788 / 8] = 17_329;
                    if (((0x70000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                        4
                    } else {
                        5
                    }
                } else {
                    slots[0x788 / 8] = 17_330;
                    if (((0x70000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        5
                    } else {
                        4
                    }
                }
            }
            // LAB_06c8c006
            4 => {
                slots[0x790 / 8] = 17_081;
                slots[0x798 / 8] = 17_082;
                7
            }
            // LAB_06c8cfc2
            5 => {
                slots[0x790 / 8] = 17_080;
                slots[0x798 / 8] = 17_083;
                6
            }
            // LAB_06c8cfd8
            6 => {
                u_var6 = (u_var8 & 0x1fu32);
                7
            }
            7 => {
                if (u_var6 == 0x1du32) {
                    9
                } else {
                    if (((0x50000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        13
                    } else {
                        8
                    }
                }
            }
            // LAB_06c8cba8
            8 => {
                slots[0x7a0 / 8] = 17_085;
                14
            }
            // LAB_06c8cbc0
            9 => {
                slots[0x7a0 / 8] = 17_084;
                14
            }
            // LAB_06c8bb6a
            10 => {
                slots[0x780 / 8] = 17_195;
                slots[0x788 / 8] = 17_329;
                if ((u_var2 as i32) == 2i32) {
                    u_var6 = (u_var8 & 0x1fu32);
                    b_var11 =
                        (((6u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) != 0u64);
                    pc_var7 = 17_081;
                    if !(b_var11) {
                        pc_var7 = 17_080;
                        11
                    } else {
                        11
                    }
                } else {
                    slots[0x790 / 8] = 17_080;
                    slots[0x798 / 8] = 17_083;
                    if ((u_var2 as i32) == 1i32) {
                        6
                    } else {
                        13
                    }
                }
            }
            11 => {
                slots[0x790 / 8] = pc_var7;
                if b_var11 {
                    slots[0x798 / 8] = 17_082;
                    12
                } else {
                    slots[0x798 / 8] = 17_083;
                    12
                }
            }
            12 => {
                if (u_var6 == 1u32) {
                    9
                } else {
                    if (u_var6 == 2u32) {
                        8
                    } else {
                        13
                    }
                }
            }
            // LAB_06c8bbaa
            13 => {
                slots[0x7a0 / 8] = 17_086;
                14
            }
            14 => {
                b_var3 = (u_var1 as u8);
                if ((u_var2 as i32) == 1i32) {
                    u_var6 = (u_var8 & 0x1fu32);
                    if (u_var6 == 0x1cu32) {
                        slots[0x7a8 / 8] = 17_088;
                        35
                    } else {
                        pc_var7 = 17_087;
                        if (((0x60000000u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64)
                            == 0u64)
                        {
                            pc_var7 = 17_089;
                            34
                        } else {
                            34
                        }
                    }
                } else {
                    if ((u_var2 as i32) == 2i32) {
                        s_var4 = ((u_var8 & 0x1fu32) as i8);
                        if (((6u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            u_var10 = 0u32;
                            slots[0x7a8 / 8] = 17_089;
                            slots[0x7b0 / 8] = 17_479;
                            u_var9 = ((0xc00i64).wrapping_shr((s_var4 as i32) as u32) as u64);
                            slots[0x7b8 / 8] = 17_481;
                            u_var6 = (u_var9 as u32);
                            if ((u_var9 & 1u64) == 0u64) {
                                pc_var7 = 17_362;
                                22
                            } else {
                                slots[0x7c0 / 8] = 17_363;
                                23
                            }
                        } else {
                            slots[0x7a8 / 8] = 17_087;
                            slots[0x7b0 / 8] = 17_480;
                            u_var9 = ((0xc00i64).wrapping_shr((s_var4 as i32) as u32) as u64);
                            slots[0x7b8 / 8] = 17_482;
                            u_var6 = ((u_var9 as u32) & 1u32);
                            if ((u_var9 & 1u64) == 0u64) {
                                pc_var7 = 17_364;
                                22
                            } else {
                                slots[0x7c0 / 8] = 17_363;
                                18
                            }
                        }
                    } else {
                        slots[0x7a8 / 8] = 17_089;
                        slots[0x7b0 / 8] = 17_479;
                        slots[0x7b8 / 8] = 17_481;
                        slots[0x7c0 / 8] = 17_362;
                        slots[0x7c8 / 8] = 17_277;
                        if ((u_var2 as i32) == 1i32) {
                            if ((u_var8 & 0x1fu32) == 0x1cu32) {
                                41
                            } else {
                                15
                            }
                        } else {
                            slots[0x7d0 / 8] = 17_095;
                            slots[0x7d8 / 8] = 17_696;
                            slots[0x7e0 / 8] = 17_597;
                            if ((u_var2 as i32) == 2i32) {
                                b_var5 = ((u_var8 & 0x1fu32) as u8);
                                pc_var7 = 17_202;
                                if (((6u64).wrapping_shr((b_var5 as i32) as u32) & 1u64) != 0u64) {
                                    pc_var7 = 17_204;
                                    17
                                } else {
                                    17
                                }
                            } else {
                                slots[0x7e8 / 8] = 17_202;
                                slots[0x7f0 / 8] = 17_359;
                                slots[0x7f8 / 8] = 17_353;
                                slots[0x800 / 8] = 17_357;
                                slots[0x808 / 8] = 17_107;
                                31
                            }
                        }
                    }
                }
            }
            // LAB_06c8d28d
            15 => {
                if (((0x60000000u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x7d0 / 8] = 17_095;
                    pc_var7 = 17_597;
                    slots[0x7d8 / 8] = 17_696;
                    16
                } else {
                    slots[0x7d0 / 8] = 17_093;
                    pc_var7 = 17_595;
                    slots[0x7d8 / 8] = 17_694;
                    16
                }
            }
            16 => {
                slots[0x7e0 / 8] = pc_var7;
                42
            }
            17 => {
                slots[0x7e8 / 8] = pc_var7;
                if (((0xc00u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    20
                } else {
                    26
                }
            }
            // LAB_06c8d0dd
            18 => {
                slots[0x7c8 / 8] = 17_275;
                slots[0x7d0 / 8] = 17_093;
                slots[0x7d8 / 8] = 17_694;
                slots[0x7e0 / 8] = 17_595;
                if (u_var6 == 0u32) {
                    24
                } else {
                    19
                }
            }
            // LAB_06c8cd51
            19 => {
                slots[0x7e8 / 8] = 17_203;
                20
            }
            // LAB_06c8cd5c
            20 => {
                slots[0x7f0 / 8] = 17_360;
                21
            }
            // LAB_06c8cd6c
            21 => {
                slots[0x7f8 / 8] = 17_355;
                29
            }
            // LAB_06c8cce0
            22 => {
                slots[0x7c0 / 8] = pc_var7;
                u_var10 = (((6i64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) as u32) & 1u32);
                u_var6 = ((0xc00i64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) as u32);
                23
            }
            23 => {
                u_var6 = (u_var6 & 1u32);
                if (u_var10 != 0u32) {
                    18
                } else {
                    slots[0x7c8 / 8] = 17_277;
                    slots[0x7d0 / 8] = 17_095;
                    slots[0x7d8 / 8] = 17_696;
                    slots[0x7e0 / 8] = 17_597;
                    if (u_var6 != 0u32) {
                        19
                    } else {
                        24
                    }
                }
            }
            // LAB_06c8d127
            24 => {
                b_var5 = (((b_var3 as i32) & 0x1fi32) as u8);
                pc_var7 = 17_204;
                if (((6u64).wrapping_shr((b_var5 as i32) as u32) & 1u64) == 0u64) {
                    pc_var7 = 17_202;
                    25
                } else {
                    25
                }
            }
            25 => {
                slots[0x7e8 / 8] = pc_var7;
                26
            }
            // LAB_06c8d14b
            26 => {
                pc_var7 = 17_359;
                if (((0x3e6u64).wrapping_shr((b_var5 as i32) as u32) & 1u64) != 0u64) {
                    pc_var7 = 17_361;
                    27
                } else {
                    27
                }
            }
            27 => {
                slots[0x7f0 / 8] = pc_var7;
                if (((0xc00u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    21
                } else {
                    pc_var7 = 17_354;
                    if (((0x3e6u64).wrapping_shr((((u_var8 & 0x1fu32) as i8) as i32) as u32)
                        & 1u64)
                        == 0u64)
                    {
                        pc_var7 = 17_353;
                        28
                    } else {
                        28
                    }
                }
            }
            28 => {
                slots[0x7f8 / 8] = pc_var7;
                29
            }
            29 => {
                pc_var7 = 17_357;
                if (((0xfe6u64).wrapping_shr((((u_var8 & 0x1fu32) as i8) as i32) as u32) & 1u64)
                    != 0u64)
                {
                    pc_var7 = 17_358;
                    30
                } else {
                    30
                }
            }
            30 => {
                slots[0x800 / 8] = pc_var7;
                if (((0xfe0u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    52
                } else {
                    slots[0x808 / 8] = 17_109;
                    31
                }
            }
            // LAB_06c8bc6c
            31 => {
                slots[0x810 / 8] = 17_762;
                if ((u_var2 as i32) == 2i32) {
                    u_var6 = (u_var8 & 0x1fu32);
                    pc_var7 = 17_783;
                    if (((0xfe6u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) != 0u64) {
                        pc_var7 = 17_784;
                        32
                    } else {
                        32
                    }
                } else {
                    slots[0x818 / 8] = 17_783;
                    33
                }
            }
            32 => {
                slots[0x818 / 8] = pc_var7;
                if (((6u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    54
                } else {
                    if (((0xfe0u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                        55
                    } else {
                        33
                    }
                }
            }
            // LAB_06c8bc90
            33 => {
                slots[0x820 / 8] = 17_305;
                56
            }
            34 => {
                slots[0x7a8 / 8] = pc_var7;
                35
            }
            35 => {
                if (((0x70000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x7b0 / 8] = 17_479;
                    if (u_var6 == 0x1cu32) {
                        slots[0x7b8 / 8] = 17_483;
                        slots[0x7c0 / 8] = 17_362;
                        40
                    } else {
                        36
                    }
                } else {
                    slots[0x7b0 / 8] = 17_480;
                    if (u_var6 != 0x1cu32) {
                        36
                    } else {
                        slots[0x7b8 / 8] = 17_483;
                        slots[0x7c0 / 8] = 17_364;
                        40
                    }
                }
            }
            // LAB_06c8d210
            36 => {
                pc_var7 = 17_482;
                if (((0x60000000u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) == 0u64) {
                    pc_var7 = 17_481;
                    37
                } else {
                    37
                }
            }
            37 => {
                slots[0x7b8 / 8] = pc_var7;
                s_var4 = ((u_var8 & 0x1fu32) as i8);
                pc_var7 = 17_362;
                if (((0x70000000u64).wrapping_shr((s_var4 as i32) as u32) & 1u64) != 0u64) {
                    pc_var7 = 17_364;
                    38
                } else {
                    38
                }
            }
            38 => {
                slots[0x7c0 / 8] = pc_var7;
                if ((u_var8 & 0x1fu32) != 0x1cu32) {
                    pc_var7 = 17_277;
                    if (((0x60000000u64).wrapping_shr((s_var4 as i32) as u32) & 1u64) != 0u64) {
                        pc_var7 = 17_275;
                        39
                    } else {
                        39
                    }
                } else {
                    40
                }
            }
            39 => {
                slots[0x7c8 / 8] = pc_var7;
                15
            }
            40 => {
                slots[0x7c8 / 8] = 17_276;
                41
            }
            // LAB_06c8c706
            41 => {
                slots[0x7d0 / 8] = 17_094;
                slots[0x7d8 / 8] = 17_695;
                slots[0x7e0 / 8] = 17_596;
                42
            }
            // LAB_06c8c727
            42 => {
                u_var6 = (u_var8 & 0x1fu32);
                s_var4 = (u_var6 as i8);
                pc_var7 = 17_202;
                if (((0x70000000u64).wrapping_shr((s_var4 as i32) as u32) & 1u64) != 0u64) {
                    pc_var7 = 17_204;
                    43
                } else {
                    43
                }
            }
            43 => {
                slots[0x7e8 / 8] = pc_var7;
                if (((0xf0000000u64).wrapping_shr((s_var4 as i32) as u32) & 1u64) == 0u64) {
                    slots[0x7f0 / 8] = 17_359;
                    if (u_var6 != 0x1cu32) {
                        44
                    } else {
                        slots[0x7f8 / 8] = 17_356;
                        slots[0x800 / 8] = 17_357;
                        47
                    }
                } else {
                    slots[0x7f0 / 8] = 17_361;
                    if (u_var6 == 0x1cu32) {
                        slots[0x7f8 / 8] = 17_356;
                        46
                    } else {
                        44
                    }
                }
            }
            // LAB_06c8d318
            44 => {
                pc_var7 = 17_353;
                if (((0xe0000000u64).wrapping_shr((s_var4 as i32) as u32) & 1u64) != 0u64) {
                    pc_var7 = 17_354;
                    45
                } else {
                    45
                }
            }
            45 => {
                slots[0x7f8 / 8] = pc_var7;
                if (((0xf0000000u64).wrapping_shr((s_var4 as i32) as u32) & 1u64) == 0u64) {
                    slots[0x800 / 8] = 17_357;
                    47
                } else {
                    46
                }
            }
            46 => {
                slots[0x800 / 8] = 17_358;
                47
            }
            // LAB_06c8c78b
            47 => {
                u_var6 = (u_var8 & 0x1fu32);
                if (((0x9f8f800u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    if (((0x90000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                        slots[0x808 / 8] = 17_109;
                        if (u_var6 == 0x1cu32) {
                            50
                        } else {
                            48
                        }
                    } else {
                        52
                    }
                } else {
                    slots[0x808 / 8] = 17_108;
                    if (u_var6 == 0x1cu32) {
                        50
                    } else {
                        48
                    }
                }
            }
            // LAB_06c8d1d3
            48 => {
                slots[0x810 / 8] = 17_762;
                pc_var7 = 17_784;
                if (((0xf9f00000u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) & 1u64)
                    == 0u64)
                {
                    pc_var7 = 17_783;
                    49
                } else {
                    49
                }
            }
            49 => {
                slots[0x818 / 8] = pc_var7;
                53
            }
            // LAB_06c8c7ae
            50 => {
                pc_var7 = 17_784;
                slots[0x810 / 8] = 17_763;
                if (((0xf9f00000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    pc_var7 = 17_783;
                    51
                } else {
                    51
                }
            }
            51 => {
                slots[0x818 / 8] = pc_var7;
                53
            }
            // LAB_06c8d2c8
            52 => {
                slots[0x808 / 8] = 17_107;
                if ((u_var2 as i32) != 1i32) {
                    31
                } else {
                    if ((u_var8 & 0x1fu32) != 0x1cu32) {
                        48
                    } else {
                        slots[0x810 / 8] = 17_763;
                        slots[0x818 / 8] = 17_784;
                        53
                    }
                }
            }
            53 => {
                if (((0x60000000u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    if (((0x90000000u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        33
                    } else {
                        55
                    }
                } else {
                    54
                }
            }
            // LAB_06c8cb48
            54 => {
                slots[0x820 / 8] = 17_303;
                56
            }
            // LAB_06c8c7f8
            55 => {
                slots[0x820 / 8] = 17_304;
                56
            }
            56 => {
                if ((u_var2 as i32) == 1i32) {
                    u_var6 = (u_var8 & 0x1fu32);
                    if (((0xf0000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        slots[0x828 / 8] = 17_795;
                        if (((0x9f8fc00u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            slots[0x830 / 8] = 17_799;
                            62
                        } else {
                            61
                        }
                    } else {
                        slots[0x828 / 8] = 17_794;
                        if (((0x9f8fc00u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                            61
                        } else {
                            slots[0x830 / 8] = 17_798;
                            62
                        }
                    }
                } else {
                    if ((u_var2 as i32) == 2i32) {
                        u_var6 = (u_var8 & 0x1fu32);
                        if (((0xfe6u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            slots[0x828 / 8] = 17_795;
                            slots[0x830 / 8] = 17_799;
                            58
                        } else {
                            slots[0x828 / 8] = 17_794;
                            slots[0x830 / 8] = 17_798;
                            58
                        }
                    } else {
                        slots[0x828 / 8] = 17_795;
                        slots[0x830 / 8] = 17_799;
                        slots[0x838 / 8] = 17_532;
                        57
                    }
                }
            }
            // LAB_06c8bcd0
            57 => {
                slots[0x840 / 8] = 17_369;
                64
            }
            58 => {
                pc_var7 = 17_532;
                u_var9 = ((0xfe0i64).wrapping_shr(((u_var6 as i8) as i32) as u32) as u64);
                if ((u_var9 & 1u64) != 0u64) {
                    pc_var7 = 17_533;
                    59
                } else {
                    59
                }
            }
            59 => {
                slots[0x838 / 8] = pc_var7;
                if (((6u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    63
                } else {
                    if ((u_var9 & 1u64) == 0u64) {
                        57
                    } else {
                        60
                    }
                }
            }
            // LAB_06c8caf7
            60 => {
                slots[0x840 / 8] = 17_371;
                64
            }
            // LAB_06c8c5fe
            61 => {
                slots[0x830 / 8] = 17_797;
                62
            }
            62 => {
                if (((0x90000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x838 / 8] = 17_532;
                    if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        57
                    } else {
                        63
                    }
                } else {
                    slots[0x838 / 8] = 17_533;
                    if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        60
                    } else {
                        63
                    }
                }
            }
            // LAB_06c8c632
            63 => {
                slots[0x840 / 8] = 17_370;
                64
            }
            64 => {
                if ((u_var2 as i32) == 1i32) {
                    u_var6 = (u_var8 & 0x1fu32);
                    if (u_var6 == 0x1cu32) {
                        slots[0x848 / 8] = 17_091;
                        slots[0x850 / 8] = 17_368;
                        69
                    } else {
                        slots[0x848 / 8] = 17_090;
                        pc_var7 = 17_366;
                        if (((0x60000000u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64)
                            != 0u64)
                        {
                            pc_var7 = 17_367;
                            68
                        } else {
                            68
                        }
                    }
                } else {
                    slots[0x848 / 8] = 17_090;
                    if ((u_var2 as i32) == 2i32) {
                        u_var6 = (u_var8 & 0x1fu32);
                        pc_var7 = 17_366;
                        if (((6u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) != 0u64) {
                            pc_var7 = 17_367;
                            65
                        } else {
                            65
                        }
                    } else {
                        slots[0x850 / 8] = 17_366;
                        slots[0x858 / 8] = 17_268;
                        slots[0x860 / 8] = 17_266;
                        slots[0x868 / 8] = 17_229;
                        slots[0x870 / 8] = 17_253;
                        slots[0x878 / 8] = 17_258;
                        slots[0x880 / 8] = 17_238;
                        67
                    }
                }
            }
            65 => {
                slots[0x850 / 8] = pc_var7;
                if (((0xfe0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x858 / 8] = 17_268;
                    slots[0x860 / 8] = 17_266;
                    66
                } else {
                    slots[0x858 / 8] = 17_267;
                    slots[0x860 / 8] = 17_265;
                    66
                }
            }
            66 => {
                if (((6u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    71
                } else {
                    slots[0x868 / 8] = 17_229;
                    if (((6u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        73
                    } else {
                        slots[0x870 / 8] = 17_253;
                        slots[0x878 / 8] = 17_258;
                        slots[0x880 / 8] = 17_238;
                        if (((0xfe0u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) != 0u64) {
                            72
                        } else {
                            67
                        }
                    }
                }
            }
            // LAB_06c8bd47
            67 => {
                slots[0x888 / 8] = 17_217;
                74
            }
            68 => {
                slots[0x850 / 8] = pc_var7;
                69
            }
            69 => {
                if (((0x90000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x858 / 8] = 17_268;
                    slots[0x860 / 8] = 17_266;
                    70
                } else {
                    slots[0x858 / 8] = 17_267;
                    slots[0x860 / 8] = 17_265;
                    70
                }
            }
            70 => {
                if (((0x60000000u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x868 / 8] = 17_229;
                    if (((0x60000000u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        slots[0x870 / 8] = 17_253;
                        slots[0x878 / 8] = 17_258;
                        slots[0x880 / 8] = 17_238;
                        if (((0x90000000u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64)
                            == 0u64)
                        {
                            67
                        } else {
                            72
                        }
                    } else {
                        73
                    }
                } else {
                    71
                }
            }
            // LAB_06c8cf2d
            71 => {
                slots[0x868 / 8] = 17_228;
                73
            }
            // LAB_06c8c5c0
            72 => {
                slots[0x888 / 8] = 17_219;
                74
            }
            // LAB_06c8cf38
            73 => {
                slots[0x870 / 8] = 17_254;
                slots[0x878 / 8] = 17_257;
                slots[0x880 / 8] = 17_239;
                slots[0x888 / 8] = 17_218;
                74
            }
            // LAB_06c8bd52
            74 => {
                if ((u_var2 as i32) == 1i32) {
                    pc_var7 = 17_232;
                    u_var9 = ((0x90000000i64)
                        .wrapping_shr((((u_var8 & 0x1fu32) as i8) as i32) as u32)
                        as u64);
                    u_var6 = (u_var9 as u32);
                    if ((u_var9 & 1u64) == 0u64) {
                        pc_var7 = 17_233;
                        78
                    } else {
                        78
                    }
                } else {
                    if ((u_var2 as i32) == 2i32) {
                        pc_var7 = 17_232;
                        u_var9 = ((0xfe0i64)
                            .wrapping_shr((((u_var8 & 0x1fu32) as i8) as i32) as u32)
                            as u64);
                        u_var6 = (u_var9 as u32);
                        if ((u_var9 & 1u64) == 0u64) {
                            pc_var7 = 17_233;
                            75
                        } else {
                            75
                        }
                    } else {
                        slots[0x890 / 8] = 17_233;
                        slots[0x898 / 8] = 17_231;
                        77
                    }
                }
            }
            75 => {
                slots[0x890 / 8] = pc_var7;
                if (((6u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    79
                } else {
                    76
                }
            }
            // LAB_06c8c4d5
            76 => {
                slots[0x898 / 8] = 17_231;
                if ((u_var6 & 1u32) != 0u32) {
                    slots[0x8a0 / 8] = 17_210;
                    80
                } else {
                    77
                }
            }
            77 => {
                slots[0x8a0 / 8] = 17_211;
                80
            }
            78 => {
                slots[0x890 / 8] = pc_var7;
                if (((0x60000000u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    76
                } else {
                    79
                }
            }
            // LAB_06c8c485
            79 => {
                slots[0x898 / 8] = 17_230;
                slots[0x8a0 / 8] = 17_209;
                80
            }
            // LAB_06c8bd87
            80 => {
                if ((u_var2 as i32) == 1i32) {
                    if (((0x60000000u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((0x90000000u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64)
                            == 0u64)
                        {
                            81
                        } else {
                            83
                        }
                    } else {
                        82
                    }
                } else {
                    if ((u_var2 as i32) == 2i32) {
                        if (((6u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) != 0u64) {
                            82
                        } else {
                            if (((0xfe0u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) != 0u64)
                            {
                                83
                            } else {
                                81
                            }
                        }
                    } else {
                        81
                    }
                }
            }
            // LAB_06c8bd9b
            81 => {
                slots[0x8a8 / 8] = 17_259;
                84
            }
            // LAB_06c8c420
            82 => {
                slots[0x8a8 / 8] = 17_260;
                84
            }
            // LAB_06c8c43f
            83 => {
                slots[0x8a8 / 8] = 17_261;
                84
            }
            84 => {
                if ((u_var2 as i32) == 1i32) {
                    if (((0x60000000u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((0x90000000u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64)
                            == 0u64)
                        {
                            85
                        } else {
                            87
                        }
                    } else {
                        86
                    }
                } else {
                    if ((u_var2 as i32) == 2i32) {
                        if (((6u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) != 0u64) {
                            86
                        } else {
                            if (((0xfe0u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) != 0u64)
                            {
                                87
                            } else {
                                85
                            }
                        }
                    } else {
                        85
                    }
                }
            }
            // LAB_06c8bdba
            85 => {
                slots[0x8b0 / 8] = 17_240;
                88
            }
            // LAB_06c8c3e0
            86 => {
                slots[0x8b0 / 8] = 17_241;
                88
            }
            // LAB_06c8c3ff
            87 => {
                slots[0x8b0 / 8] = 17_242;
                88
            }
            88 => {
                if ((u_var2 as i32) == 1i32) {
                    if (((0x60000000u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((0x90000000u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64)
                            == 0u64)
                        {
                            89
                        } else {
                            113
                        }
                    } else {
                        114
                    }
                } else {
                    if ((u_var2 as i32) == 2i32) {
                        if (((6u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) != 0u64) {
                            114
                        } else {
                            if (((0xfe0u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) != 0u64)
                            {
                                113
                            } else {
                                89
                            }
                        }
                    } else {
                        89
                    }
                }
            }
            // LAB_06c8bdd9
            89 => {
                slots[0x8b8 / 8] = 17_220;
                90
            }
            // LAB_06c8bde4
            90 => {
                if ((u_var2 as i32) != 1i32) {
                    115
                } else {
                    91
                }
            }
            // LAB_06c8c261
            91 => {
                if (((0x60000000u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    117
                } else {
                    if (((0x90000000u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        116
                    } else {
                        92
                    }
                }
            }
            // LAB_06c8bdf8
            92 => {
                slots[0x8c0 / 8] = 17_269;
                93
            }
            // LAB_06c8be03
            93 => {
                if ((u_var2 as i32) != 1i32) {
                    118
                } else {
                    94
                }
            }
            // LAB_06c8c28a
            94 => {
                if (((0x60000000u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    120
                } else {
                    if (((0x90000000u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        119
                    } else {
                        95
                    }
                }
            }
            // LAB_06c8be17
            95 => {
                slots[0x8c8 / 8] = 17_246;
                96
            }
            // LAB_06c8be22
            96 => {
                if ((u_var2 as i32) != 1i32) {
                    121
                } else {
                    97
                }
            }
            // LAB_06c8c2b3
            97 => {
                if (((0x60000000u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    123
                } else {
                    if (((0x90000000u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        122
                    } else {
                        98
                    }
                }
            }
            // LAB_06c8be36
            98 => {
                slots[0x8d0 / 8] = 17_262;
                99
            }
            // LAB_06c8be41
            99 => {
                if ((u_var2 as i32) != 1i32) {
                    124
                } else {
                    100
                }
            }
            // LAB_06c8c2dc
            100 => {
                if (((0x60000000u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    126
                } else {
                    if (((0x90000000u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        125
                    } else {
                        101
                    }
                }
            }
            // LAB_06c8be55
            101 => {
                slots[0x8d8 / 8] = 17_223;
                102
            }
            // LAB_06c8be60
            102 => {
                if ((u_var2 as i32) != 1i32) {
                    127
                } else {
                    103
                }
            }
            // LAB_06c8c305
            103 => {
                pc_var7 = 17_236;
                u_var9 = ((0x90000000i64).wrapping_shr((((u_var8 & 0x1fu32) as i8) as i32) as u32)
                    as u64);
                u_var6 = (u_var9 as u32);
                if ((u_var9 & 1u64) == 0u64) {
                    pc_var7 = 17_237;
                    104
                } else {
                    104
                }
            }
            104 => {
                slots[0x8e0 / 8] = pc_var7;
                if (((0x60000000u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    129
                } else {
                    105
                }
            }
            // LAB_06c8c8e9
            105 => {
                slots[0x8e8 / 8] = 17_235;
                if ((u_var6 & 1u32) == 0u32) {
                    106
                } else {
                    slots[0x8f0 / 8] = 17_213;
                    107
                }
            }
            // LAB_06c8be8a
            106 => {
                slots[0x8f0 / 8] = 17_214;
                107
            }
            107 => {
                if ((u_var2 as i32) != 1i32) {
                    130
                } else {
                    108
                }
            }
            // LAB_06c8c35e
            108 => {
                if (((0x60000000u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    132
                } else {
                    if (((0x90000000u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        131
                    } else {
                        109
                    }
                }
            }
            // LAB_06c8bea9
            109 => {
                slots[0x8f8 / 8] = 17_243;
                110
            }
            // LAB_06c8beb4
            110 => {
                if ((u_var2 as i32) != 1i32) {
                    133
                } else {
                    111
                }
            }
            // LAB_06c8c387
            111 => {
                if (((0x60000000u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    134
                } else {
                    if (((0x90000000u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        135
                    } else {
                        112
                    }
                }
            }
            // LAB_06c8bec8
            112 => {
                slots[0x900 / 8] = 17_272;
                136
            }
            // LAB_06c8c3bf
            113 => {
                slots[0x8b8 / 8] = 17_222;
                90
            }
            // LAB_06c8c24c
            114 => {
                slots[0x8b8 / 8] = 17_221;
                if ((u_var2 as i32) == 1i32) {
                    91
                } else {
                    115
                }
            }
            // LAB_06c8bdee
            115 => {
                if ((u_var2 as i32) != 2i32) {
                    92
                } else {
                    if (((6u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((0xfe0u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            92
                        } else {
                            116
                        }
                    } else {
                        117
                    }
                }
            }
            // LAB_06c8c87f
            116 => {
                slots[0x8c0 / 8] = 17_271;
                93
            }
            // LAB_06c8c275
            117 => {
                slots[0x8c0 / 8] = 17_270;
                if ((u_var2 as i32) == 1i32) {
                    94
                } else {
                    118
                }
            }
            // LAB_06c8be0d
            118 => {
                if ((u_var2 as i32) != 2i32) {
                    95
                } else {
                    if (((6u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((0xfe0u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            95
                        } else {
                            119
                        }
                    } else {
                        120
                    }
                }
            }
            // LAB_06c8c85f
            119 => {
                slots[0x8c8 / 8] = 17_248;
                96
            }
            // LAB_06c8c29e
            120 => {
                slots[0x8c8 / 8] = 17_247;
                if ((u_var2 as i32) == 1i32) {
                    97
                } else {
                    121
                }
            }
            // LAB_06c8be2c
            121 => {
                if ((u_var2 as i32) != 2i32) {
                    98
                } else {
                    if (((6u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((0xfe0u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            98
                        } else {
                            122
                        }
                    } else {
                        123
                    }
                }
            }
            // LAB_06c8c83f
            122 => {
                slots[0x8d0 / 8] = 17_264;
                99
            }
            // LAB_06c8c2c7
            123 => {
                slots[0x8d0 / 8] = 17_263;
                if ((u_var2 as i32) == 1i32) {
                    100
                } else {
                    124
                }
            }
            // LAB_06c8be4b
            124 => {
                if ((u_var2 as i32) != 2i32) {
                    101
                } else {
                    if (((6u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((0xfe0u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            101
                        } else {
                            125
                        }
                    } else {
                        126
                    }
                }
            }
            // LAB_06c8c81f
            125 => {
                slots[0x8d8 / 8] = 17_225;
                102
            }
            // LAB_06c8c2f0
            126 => {
                slots[0x8d8 / 8] = 17_224;
                if ((u_var2 as i32) == 1i32) {
                    103
                } else {
                    127
                }
            }
            // LAB_06c8be6a
            127 => {
                if ((u_var2 as i32) != 2i32) {
                    slots[0x8e0 / 8] = 17_237;
                    slots[0x8e8 / 8] = 17_235;
                    106
                } else {
                    pc_var7 = 17_236;
                    u_var9 = ((0xfe0i64).wrapping_shr((((u_var8 & 0x1fu32) as i8) as i32) as u32)
                        as u64);
                    u_var6 = (u_var9 as u32);
                    if ((u_var9 & 1u64) == 0u64) {
                        pc_var7 = 17_237;
                        128
                    } else {
                        128
                    }
                }
            }
            128 => {
                slots[0x8e0 / 8] = pc_var7;
                if (((6u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    105
                } else {
                    129
                }
            }
            // LAB_06c8c33e
            129 => {
                slots[0x8e8 / 8] = 17_234;
                slots[0x8f0 / 8] = 17_212;
                if ((u_var2 as i32) == 1i32) {
                    108
                } else {
                    130
                }
            }
            // LAB_06c8be9f
            130 => {
                if ((u_var2 as i32) != 2i32) {
                    109
                } else {
                    if (((6u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((0xfe0u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            109
                        } else {
                            131
                        }
                    } else {
                        132
                    }
                }
            }
            // LAB_06c8c89f
            131 => {
                slots[0x8f8 / 8] = 17_245;
                110
            }
            // LAB_06c8c372
            132 => {
                slots[0x8f8 / 8] = 17_244;
                if ((u_var2 as i32) == 1i32) {
                    111
                } else {
                    133
                }
            }
            // LAB_06c8bebe
            133 => {
                if ((u_var2 as i32) != 2i32) {
                    112
                } else {
                    if (((6u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((0xfe0u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            112
                        } else {
                            135
                        }
                    } else {
                        134
                    }
                }
            }
            // LAB_06c8c39b
            134 => {
                slots[0x900 / 8] = 17_273;
                136
            }
            // LAB_06c8c91f
            135 => {
                slots[0x900 / 8] = 17_274;
                136
            }
            136 => {
                if ((u_var2 as i32) == 1i32) {
                    u_var6 = (u_var8 & 0x1fu32);
                    if (u_var6 != 0x1cu32) {
                        if (((0x60000000u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64)
                            != 0u64)
                        {
                            138
                        } else {
                            if (u_var6 == 0x1fu32) {
                                139
                            } else {
                                137
                            }
                        }
                    } else {
                        slots[0x908 / 8] = 17_252;
                        143
                    }
                } else {
                    if ((u_var2 as i32) == 2i32) {
                        if (((6u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            if (((0xfe0u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) == 0u64)
                            {
                                137
                            } else {
                                139
                            }
                        } else {
                            138
                        }
                    } else {
                        137
                    }
                }
            }
            // LAB_06c8bee7
            137 => {
                slots[0x908 / 8] = 17_249;
                140
            }
            // LAB_06c8c224
            138 => {
                slots[0x908 / 8] = 17_250;
                140
            }
            // LAB_06c8c182
            139 => {
                slots[0x908 / 8] = 17_251;
                140
            }
            140 => {
                if ((u_var2 as i32) == 1i32) {
                    if (((0x60000000u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        143
                    } else {
                        u_var6 = (u_var8 & 0x1fu32);
                        slots[0x910 / 8] = 17_256;
                        slots[0x918 / 8] = 17_216;
                        144
                    }
                } else {
                    if ((u_var2 as i32) == 2i32) {
                        pc_var7 = 17_256;
                        b_var11 = (((6u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32)
                            & 1u64)
                            == 0u64);
                        if b_var11 {
                            pc_var7 = 17_255;
                            141
                        } else {
                            141
                        }
                    } else {
                        slots[0x910 / 8] = 17_255;
                        slots[0x918 / 8] = 17_215;
                        slots[0x920 / 8] = 17_227;
                        slots[0x928 / 8] = 17_208;
                        142
                    }
                }
            }
            141 => {
                slots[0x910 / 8] = pc_var7;
                if b_var11 {
                    slots[0x918 / 8] = 17_215;
                    slots[0x920 / 8] = 17_227;
                    slots[0x928 / 8] = 17_208;
                    142
                } else {
                    slots[0x918 / 8] = 17_216;
                    slots[0x920 / 8] = 17_226;
                    slots[0x928 / 8] = 17_207;
                    142
                }
            }
            142 => {
                slots[0x930 / 8] = 17_078;
                if ((u_var2 as i32) != 2i32) {
                    if ((u_var2 as i32) == 1i32) {
                        146
                    } else {
                        151
                    }
                } else {
                    u_var6 = (u_var8 & 0x1fu32);
                    if (((0x3e0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        if (((0xc00u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            u_var9 = ((6i64).wrapping_shr((u_var6) as u32) as u64);
                            150
                        } else {
                            149
                        }
                    } else {
                        slots[0x938 / 8] = 17_097;
                        153
                    }
                }
            }
            // LAB_06c8c1ab
            143 => {
                slots[0x910 / 8] = 17_255;
                slots[0x918 / 8] = 17_215;
                u_var6 = (((u_var1 as i32) & 0x1fi32) as u32);
                if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x920 / 8] = 17_227;
                    slots[0x928 / 8] = 17_208;
                    if (((0x700000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        145
                    } else {
                        147
                    }
                } else {
                    144
                }
            }
            // LAB_06c8c0d9
            144 => {
                slots[0x920 / 8] = 17_226;
                slots[0x928 / 8] = 17_207;
                if (((0x700000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    147
                } else {
                    145
                }
            }
            // LAB_06c8c1f5
            145 => {
                slots[0x930 / 8] = 17_078;
                146
            }
            // LAB_06c8c200
            146 => {
                u_var6 = (u_var8 & 0x1fu32);
                148
            }
            // LAB_06c8c0fe
            147 => {
                slots[0x930 / 8] = 17_079;
                148
            }
            148 => {
                if (((0x90000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    u_var9 = ((0x60000000i64).wrapping_shr((u_var6) as u32) as u64);
                    150
                } else {
                    149
                }
            }
            // LAB_06c8c04f
            149 => {
                slots[0x938 / 8] = 17_098;
                152
            }
            // joined_r0x06c8c121
            150 => {
                if ((u_var9 & 1u64) == 0u64) {
                    151
                } else {
                    slots[0x938 / 8] = 17_096;
                    152
                }
            }
            // LAB_06c8c93a
            151 => {
                slots[0x938 / 8] = 17_099;
                152
            }
            152 => {
                if ((u_var2 as i32) == 1i32) {
                    u_var9 = ((0x60000000i64).wrapping_shr((u_var8 & 0x1fu32) as u32) as u64);
                    154
                } else {
                    if ((u_var2 as i32) != 2i32) {
                        slots[0x940 / 8] = 17_716;
                        slots[0x948 / 8] = 17_170;
                        return;
                    } else {
                        153
                    }
                }
            }
            153 => {
                u_var9 = ((6i64).wrapping_shr((u_var8 & 0x1fu32) as u32) as u64);
                154
            }
            // joined_r0x06c8c148
            154 => {
                if ((u_var9 & 1u64) == 0u64) {
                    slots[0x940 / 8] = 17_716;
                    slots[0x948 / 8] = 17_170;
                    return;
                } else {
                    slots[0x940 / 8] = 17_715;
                    slots[0x948 / 8] = 17_169;
                    return;
                }
            }
            _ => unreachable!(),
        };
    }
}
