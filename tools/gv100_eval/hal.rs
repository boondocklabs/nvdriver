// SPDX-License-Identifier: MIT
//! Original GV100 hal selector branches, with symbolic RM function IDs.
//! The match states preserve joins in the source-derived C control flow.

#![allow(unused_assignments, unused_parens, unused_variables)]

use super::{Input, Slots};

pub(crate) fn _nv005978rm(slots: &mut Slots, input: Input) {
    let mut b_var5: u8 = 0;
    let mut pc_var8: u32 = 0;
    let mut s_var6: i8 = 0;
    let mut u_var1: u16 = 0;
    let mut u_var2: u16 = 0;
    let mut u_var3: u16 = 0;
    let mut u_var4: u16 = 0;
    let mut u_var7: u32 = 0;
    let mut u_var9: u32 = 0;
    let mut u_var10: u64 = 0;
    let mut block = 0;
    loop {
        block = match block {
            0 => {
                u_var1 = input.rm;
                u_var2 = input.chip;
                u_var3 = ((u_var1 as i32).wrapping_shr((5i32) as u32) as u16);
                if (((u_var3 as i32) == 0i32) && (((u_var1 as i32) & 0x1fi32) == 2i32)) {
                    slots[0x0a0 / 8] = 30_235;
                    pc_var8 = 31_042;
                    slots[0x0a8 / 8] = 30_274;
                    slots[0x0b0 / 8] = 31_221;
                    slots[0x0b8 / 8] = 31_218;
                    slots[0x0c0 / 8] = 31_210;
                    slots[0x0c8 / 8] = 31_214;
                    slots[0x0d0 / 8] = 31_211;
                    slots[0x0d8 / 8] = 31_039;
                    slots[0x0e0 / 8] = 31_037;
                    slots[0x0e8 / 8] = 31_044;
                    1
                } else {
                    slots[0x0a0 / 8] = 30_234;
                    pc_var8 = 31_041;
                    slots[0x0a8 / 8] = 30_275;
                    slots[0x0b0 / 8] = 31_220;
                    slots[0x0b8 / 8] = 31_217;
                    slots[0x0c0 / 8] = 31_209;
                    slots[0x0c8 / 8] = 31_213;
                    slots[0x0d0 / 8] = 31_212;
                    slots[0x0d8 / 8] = 31_038;
                    slots[0x0e0 / 8] = 31_036;
                    slots[0x0e8 / 8] = 31_043;
                    1
                }
            }
            1 => {
                u_var4 = ((u_var2 as i32).wrapping_shr((5i32) as u32) as u16);
                slots[0x0f0 / 8] = pc_var8;
                u_var9 = (u_var2 as u32);
                b_var5 = (u_var1 as u8);
                if ((u_var4 as i32) == 1i32) {
                    if (((0xf9f8fc00u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        if ((u_var3 as i32) == 0i32) {
                            3
                        } else {
                            2
                        }
                    } else {
                        16
                    }
                } else {
                    if (((u_var4 as i32) != 2i32)
                        || (((0xfe6u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) == 0u64))
                    {
                        16
                    } else {
                        if ((u_var3 as i32) != 0i32) {
                            2
                        } else {
                            3
                        }
                    }
                }
            }
            // LAB_06d63880
            2 => {
                slots[0x0f8 / 8] = 30_230;
                17
            }
            // LAB_06d62afe
            3 => {
                if (((u_var1 as i32) & 0x1fi32) != 0i32) {
                    if (((u_var1 as i32) & 0x1fi32) != 2i32) {
                        2
                    } else {
                        slots[0x0f8 / 8] = 30_231;
                        slots[0x100 / 8] = 30_857;
                        18
                    }
                } else {
                    slots[0x0f8 / 8] = 30_232;
                    4
                }
            }
            // LAB_06d62b17
            4 => {
                slots[0x100 / 8] = 30_856;
                if (((u_var1 as i32) & 0x1fi32) == 0i32) {
                    11
                } else {
                    u_var10 = ((4i64)
                        .wrapping_shr(((((u_var1 as i32) & 0x1fi32) as i8) as i32) as u32)
                        as u64);
                    u_var7 = (u_var10 as u32);
                    if ((u_var10 & 1u64) == 0u64) {
                        slots[0x108 / 8] = 30_639;
                        9
                    } else {
                        5
                    }
                }
            }
            // LAB_06d629d8
            5 => {
                if (((u_var4 as i32) != 2i32) || ((u_var9 & 0x1fu32) != 10u32)) {
                    slots[0x108 / 8] = 30_641;
                    if ((u_var7 & 1u32) != 0u32) {
                        if ((u_var4 as i32) == 2i32) {
                            7
                        } else {
                            6
                        }
                    } else {
                        9
                    }
                } else {
                    slots[0x108 / 8] = 30_640;
                    if ((u_var7 & 1u32) == 0u32) {
                        9
                    } else {
                        7
                    }
                }
            }
            // LAB_06d62a00
            6 => {
                slots[0x110 / 8] = 30_699;
                8
            }
            // LAB_06d63f15
            7 => {
                if ((u_var9 & 0x1fu32) != 10u32) {
                    6
                } else {
                    slots[0x110 / 8] = 30_698;
                    8
                }
            }
            // LAB_06d62a0b
            8 => {
                slots[0x118 / 8] = 30_821;
                u_var10 = ((2i64).wrapping_shr(((b_var5 as i32) & 0x1fi32) as u32) as u64);
                if (u_var10 == 0u64) {
                    12
                } else {
                    10
                }
            }
            // LAB_06d62e09
            9 => {
                slots[0x110 / 8] = 30_697;
                slots[0x118 / 8] = 30_820;
                if ((2u64).wrapping_shr(((b_var5 as i32) & 0x1fi32) as u32) == 0u64) {
                    12
                } else {
                    u_var10 = 0u64;
                    10
                }
            }
            10 => {
                slots[0x120 / 8] = 30_694;
                13
            }
            // LAB_06d62b2f
            11 => {
                slots[0x108 / 8] = 30_642;
                slots[0x110 / 8] = 30_700;
                slots[0x118 / 8] = 30_822;
                12
            }
            // LAB_06d62b50
            12 => {
                slots[0x120 / 8] = 30_695;
                u_var10 = ((4u64).wrapping_shr(((b_var5 as i32) & 0x1fi32) as u32) & 1u64);
                13
            }
            13 => {
                if (u_var10 == 0u64) {
                    slots[0x128 / 8] = 30_197;
                    19
                } else {
                    if ((u_var4 as i32) == 1i32) {
                        if ((u_var9 & 0x1fu32) == 0x1fu32) {
                            slots[0x128 / 8] = 30_193;
                            15
                        } else {
                            if (((0x8080000u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64)
                                == 0u64)
                            {
                                14
                            } else {
                                slots[0x128 / 8] = 30_196;
                                15
                            }
                        }
                    } else {
                        if (((u_var4 as i32) == 2i32)
                            && (((0xc00u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64)
                                != 0u64))
                        {
                            slots[0x128 / 8] = 30_194;
                            15
                        } else {
                            14
                        }
                    }
                }
            }
            // LAB_06d62b8d
            14 => {
                slots[0x128 / 8] = 30_195;
                15
            }
            15 => {
                slots[0x130 / 8] = 30_191;
                pc_var8 = 30_597;
                slots[0x138 / 8] = 30_293;
                slots[0x140 / 8] = 30_846;
                slots[0x148 / 8] = 30_182;
                slots[0x150 / 8] = 30_268;
                slots[0x158 / 8] = 30_560;
                slots[0x160 / 8] = 31_139;
                20
            }
            // LAB_06d62473
            16 => {
                slots[0x0f8 / 8] = 30_229;
                17
            }
            // LAB_06d6247e
            17 => {
                if ((u_var3 as i32) == 0i32) {
                    if (((u_var1 as i32) & 0x1fi32) != 2i32) {
                        4
                    } else {
                        slots[0x100 / 8] = 30_857;
                        if (((u_var1 as i32) & 0x1fi32) != 0i32) {
                            18
                        } else {
                            11
                        }
                    }
                } else {
                    slots[0x100 / 8] = 30_856;
                    slots[0x108 / 8] = 30_639;
                    slots[0x110 / 8] = 30_697;
                    slots[0x118 / 8] = 30_820;
                    slots[0x120 / 8] = 30_695;
                    slots[0x128 / 8] = 30_197;
                    19
                }
            }
            // LAB_06d629cb
            18 => {
                u_var7 = ((4i64).wrapping_shr(((b_var5 as i32) & 0x1fi32) as u32) as u32);
                5
            }
            // LAB_06d624c9
            19 => {
                slots[0x130 / 8] = 30_192;
                pc_var8 = 30_598;
                slots[0x138 / 8] = 30_294;
                slots[0x140 / 8] = 30_845;
                slots[0x148 / 8] = 30_183;
                slots[0x150 / 8] = 30_267;
                slots[0x158 / 8] = 30_559;
                slots[0x160 / 8] = 31_138;
                20
            }
            20 => {
                slots[0x168 / 8] = pc_var8;
                if ((u_var4 as i32) == 0i32) {
                    if (((0xff000000u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        slots[0x170 / 8] = 31_108;
                        slots[0x178 / 8] = 31_269;
                        if ((u_var3 as i32) != 0i32) {
                            95
                        } else {
                            if (((u_var1 as i32) & 0x1fi32) != 0i32) {
                                97
                            } else {
                                98
                            }
                        }
                    } else {
                        slots[0x170 / 8] = 31_109;
                        slots[0x178 / 8] = 31_270;
                        if ((u_var3 as i32) != 0i32) {
                            95
                        } else {
                            102
                        }
                    }
                } else {
                    if ((u_var4 as i32) == 1i32) {
                        if (((15u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            slots[0x170 / 8] = 31_109;
                            slots[0x178 / 8] = 31_270;
                            if ((u_var3 as i32) == 0i32) {
                                102
                            } else {
                                22
                            }
                        } else {
                            slots[0x170 / 8] = 31_108;
                            slots[0x178 / 8] = 31_269;
                            if ((u_var3 as i32) == 0i32) {
                                21
                            } else {
                                slots[0x180 / 8] = 31_191;
                                24
                            }
                        }
                    } else {
                        slots[0x170 / 8] = 31_109;
                        slots[0x178 / 8] = 31_270;
                        if ((u_var3 as i32) == 0i32) {
                            21
                        } else {
                            22
                        }
                    }
                }
            }
            // LAB_06d62dc7
            21 => {
                if (((u_var1 as i32) & 0x1fi32) == 0i32) {
                    98
                } else {
                    103
                }
            }
            // LAB_06d62c27
            22 => {
                slots[0x180 / 8] = 31_191;
                if ((u_var3 as i32) == 0i32) {
                    23
                } else {
                    if ((u_var4 as i32) == 0i32) {
                        96
                    } else {
                        24
                    }
                }
            }
            // LAB_06d62911
            23 => {
                if (((u_var1 as i32) & 0x1fi32) == 0i32) {
                    99
                } else {
                    if (((u_var4 as i32) != 0i32) || {
                        pc_var8 = 30_689;
                        (((0x1f000000u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) == 0u64)
                    }) {
                        104
                    } else {
                        105
                    }
                }
            }
            24 => {
                slots[0x188 / 8] = 30_690;
                25
            }
            // LAB_06d62c64
            25 => {
                slots[0x190 / 8] = 31_193;
                slots[0x198 / 8] = 31_145;
                slots[0x1a0 / 8] = 30_987;
                26
            }
            // LAB_06d62c85
            26 => {
                slots[0x1a8 / 8] = 31_233;
                slots[0x1b0 / 8] = 30_900;
                if ((u_var4 as i32) == 0i32) {
                    if (((0xff000000u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        slots[0x1b8 / 8] = 31_168;
                        if ((u_var3 as i32) == 0i32) {
                            29
                        } else {
                            40
                        }
                    } else {
                        slots[0x1b8 / 8] = 31_167;
                        if ((u_var3 as i32) == 0i32) {
                            if (((u_var1 as i32) & 0x1fi32) == 0i32) {
                                109
                            } else {
                                40
                            }
                        } else {
                            39
                        }
                    }
                } else {
                    if ((u_var4 as i32) == 1i32) {
                        if (((0x3efu64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            slots[0x1b8 / 8] = 31_168;
                            if ((u_var3 as i32) == 0i32) {
                                29
                            } else {
                                27
                            }
                        } else {
                            slots[0x1b8 / 8] = 31_167;
                            if ((u_var3 as i32) != 0i32) {
                                39
                            } else {
                                if (((u_var1 as i32) & 0x1fi32) == 0i32) {
                                    109
                                } else {
                                    27
                                }
                            }
                        }
                    } else {
                        slots[0x1b8 / 8] = 31_168;
                        if ((u_var3 as i32) != 0i32) {
                            slots[0x1c0 / 8] = 30_480;
                            43
                        } else {
                            29
                        }
                    }
                }
            }
            // LAB_06d63d4a
            27 => {
                if (((0x3efu64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    41
                } else {
                    28
                }
            }
            // LAB_06d62ce2
            28 => {
                pc_var8 = 30_480;
                42
            }
            // LAB_06d63cd0
            29 => {
                if (((u_var1 as i32) & 0x1fi32) == 0i32) {
                    109
                } else {
                    if ((u_var4 as i32) == 0i32) {
                        40
                    } else {
                        if ((u_var4 as i32) == 1i32) {
                            27
                        } else {
                            slots[0x1c0 / 8] = 30_480;
                            30
                        }
                    }
                }
            }
            // LAB_06d62cf9
            30 => {
                if (((u_var1 as i32) & 0x1fi32) == 0i32) {
                    slots[0x1c8 / 8] = 30_984;
                    slots[0x1d0 / 8] = 31_229;
                    slots[0x1d8 / 8] = 30_897;
                    31
                } else {
                    slots[0x1c8 / 8] = 30_985;
                    slots[0x1d0 / 8] = 31_230;
                    slots[0x1d8 / 8] = 30_898;
                    if (((u_var1 as i32) & 0x1fi32) != 2i32) {
                        31
                    } else {
                        slots[0x1e0 / 8] = 30_983;
                        slots[0x1e8 / 8] = 31_071;
                        32
                    }
                }
            }
            // LAB_06d64544
            31 => {
                slots[0x1e0 / 8] = 30_982;
                110
            }
            // LAB_06d62d4b
            32 => {
                u_var7 = (((4i64).wrapping_shr(((b_var5 as i32) & 0x1fi32) as u32) as u32) & 1u32);
                if (((u_var4 as i32) == 2i32) && ((u_var9 & 0x1fu32) == 10u32)) {
                    slots[0x1f0 / 8] = 31_048;
                    33
                } else {
                    slots[0x1f0 / 8] = 31_049;
                    33
                }
            }
            // LAB_06d62d6f
            33 => {
                if (u_var7 == 0u32) {
                    if (((u_var4 as i32) == 2i32) && ((u_var9 & 0x1fu32) == 10u32)) {
                        slots[0x1f8 / 8] = 31_052;
                        34
                    } else {
                        slots[0x1f8 / 8] = 31_054;
                        34
                    }
                } else {
                    if (((u_var4 as i32) != 2i32) || ((u_var9 & 0x1fu32) != 10u32)) {
                        slots[0x1f8 / 8] = 31_053;
                        36
                    } else {
                        slots[0x1f8 / 8] = 31_052;
                        slots[0x200 / 8] = 30_428;
                        37
                    }
                }
            }
            34 => {
                if (((u_var1 as i32) & 0x1fi32) != 0i32) {
                    36
                } else {
                    pc_var8 = 30_427;
                    35
                }
            }
            // LAB_06d62666
            35 => {
                slots[0x200 / 8] = pc_var8;
                116
            }
            // LAB_06d6265f
            36 => {
                pc_var8 = 30_428;
                35
            }
            // LAB_06d63c10
            37 => {
                if (((0xfe6u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    46
                } else {
                    38
                }
            }
            // LAB_06d63428
            38 => {
                slots[0x208 / 8] = 31_264;
                if (((0xfe6u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    47
                } else {
                    slots[0x210 / 8] = 31_094;
                    slots[0x218 / 8] = 31_092;
                    slots[0x220 / 8] = 31_102;
                    slots[0x228 / 8] = 31_268;
                    slots[0x230 / 8] = 31_266;
                    48
                }
            }
            // LAB_06d63373
            39 => {
                slots[0x1c0 / 8] = 30_479;
                43
            }
            // LAB_06d62ccd
            40 => {
                if (((0xff000000u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    28
                } else {
                    41
                }
            }
            // LAB_06d63d5f
            41 => {
                pc_var8 = 30_479;
                42
            }
            // LAB_06d62ce9
            42 => {
                slots[0x1c0 / 8] = pc_var8;
                if ((u_var3 as i32) == 0i32) {
                    30
                } else {
                    43
                }
            }
            // LAB_06d6337e
            43 => {
                slots[0x1c8 / 8] = 30_985;
                slots[0x1d0 / 8] = 31_230;
                slots[0x1d8 / 8] = 30_898;
                slots[0x1e0 / 8] = 30_982;
                slots[0x1e8 / 8] = 31_070;
                if ((u_var4 as i32) != 2i32) {
                    111
                } else {
                    44
                }
            }
            // LAB_06d633bf
            44 => {
                u_var10 =
                    ((0x400i64).wrapping_shr((((u_var9 & 0x1fu32) as i8) as i32) as u32) as u64);
                pc_var8 = 31_048;
                if ((u_var10 & 1u64) == 0u64) {
                    pc_var8 = 31_050;
                    45
                } else {
                    45
                }
            }
            45 => {
                slots[0x1f0 / 8] = pc_var8;
                if ((u_var3 as i32) == 0i32) {
                    113
                } else {
                    if ((u_var10 & 1u64) == 0u64) {
                        112
                    } else {
                        slots[0x1f8 / 8] = 31_052;
                        slots[0x200 / 8] = 30_428;
                        if (((0xfe6u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            38
                        } else {
                            46
                        }
                    }
                }
            }
            // LAB_06d63c26
            46 => {
                slots[0x208 / 8] = 31_263;
                47
            }
            // LAB_06d63c31
            47 => {
                slots[0x210 / 8] = 31_093;
                slots[0x218 / 8] = 31_091;
                slots[0x220 / 8] = 31_101;
                slots[0x228 / 8] = 31_267;
                slots[0x230 / 8] = 31_265;
                48
            }
            48 => {
                if (((6u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    if (((0xfe0u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        118
                    } else {
                        50
                    }
                } else {
                    49
                }
            }
            // LAB_06d6348f
            49 => {
                slots[0x238 / 8] = 31_111;
                51
            }
            // LAB_06d626c3
            50 => {
                slots[0x238 / 8] = 31_110;
                51
            }
            51 => {
                if ((u_var4 as i32) != 1i32) {
                    119
                } else {
                    52
                }
            }
            // LAB_06d62f00
            52 => {
                if (((0x60000000u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x240 / 8] = 30_224;
                    slots[0x248 / 8] = 31_090;
                    slots[0x250 / 8] = 31_262;
                    120
                } else {
                    slots[0x240 / 8] = 30_225;
                    slots[0x248 / 8] = 31_089;
                    slots[0x250 / 8] = 31_261;
                    slots[0x258 / 8] = 31_113;
                    slots[0x260 / 8] = 31_271;
                    53
                }
            }
            // LAB_06d62f4c
            53 => {
                if (((0x60000000u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x268 / 8] = 30_677;
                    if (((0x90000000u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        123
                    } else {
                        54
                    }
                } else {
                    slots[0x268 / 8] = 30_676;
                    55
                }
            }
            // LAB_06d62742
            54 => {
                slots[0x270 / 8] = 30_601;
                124
            }
            // LAB_06d62f6c
            55 => {
                slots[0x270 / 8] = 30_599;
                if ((u_var3 as i32) != 0i32) {
                    125
                } else {
                    56
                }
            }
            // LAB_06d62756
            56 => {
                if (((u_var1 as i32) & 0x1fi32) == 2i32) {
                    slots[0x278 / 8] = 31_239;
                    if (((u_var1 as i32) & 0x1fi32) == 0i32) {
                        57
                    } else {
                        if (((u_var4 as i32) == 1i32) && ((u_var9 & 0x1fu32) == 0x1fu32)) {
                            slots[0x280 / 8] = 30_398;
                            59
                        } else {
                            slots[0x280 / 8] = 30_397;
                            if ((u_var4 as i32) == 0i32) {
                                if (((0xff000000u64).wrapping_shr((u_var9 & 0x1fu32) as u32)
                                    & 1u64)
                                    != 0u64)
                                {
                                    60
                                } else {
                                    58
                                }
                            } else {
                                if ((u_var4 as i32) == 1i32) {
                                    59
                                } else {
                                    58
                                }
                            }
                        }
                    }
                } else {
                    slots[0x278 / 8] = 31_240;
                    if (((u_var1 as i32) & 0x1fi32) != 0i32) {
                        126
                    } else {
                        57
                    }
                }
            }
            // LAB_06d62781
            57 => {
                slots[0x280 / 8] = 30_399;
                pc_var8 = 31_026;
                slots[0x288 / 8] = 30_457;
                slots[0x290 / 8] = 30_708;
                slots[0x298 / 8] = 30_483;
                62
            }
            // LAB_06d63943
            58 => {
                slots[0x288 / 8] = 30_459;
                61
            }
            // LAB_06d63aaa
            59 => {
                if (((0x3efu64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    58
                } else {
                    60
                }
            }
            // LAB_06d63abf
            60 => {
                slots[0x288 / 8] = 30_460;
                61
            }
            61 => {
                slots[0x290 / 8] = 30_707;
                pc_var8 = 31_027;
                slots[0x298 / 8] = 30_485;
                62
            }
            62 => {
                slots[0x2a0 / 8] = pc_var8;
                if ((u_var4 as i32) == 0i32) {
                    127
                } else {
                    63
                }
            }
            // LAB_06d62fce
            63 => {
                if ((u_var4 as i32) != 1i32) {
                    slots[0x2a8 / 8] = 30_802;
                    if ((u_var3 as i32) == 0i32) {
                        128
                    } else {
                        64
                    }
                } else {
                    if (((15u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        slots[0x2a8 / 8] = 30_801;
                        if ((u_var3 as i32) != 0i32) {
                            67
                        } else {
                            if (((u_var1 as i32) & 0x1fi32) == 1i32) {
                                133
                            } else {
                                65
                            }
                        }
                    } else {
                        slots[0x2a8 / 8] = 30_802;
                        if ((u_var3 as i32) == 0i32) {
                            128
                        } else {
                            67
                        }
                    }
                }
            }
            // LAB_06d636e4
            64 => {
                slots[0x2b0 / 8] = 30_688;
                131
            }
            // LAB_06d6389a
            65 => {
                if (((0x8080008u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    slots[0x2b0 / 8] = 30_687;
                    134
                } else {
                    66
                }
            }
            // LAB_06d638af
            66 => {
                if (((7u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    130
                } else {
                    64
                }
            }
            // LAB_06d63001
            67 => {
                if (((0x8080008u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    66
                } else {
                    slots[0x2b0 / 8] = 30_687;
                    68
                }
            }
            // LAB_06d6301c
            68 => {
                if (((0xf0000000u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    69
                } else {
                    slots[0x2b8 / 8] = 30_811;
                    70
                }
            }
            // LAB_06d62815
            69 => {
                slots[0x2b8 / 8] = 30_812;
                135
            }
            // LAB_06d63037
            70 => {
                if ((u_var4 as i32) == 1i32) {
                    136
                } else {
                    71
                }
            }
            // LAB_06d6282a
            71 => {
                if ((u_var4 as i32) == 2i32) {
                    u_var7 = (u_var9 & 0x1fu32);
                    if (((0xc00u64).wrapping_shr((u_var7) as u32) & 1u64) == 0u64) {
                        if (((0x3e0u64).wrapping_shr((u_var7) as u32) & 1u64) == 0u64) {
                            u_var10 = ((6i64).wrapping_shr((u_var7) as u32) as u64);
                            73
                        } else {
                            slots[0x2c0 / 8] = 30_816;
                            74
                        }
                    } else {
                        slots[0x2c0 / 8] = 30_817;
                        74
                    }
                } else {
                    72
                }
            }
            // LAB_06d62834
            72 => {
                slots[0x2c0 / 8] = 30_819;
                74
            }
            // joined_r0x06d63d32
            73 => {
                if ((u_var10 & 1u64) == 0u64) {
                    72
                } else {
                    slots[0x2c0 / 8] = 30_814;
                    74
                }
            }
            // LAB_06d6283f
            74 => {
                if ((u_var3 as i32) != 0i32) {
                    137
                } else {
                    75
                }
            }
            // LAB_06d62848
            75 => {
                if (((u_var1 as i32) & 0x1fi32) != 0i32) {
                    slots[0x2c8 / 8] = 31_157;
                    if (((u_var1 as i32) & 0x1fi32) != 2i32) {
                        138
                    } else {
                        pc_var8 = 30_843;
                        139
                    }
                } else {
                    if ((u_var4 as i32) != 1i32) {
                        if ((u_var4 as i32) != 2i32) {
                            137
                        } else {
                            if (((6u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) == 0u64) {
                                u_var10 =
                                    ((0xfe0i64).wrapping_shr((u_var9 & 0x1fu32) as u32) as u64);
                                77
                            } else {
                                76
                            }
                        }
                    } else {
                        u_var7 = (u_var9 & 0x1fu32);
                        if (((0x60000000u64).wrapping_shr((u_var7) as u32) & 1u64) != 0u64) {
                            76
                        } else {
                            if (((0x9f8ffe0u64).wrapping_shr((u_var7) as u32) & 1u64) == 0u64) {
                                u_var10 = ((0x90000000i64).wrapping_shr((u_var7) as u32) as u64);
                                77
                            } else {
                                slots[0x2c8 / 8] = 31_160;
                                slots[0x2d0 / 8] = 30_844;
                                slots[0x2d8 / 8] = 30_434;
                                78
                            }
                        }
                    }
                }
            }
            // LAB_06d63a3d
            76 => {
                slots[0x2c8 / 8] = 31_158;
                138
            }
            // joined_r0x06d62888
            77 => {
                if ((u_var10 & 1u64) != 0u64) {
                    slots[0x2c8 / 8] = 31_159;
                    138
                } else {
                    137
                }
            }
            // LAB_06d63b28
            78 => {
                u_var7 = (u_var9 & 0x1fu32);
                if (u_var7 == 2u32) {
                    slots[0x2e0 / 8] = 30_451;
                    83
                } else {
                    if (u_var7 == 3u32) {
                        slots[0x2e0 / 8] = 30_452;
                        79
                    } else {
                        if (u_var7 == 6u32) {
                            slots[0x2e0 / 8] = 30_454;
                            79
                        } else {
                            if (u_var7 == 7u32) {
                                slots[0x2e0 / 8] = 30_455;
                                79
                            } else {
                                if (u_var7 == 10u32) {
                                    slots[0x2e0 / 8] = 30_436;
                                    79
                                } else {
                                    if (u_var7 == 0x1cu32) {
                                        slots[0x2e0 / 8] = 30_443;
                                        79
                                    } else {
                                        if (u_var7 == 0x1fu32) {
                                            slots[0x2e0 / 8] = 30_440;
                                            79
                                        } else {
                                            if (((3u64).wrapping_shr((u_var7) as u32) & 1u64)
                                                == 0u64)
                                            {
                                                if (((0x320u64).wrapping_shr((u_var7) as u32)
                                                    & 1u64)
                                                    == 0u64)
                                                {
                                                    if (((0x8f800u64)
                                                        .wrapping_shr((u_var7) as u32)
                                                        & 1u64)
                                                        == 0u64)
                                                    {
                                                        if (((0x9f00000u64)
                                                            .wrapping_shr((u_var7) as u32)
                                                            & 1u64)
                                                            == 0u64)
                                                        {
                                                            if (u_var7 == 0x1du32) {
                                                                140
                                                            } else {
                                                                141
                                                            }
                                                        } else {
                                                            slots[0x2e0 / 8] = 30_435;
                                                            u_var7 = (((4i64).wrapping_shr(
                                                                ((u_var7 as i8) as i32) as u32,
                                                            )
                                                                as u32)
                                                                & 1u32);
                                                            143
                                                        }
                                                    } else {
                                                        slots[0x2e0 / 8] = 30_437;
                                                        u_var7 = (((4i64).wrapping_shr(
                                                            ((u_var7 as i8) as i32) as u32,
                                                        )
                                                            as u32)
                                                            & 1u32);
                                                        143
                                                    }
                                                } else {
                                                    slots[0x2e0 / 8] = 30_453;
                                                    79
                                                }
                                            } else {
                                                slots[0x2e0 / 8] = 30_450;
                                                79
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            // LAB_06d63df8
            79 => {
                u_var7 = (u_var9 & 0x1fu32);
                if (u_var7 == 3u32) {
                    slots[0x2e8 / 8] = 30_507;
                    81
                } else {
                    if (u_var7 == 6u32) {
                        slots[0x2e8 / 8] = 30_509;
                        81
                    } else {
                        if (u_var7 == 7u32) {
                            slots[0x2e8 / 8] = 30_510;
                            81
                        } else {
                            if (u_var7 == 9u32) {
                                slots[0x2e8 / 8] = 30_511;
                                81
                            } else {
                                if (u_var7 == 10u32) {
                                    slots[0x2e8 / 8] = 30_490;
                                    81
                                } else {
                                    if (u_var7 == 0x1cu32) {
                                        slots[0x2e8 / 8] = 30_498;
                                        81
                                    } else {
                                        if (u_var7 == 0x1fu32) {
                                            slots[0x2e8 / 8] = 30_495;
                                            81
                                        } else {
                                            if (u_var7 == 0x13u32) {
                                                slots[0x2e8 / 8] = 30_492;
                                                81
                                            } else {
                                                if (u_var7 == 0x1bu32) {
                                                    slots[0x2e8 / 8] = 30_489;
                                                    81
                                                } else {
                                                    s_var6 = (u_var7 as i8);
                                                    if (((3u64).wrapping_shr((u_var7) as u32)
                                                        & 1u64)
                                                        == 0u64)
                                                    {
                                                        if (((0x120u64)
                                                            .wrapping_shr((u_var7) as u32)
                                                            & 1u64)
                                                            != 0u64)
                                                        {
                                                            slots[0x2e8 / 8] = 30_508;
                                                            u_var7 = (((4i64).wrapping_shr(
                                                                (s_var6 as i32) as u32,
                                                            )
                                                                as u32)
                                                                & 1u32);
                                                            80
                                                        } else {
                                                            if (((0xf800u64)
                                                                .wrapping_shr((u_var7) as u32)
                                                                & 1u64)
                                                                != 0u64)
                                                            {
                                                                slots[0x2e8 / 8] = 30_491;
                                                                u_var7 = (((4i64).wrapping_shr(
                                                                    (s_var6 as i32) as u32,
                                                                )
                                                                    as u32)
                                                                    & 1u32);
                                                                80
                                                            } else {
                                                                if (((0x1f00000u64)
                                                                    .wrapping_shr((u_var7) as u32)
                                                                    & 1u64)
                                                                    != 0u64)
                                                                {
                                                                    slots[0x2e8 / 8] = 30_488;
                                                                    u_var7 = (((4i64).wrapping_shr(
                                                                        (s_var6 as i32) as u32,
                                                                    )
                                                                        as u32)
                                                                        & 1u32);
                                                                    80
                                                                } else {
                                                                    if (u_var7 == 0x1du32) {
                                                                        145
                                                                    } else {
                                                                        146
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    } else {
                                                        slots[0x2e8 / 8] = 30_505;
                                                        u_var7 = (((4i64)
                                                            .wrapping_shr((s_var6 as i32) as u32)
                                                            as u32)
                                                            & 1u32);
                                                        80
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
            // LAB_06d642d8
            80 => {
                if (u_var7 != 0u32) {
                    84
                } else {
                    81
                }
            }
            // LAB_06d63e0c
            81 => {
                u_var7 = (u_var9 & 0x1fu32);
                if (u_var7 == 3u32) {
                    slots[0x2f0 / 8] = 30_666;
                    85
                } else {
                    if (u_var7 == 6u32) {
                        slots[0x2f0 / 8] = 30_668;
                        85
                    } else {
                        if (u_var7 != 7u32) {
                            if (u_var7 == 9u32) {
                                slots[0x2f0 / 8] = 30_670;
                                85
                            } else {
                                if (u_var7 == 10u32) {
                                    slots[0x2f0 / 8] = 30_649;
                                    85
                                } else {
                                    if (u_var7 == 0x1cu32) {
                                        slots[0x2f0 / 8] = 30_657;
                                        85
                                    } else {
                                        if (u_var7 == 0x1fu32) {
                                            slots[0x2f0 / 8] = 30_654;
                                            85
                                        } else {
                                            if (u_var7 == 0x13u32) {
                                                slots[0x2f0 / 8] = 30_651;
                                                85
                                            } else {
                                                if (u_var7 == 0x1bu32) {
                                                    slots[0x2f0 / 8] = 30_648;
                                                    85
                                                } else {
                                                    if (((3u64).wrapping_shr((u_var7) as u32)
                                                        & 1u64)
                                                        != 0u64)
                                                    {
                                                        slots[0x2f0 / 8] = 30_664;
                                                        85
                                                    } else {
                                                        if (((0x120u64)
                                                            .wrapping_shr((u_var7) as u32)
                                                            & 1u64)
                                                            != 0u64)
                                                        {
                                                            slots[0x2f0 / 8] = 30_667;
                                                            85
                                                        } else {
                                                            if (((0xf800u64)
                                                                .wrapping_shr((u_var7) as u32)
                                                                & 1u64)
                                                                != 0u64)
                                                            {
                                                                slots[0x2f0 / 8] = 30_650;
                                                                85
                                                            } else {
                                                                if (((0x1f00000u64)
                                                                    .wrapping_shr((u_var7) as u32)
                                                                    & 1u64)
                                                                    != 0u64)
                                                                {
                                                                    slots[0x2f0 / 8] = 30_647;
                                                                    85
                                                                } else {
                                                                    if (u_var7 != 0x1du32) {
                                                                        155
                                                                    } else {
                                                                        82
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
                        } else {
                            slots[0x2f0 / 8] = 30_669;
                            85
                        }
                    }
                }
            }
            // LAB_06d644f9
            82 => {
                slots[0x2f0 / 8] = 30_652;
                156
            }
            // LAB_06d63b41
            83 => {
                slots[0x2e8 / 8] = 30_506;
                84
            }
            // LAB_06d63b4c
            84 => {
                slots[0x2f0 / 8] = 30_665;
                85
            }
            // LAB_06d63b60
            85 => {
                if ((u_var3 as i32) == 0i32) {
                    86
                } else {
                    if (((0x808000fu64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        92
                    } else {
                        slots[0x2f8 / 8] = 30_849;
                        94
                    }
                }
            }
            // LAB_06d630e4
            86 => {
                if (((u_var1 as i32) & 0x1fi32) == 0i32) {
                    slots[0x2f8 / 8] = 30_851;
                    172
                } else {
                    if (((u_var1 as i32) & 0x1fi32) != 2i32) {
                        157
                    } else {
                        if ((u_var4 as i32) == 0i32) {
                            u_var10 =
                                ((0xff000000i64).wrapping_shr((u_var9 & 0x1fu32) as u32) as u64);
                            88
                        } else {
                            if ((u_var4 as i32) == 1i32) {
                                u_var10 =
                                    ((0x808000fi64).wrapping_shr((u_var9 & 0x1fu32) as u32) as u64);
                                88
                            } else {
                                87
                            }
                        }
                    }
                }
            }
            // LAB_06d637ad
            87 => {
                slots[0x2f8 / 8] = 30_850;
                89
            }
            // joined_r0x06d63a88
            88 => {
                if ((u_var10 & 1u64) == 0u64) {
                    87
                } else {
                    slots[0x2f8 / 8] = 30_848;
                    89
                }
            }
            // LAB_06d637b8
            89 => {
                if ((u_var4 as i32) == 0i32) {
                    u_var10 = ((0xff000000i64).wrapping_shr((u_var9 & 0x1fu32) as u32) as u64);
                    90
                } else {
                    if ((u_var4 as i32) != 1i32) {
                        91
                    } else {
                        u_var10 = ((0x808000fi64).wrapping_shr((u_var9 & 0x1fu32) as u32) as u64);
                        90
                    }
                }
            }
            90 => {
                if ((u_var10 & 1u64) == 0u64) {
                    91
                } else {
                    172
                }
            }
            // LAB_06d637d3
            91 => {
                slots[0x300 / 8] = 30_257;
                return;
            }
            // LAB_06d63170
            92 => {
                slots[0x2f8 / 8] = 30_848;
                if ((u_var3 as i32) != 0i32) {
                    172
                } else {
                    93
                }
            }
            // LAB_06d63184
            93 => {
                if (((u_var1 as i32) & 0x1fi32) == 0i32) {
                    172
                } else {
                    if (((u_var1 as i32) & 0x1fi32) != 2i32) {
                        170
                    } else {
                        89
                    }
                }
            }
            // LAB_06d631a8
            94 => {
                u_var10 = ((0x808000fi64).wrapping_shr((u_var9 & 0x1fu32) as u32) as u64);
                171
            }
            // LAB_06d62c17
            95 => {
                if (((0x1f000000u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    22
                } else {
                    slots[0x180 / 8] = 31_190;
                    96
                }
            }
            // LAB_06d62c44
            96 => {
                if (((0x1f000000u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    104
                } else {
                    slots[0x188 / 8] = 30_689;
                    25
                }
            }
            // LAB_06d628f1
            97 => {
                if (((0x1f000000u64).wrapping_shr(((u_var2 as i32) & 0x1fi32) as u32) & 1u64)
                    == 0u64)
                {
                    22
                } else {
                    slots[0x180 / 8] = 31_190;
                    23
                }
            }
            // LAB_06d6256b
            98 => {
                slots[0x180 / 8] = 31_190;
                99
            }
            // LAB_06d62576
            99 => {
                slots[0x188 / 8] = 30_689;
                100
            }
            // LAB_06d62581
            100 => {
                slots[0x190 / 8] = 31_193;
                if (((u_var1 as i32) & 0x1fi32) == 0i32) {
                    107
                } else {
                    if (((u_var1 as i32) & 0x1fi32) == 2i32) {
                        106
                    } else {
                        slots[0x198 / 8] = 31_145;
                        slots[0x1a0 / 8] = 30_987;
                        101
                    }
                }
            }
            // LAB_06d63632
            101 => {
                if (((u_var1 as i32) & 0x1fi32) == 0i32) {
                    108
                } else {
                    26
                }
            }
            // LAB_06d628de
            102 => {
                if (((u_var1 as i32) & 0x1fi32) == 0i32) {
                    98
                } else {
                    if ((u_var4 as i32) == 0i32) {
                        97
                    } else {
                        103
                    }
                }
            }
            // LAB_06d62dd1
            103 => {
                slots[0x180 / 8] = 31_191;
                104
            }
            // LAB_06d6293a
            104 => {
                pc_var8 = 30_690;
                105
            }
            // LAB_06d62941
            105 => {
                slots[0x188 / 8] = pc_var8;
                if ((u_var3 as i32) != 0i32) {
                    25
                } else {
                    if (((u_var1 as i32) & 0x1fi32) != 2i32) {
                        100
                    } else {
                        slots[0x190 / 8] = 31_194;
                        if (((u_var1 as i32) & 0x1fi32) != 0i32) {
                            106
                        } else {
                            107
                        }
                    }
                }
            }
            // LAB_06d6297c
            106 => {
                slots[0x198 / 8] = 31_146;
                slots[0x1a0 / 8] = 30_987;
                101
            }
            // LAB_06d62599
            107 => {
                slots[0x198 / 8] = 31_144;
                slots[0x1a0 / 8] = 30_986;
                108
            }
            // LAB_06d625af
            108 => {
                slots[0x1a8 / 8] = 31_232;
                slots[0x1b0 / 8] = 30_899;
                slots[0x1b8 / 8] = 31_167;
                109
            }
            // LAB_06d625d0
            109 => {
                slots[0x1c0 / 8] = 30_479;
                slots[0x1c8 / 8] = 30_984;
                slots[0x1d0 / 8] = 31_229;
                slots[0x1d8 / 8] = 30_897;
                slots[0x1e0 / 8] = 30_982;
                110
            }
            // LAB_06d62607
            110 => {
                if (((u_var1 as i32) & 0x1fi32) == 2i32) {
                    slots[0x1e8 / 8] = 31_071;
                    if (((u_var1 as i32) & 0x1fi32) != 0i32) {
                        32
                    } else {
                        114
                    }
                } else {
                    slots[0x1e8 / 8] = 31_070;
                    if (((u_var1 as i32) & 0x1fi32) == 0i32) {
                        114
                    } else {
                        if ((u_var4 as i32) == 2i32) {
                            44
                        } else {
                            111
                        }
                    }
                }
            }
            // LAB_06d62640
            111 => {
                slots[0x1f0 / 8] = 31_050;
                if ((u_var3 as i32) != 0i32) {
                    112
                } else {
                    113
                }
            }
            // LAB_06d62654
            112 => {
                slots[0x1f8 / 8] = 31_054;
                36
            }
            // LAB_06d63f40
            113 => {
                if (((u_var1 as i32) & 0x1fi32) != 0i32) {
                    u_var7 = (((4i64)
                        .wrapping_shr(((((u_var1 as i32) & 0x1fi32) as i8) as i32) as u32)
                        as u32)
                        & 1u32);
                    33
                } else {
                    115
                }
            }
            // LAB_06d62e4d
            114 => {
                slots[0x1f0 / 8] = 31_047;
                115
            }
            115 => {
                slots[0x1f8 / 8] = 31_051;
                slots[0x200 / 8] = 30_427;
                116
            }
            // joined_r0x06d62671
            116 => {
                if ((u_var4 as i32) != 1i32) {
                    if ((u_var4 as i32) == 2i32) {
                        37
                    } else {
                        slots[0x208 / 8] = 31_264;
                        slots[0x210 / 8] = 31_094;
                        slots[0x218 / 8] = 31_092;
                        slots[0x220 / 8] = 31_102;
                        slots[0x228 / 8] = 31_268;
                        slots[0x230 / 8] = 31_266;
                        50
                    }
                } else {
                    u_var7 = (u_var9 & 0x1fu32);
                    if (((0xf0000000u64).wrapping_shr((u_var7) as u32) & 1u64) == 0u64) {
                        slots[0x208 / 8] = 31_264;
                        slots[0x210 / 8] = 31_094;
                        slots[0x218 / 8] = 31_092;
                        slots[0x220 / 8] = 31_102;
                        slots[0x228 / 8] = 31_268;
                        slots[0x230 / 8] = 31_266;
                        117
                    } else {
                        slots[0x208 / 8] = 31_263;
                        slots[0x210 / 8] = 31_093;
                        slots[0x218 / 8] = 31_091;
                        slots[0x220 / 8] = 31_101;
                        slots[0x228 / 8] = 31_267;
                        slots[0x230 / 8] = 31_265;
                        117
                    }
                }
            }
            117 => {
                if (((0xe0000000u64).wrapping_shr((u_var7) as u32) & 1u64) != 0u64) {
                    49
                } else {
                    if (u_var7 != 0x1cu32) {
                        50
                    } else {
                        118
                    }
                }
            }
            // LAB_06d62eeb
            118 => {
                slots[0x238 / 8] = 31_112;
                if ((u_var4 as i32) == 1i32) {
                    52
                } else {
                    119
                }
            }
            // LAB_06d626d8
            119 => {
                if (((u_var4 as i32) != 2i32)
                    || (((6u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) == 0u64))
                {
                    slots[0x240 / 8] = 30_224;
                    slots[0x248 / 8] = 31_090;
                    slots[0x250 / 8] = 31_262;
                    if ((u_var4 as i32) == 2i32) {
                        121
                    } else {
                        120
                    }
                } else {
                    slots[0x240 / 8] = 30_225;
                    slots[0x248 / 8] = 31_090;
                    slots[0x250 / 8] = 31_262;
                    121
                }
            }
            // LAB_06d6270d
            120 => {
                slots[0x258 / 8] = 31_113;
                slots[0x260 / 8] = 31_271;
                if ((u_var4 as i32) == 1i32) {
                    53
                } else {
                    slots[0x268 / 8] = 30_677;
                    if ((u_var4 as i32) == 2i32) {
                        122
                    } else {
                        54
                    }
                }
            }
            // LAB_06d6355e
            121 => {
                if (((0x3e0u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    120
                } else {
                    slots[0x258 / 8] = 31_114;
                    slots[0x260 / 8] = 31_272;
                    slots[0x268 / 8] = 30_677;
                    122
                }
            }
            // LAB_06d63594
            122 => {
                if (((0x406u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    55
                } else {
                    if (((0xbe0u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        54
                    } else {
                        123
                    }
                }
            }
            // LAB_06d63513
            123 => {
                slots[0x270 / 8] = 30_600;
                124
            }
            // LAB_06d6274d
            124 => {
                if ((u_var3 as i32) == 0i32) {
                    56
                } else {
                    125
                }
            }
            // LAB_06d62f80
            125 => {
                slots[0x278 / 8] = 31_240;
                126
            }
            // LAB_06d62f8b
            126 => {
                slots[0x280 / 8] = 30_396;
                slots[0x288 / 8] = 30_458;
                slots[0x290 / 8] = 30_706;
                slots[0x298 / 8] = 30_484;
                slots[0x2a0 / 8] = 31_026;
                if ((u_var4 as i32) != 0i32) {
                    63
                } else {
                    127
                }
            }
            // LAB_06d627c4
            127 => {
                if (((0xff000000u64).wrapping_shr(((u_var2 as i32) & 0x1fi32) as u32) & 1u64)
                    == 0u64)
                {
                    slots[0x2a8 / 8] = 30_802;
                    if ((u_var3 as i32) == 0i32) {
                        128
                    } else {
                        129
                    }
                } else {
                    slots[0x2a8 / 8] = 30_801;
                    if ((u_var3 as i32) != 0i32) {
                        130
                    } else {
                        if (((u_var1 as i32) & 0x1fi32) != 1i32) {
                            129
                        } else {
                            133
                        }
                    }
                }
            }
            // LAB_06d635d4
            128 => {
                if (((u_var1 as i32) & 0x1fi32) == 1i32) {
                    133
                } else {
                    if ((u_var4 as i32) == 1i32) {
                        65
                    } else {
                        if ((u_var4 as i32) != 0i32) {
                            64
                        } else {
                            129
                        }
                    }
                }
            }
            // LAB_06d63987
            129 => {
                if (((0xff000000u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x2b0 / 8] = 30_688;
                    131
                } else {
                    130
                }
            }
            // LAB_06d627ed
            130 => {
                slots[0x2b0 / 8] = 30_686;
                131
            }
            // joined_r0x06d627fb
            131 => {
                if ((u_var3 as i32) == 0i32) {
                    134
                } else {
                    132
                }
            }
            // LAB_06d62801
            132 => {
                if ((u_var4 as i32) == 1i32) {
                    68
                } else {
                    if (((u_var4 as i32) == 2i32)
                        && (((0xfe6u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) != 0u64))
                    {
                        slots[0x2b8 / 8] = 30_811;
                        70
                    } else {
                        69
                    }
                }
            }
            // LAB_06d635eb
            133 => {
                slots[0x2b0 / 8] = 30_685;
                134
            }
            // LAB_06d635f6
            134 => {
                if (((u_var1 as i32) & 0x1fi32) != 0i32) {
                    132
                } else {
                    slots[0x2b8 / 8] = 30_813;
                    135
                }
            }
            // LAB_06d62820
            135 => {
                if ((u_var4 as i32) != 1i32) {
                    71
                } else {
                    136
                }
            }
            // LAB_06d63041
            136 => {
                u_var7 = (u_var9 & 0x1fu32);
                if (u_var7 != 0x1cu32) {
                    if (u_var7 != 0x1fu32) {
                        u_var10 = ((0x60000000i64).wrapping_shr((u_var7) as u32) as u64);
                        73
                    } else {
                        slots[0x2c0 / 8] = 30_815;
                        74
                    }
                } else {
                    slots[0x2c0 / 8] = 30_818;
                    if ((u_var3 as i32) == 0i32) {
                        75
                    } else {
                        137
                    }
                }
            }
            // LAB_06d63068
            137 => {
                slots[0x2c8 / 8] = 31_157;
                138
            }
            // LAB_06d63073
            138 => {
                pc_var8 = 30_844;
                139
            }
            // LAB_06d6307a
            139 => {
                slots[0x2d0 / 8] = pc_var8;
                if ((u_var4 as i32) != 0i32) {
                    slots[0x2d8 / 8] = 30_434;
                    if ((u_var4 as i32) == 1i32) {
                        78
                    } else {
                        if ((u_var4 as i32) == 2i32) {
                            u_var7 = (u_var9 & 0x1fu32);
                            if (((0xc00u64).wrapping_shr((u_var7) as u32) & 1u64) == 0u64) {
                                if (((0x3e0u64).wrapping_shr((u_var7) as u32) & 1u64) == 0u64) {
                                    if (((2u32).wrapping_shr((u_var7) as u32) & 1u32) == 0u32) {
                                        141
                                    } else {
                                        140
                                    }
                                } else {
                                    slots[0x2e0 / 8] = 30_441;
                                    144
                                }
                            } else {
                                slots[0x2e0 / 8] = 30_442;
                                144
                            }
                        } else {
                            slots[0x2e0 / 8] = 30_439;
                            if ((u_var4 as i32) == 0i32) {
                                150
                            } else {
                                152
                            }
                        }
                    }
                } else {
                    u_var7 = (u_var9 & 0x1fu32);
                    pc_var8 = 30_434;
                    if (((0x3000000u64).wrapping_shr(((u_var7 as i8) as i32) as u32) & 1u64)
                        != 0u64)
                    {
                        pc_var8 = 30_433;
                        160
                    } else {
                        160
                    }
                }
            }
            // LAB_06d643f5
            140 => {
                pc_var8 = 30_438;
                142
            }
            // LAB_06d6442a
            141 => {
                pc_var8 = 30_439;
                142
            }
            142 => {
                slots[0x2e0 / 8] = pc_var8;
                if ((u_var4 as i32) == 1i32) {
                    u_var7 = (((4i64).wrapping_shr((((u_var2 as u8) as i32) & 0x1fi32) as u32)
                        as u32)
                        & 1u32);
                    143
                } else {
                    152
                }
            }
            // LAB_06d64324
            143 => {
                if (u_var7 == 0u32) {
                    79
                } else {
                    83
                }
            }
            // LAB_06d631fb
            144 => {
                u_var7 = (u_var9 & 0x1fu32);
                if (((0xc00u64).wrapping_shr((u_var7) as u32) & 1u64) == 0u64) {
                    if (((0x3e0u64).wrapping_shr((u_var7) as u32) & 1u64) == 0u64) {
                        if (((u_var4 as i32).wrapping_shr((u_var7) as u32) & 1i32) == 0i32) {
                            146
                        } else {
                            145
                        }
                    } else {
                        slots[0x2e8 / 8] = 30_496;
                        148
                    }
                } else {
                    slots[0x2e8 / 8] = 30_497;
                    148
                }
            }
            // LAB_06d644bd
            145 => {
                pc_var8 = 30_493;
                147
            }
            // LAB_06d6450f
            146 => {
                pc_var8 = 30_494;
                147
            }
            147 => {
                slots[0x2e8 / 8] = pc_var8;
                if ((u_var4 as i32) == 1i32) {
                    u_var7 = (((4i64).wrapping_shr((((u_var2 as u8) as i32) & 0x1fi32) as u32)
                        as u32)
                        & 1u32);
                    80
                } else {
                    154
                }
            }
            // LAB_06d6321b
            148 => {
                u_var7 = (u_var9 & 0x1fu32);
                if (((0xc00u64).wrapping_shr((u_var7) as u32) & 1u64) == 0u64) {
                    if (((0x3e0u64).wrapping_shr((u_var7) as u32) & 1u64) == 0u64) {
                        if (((u_var4 as i32).wrapping_shr((u_var7) as u32) & 1i32) != 0i32) {
                            82
                        } else {
                            155
                        }
                    } else {
                        slots[0x2f0 / 8] = 30_655;
                        149
                    }
                } else {
                    slots[0x2f0 / 8] = 30_656;
                    149
                }
            }
            149 => {
                if ((u_var3 as i32) != 0i32) {
                    slots[0x2f8 / 8] = 30_849;
                    173
                } else {
                    86
                }
            }
            // LAB_06d6411b
            150 => {
                if ((u_var9 & 0x1fu32) != 0x18u32) {
                    151
                } else {
                    161
                }
            }
            // LAB_06d63334
            151 => {
                if ((u_var9 & 0x1fu32) != 0x19u32) {
                    166
                } else {
                    163
                }
            }
            // LAB_06d6326c
            152 => {
                if ((u_var4 as i32) == 2i32) {
                    144
                } else {
                    slots[0x2e8 / 8] = 30_494;
                    if ((u_var4 as i32) == 0i32) {
                        153
                    } else {
                        154
                    }
                }
            }
            // LAB_06d63a0d
            153 => {
                if ((u_var9 & 0x1fu32) != 0x18u32) {
                    if ((u_var9 & 0x1fu32) != 0x19u32) {
                        167
                    } else {
                        164
                    }
                } else {
                    162
                }
            }
            // LAB_06d63286
            154 => {
                if ((u_var4 as i32) == 2i32) {
                    148
                } else {
                    155
                }
            }
            // LAB_06d63290
            155 => {
                slots[0x2f0 / 8] = 30_653;
                156
            }
            // LAB_06d630df
            156 => {
                if ((u_var3 as i32) == 0i32) {
                    86
                } else {
                    157
                }
            }
            // LAB_06d63114
            157 => {
                if ((u_var4 as i32) == 0i32) {
                    u_var10 = ((0xff000000i64).wrapping_shr((u_var9 & 0x1fu32) as u32) as u64);
                    158
                } else {
                    if ((u_var4 as i32) == 1i32) {
                        u_var10 = ((0x808000fi64).wrapping_shr((u_var9 & 0x1fu32) as u32) as u64);
                        158
                    } else {
                        slots[0x2f8 / 8] = 30_849;
                        if ((u_var3 as i32) == 0i32) {
                            93
                        } else {
                            159
                        }
                    }
                }
            }
            // joined_r0x06d6312c
            158 => {
                if ((u_var10 & 1u64) != 0u64) {
                    92
                } else {
                    169
                }
            }
            // LAB_06d631a2
            159 => {
                if ((u_var4 as i32) != 1i32) {
                    173
                } else {
                    94
                }
            }
            160 => {
                slots[0x2d8 / 8] = pc_var8;
                if (u_var7 == 0x18u32) {
                    slots[0x2e0 / 8] = 30_444;
                    161
                } else {
                    if (u_var7 == 0x19u32) {
                        slots[0x2e0 / 8] = 30_445;
                        163
                    } else {
                        if (u_var7 == 0x1cu32) {
                            slots[0x2e0 / 8] = 30_447;
                            166
                        } else {
                            if (u_var7 != 0x1du32) {
                                if (((0xc000000u64).wrapping_shr((u_var7) as u32) & 1u64) == 0u64) {
                                    if (((0xc0000000u64).wrapping_shr((u_var7) as u32) & 1u64)
                                        == 0u64)
                                    {
                                        slots[0x2e0 / 8] = 30_439;
                                        150
                                    } else {
                                        slots[0x2e0 / 8] = 30_449;
                                        151
                                    }
                                } else {
                                    slots[0x2e0 / 8] = 30_446;
                                    151
                                }
                            } else {
                                slots[0x2e0 / 8] = 30_448;
                                165
                            }
                        }
                    }
                }
            }
            // LAB_06d630c9
            161 => {
                slots[0x2e8 / 8] = 30_499;
                162
            }
            // LAB_06d630d4
            162 => {
                slots[0x2f0 / 8] = 30_658;
                156
            }
            // LAB_06d632b0
            163 => {
                slots[0x2e8 / 8] = 30_500;
                164
            }
            // LAB_06d632bb
            164 => {
                slots[0x2f0 / 8] = 30_659;
                156
            }
            // LAB_06d639e4
            165 => {
                if ((u_var9 & 0x1fu32) != 0x1du32) {
                    if (((0xc000000u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((0xc0000000u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64)
                            == 0u64)
                        {
                            slots[0x2e8 / 8] = 30_494;
                            153
                        } else {
                            slots[0x2e8 / 8] = 30_504;
                            153
                        }
                    } else {
                        slots[0x2e8 / 8] = 30_501;
                        153
                    }
                } else {
                    slots[0x2e8 / 8] = 30_503;
                    167
                }
            }
            // LAB_06d632e0
            166 => {
                if ((u_var9 & 0x1fu32) != 0x1cu32) {
                    165
                } else {
                    slots[0x2e8 / 8] = 30_502;
                    167
                }
            }
            // LAB_06d632f4
            167 => {
                if ((u_var9 & 0x1fu32) == 0x1cu32) {
                    slots[0x2f0 / 8] = 30_661;
                    156
                } else {
                    if ((u_var9 & 0x1fu32) == 0x1du32) {
                        slots[0x2f0 / 8] = 30_662;
                        156
                    } else {
                        u_var7 = (u_var9 & 0x1fu32);
                        if (((0xc000000u64).wrapping_shr((u_var7) as u32) & 1u64) == 0u64) {
                            if (((0xc0000000u64).wrapping_shr((u_var7) as u32) & 1u64) != 0u64) {
                                slots[0x2f0 / 8] = 30_663;
                                168
                            } else {
                                155
                            }
                        } else {
                            slots[0x2f0 / 8] = 30_660;
                            168
                        }
                    }
                }
            }
            // LAB_06d63bb9
            168 => {
                if ((u_var3 as i32) == 0i32) {
                    86
                } else {
                    if (((0xff000000u64).wrapping_shr((u_var7) as u32) & 1u64) != 0u64) {
                        slots[0x2f8 / 8] = 30_848;
                        172
                    } else {
                        169
                    }
                }
            }
            // LAB_06d6312e
            169 => {
                slots[0x2f8 / 8] = 30_849;
                if ((u_var3 as i32) == 0i32) {
                    93
                } else {
                    170
                }
            }
            // joined_r0x06d63141
            170 => {
                if ((u_var4 as i32) != 0i32) {
                    159
                } else {
                    u_var10 = ((0xff000000i64).wrapping_shr((u_var9 & 0x1fu32) as u32) as u64);
                    171
                }
            }
            171 => {
                if ((u_var10 & 1u64) != 0u64) {
                    172
                } else {
                    173
                }
            }
            // LAB_06d630f8
            172 => {
                slots[0x300 / 8] = 30_255;
                return;
            }
            // LAB_06d63151
            173 => {
                slots[0x300 / 8] = 30_256;
                return;
            }
            _ => unreachable!(),
        };
    }
}

pub(crate) fn _nv005980rm(slots: &mut Slots, input: Input) {
    let mut b_var4: u8 = 0;
    let mut b_var6: u8 = 0;
    let mut b_var15: bool = false;
    let mut pc_var10: u32 = 0;
    let mut pc_var14: u32 = 0;
    let mut s_var5: i8 = 0;
    let mut u_var1: u16 = 0;
    let mut u_var2: u16 = 0;
    let mut u_var3: u16 = 0;
    let mut u_var7: u32 = 0;
    let mut u_var8: u32 = 0;
    let mut u_var9: u32 = 0;
    let mut u_var11: u32 = 0;
    let mut u_var12: u16 = 0;
    let mut u_var13: u64 = 0;
    let mut block = 0;
    loop {
        block = match block {
            0 => {
                u_var12 = input.chip;
                u_var1 = input.rm;
                u_var2 = ((u_var12 as i32).wrapping_shr((5i32) as u32) as u16);
                u_var7 = (u_var12 as u32);
                if ((u_var2 as i32) == 1i32) {
                    if (((0x60000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        1
                    } else {
                        2
                    }
                } else {
                    if (((u_var2 as i32) == 2i32)
                        && (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64))
                    {
                        2
                    } else {
                        1
                    }
                }
            }
            // LAB_06d6459d
            1 => {
                slots[0x308 / 8] = 31_013;
                pc_var10 = 31_003;
                slots[0x310 / 8] = 31_010;
                slots[0x318 / 8] = 31_007;
                slots[0x320 / 8] = 31_000;
                slots[0x328 / 8] = 30_996;
                slots[0x330 / 8] = 30_993;
                slots[0x338 / 8] = 30_997;
                slots[0x340 / 8] = 30_990;
                slots[0x348 / 8] = 31_005;
                3
            }
            // LAB_06d64975
            2 => {
                slots[0x308 / 8] = 31_014;
                pc_var10 = 31_004;
                slots[0x310 / 8] = 31_012;
                slots[0x318 / 8] = 31_009;
                slots[0x320 / 8] = 31_002;
                slots[0x328 / 8] = 30_995;
                slots[0x330 / 8] = 30_992;
                slots[0x338 / 8] = 30_999;
                slots[0x340 / 8] = 30_989;
                slots[0x348 / 8] = 31_006;
                3
            }
            3 => {
                u_var3 = ((u_var1 as i32).wrapping_shr((5i32) as u32) as u16);
                slots[0x350 / 8] = pc_var10;
                u_var8 = (u_var12 as u32);
                u_var11 = (u_var12 as u32);
                u_var9 = (u_var12 as u32);
                b_var4 = (u_var12 as u8);
                if (((u_var3 as i32) != 0i32) || (((u_var1 as i32) & 0x1fi32) != 0i32)) {
                    slots[0x358 / 8] = 30_242;
                    slots[0x360 / 8] = 30_266;
                    if ((u_var2 as i32) == 2i32) {
                        20
                    } else {
                        4
                    }
                } else {
                    slots[0x358 / 8] = 30_243;
                    slots[0x360 / 8] = 30_265;
                    if ((u_var2 as i32) != 2i32) {
                        4
                    } else {
                        20
                    }
                }
            }
            // LAB_06d64641
            4 => {
                if ((u_var2 as i32) != 0i32) {
                    if ((u_var2 as i32) != 1i32) {
                        22
                    } else {
                        if (((0x3efu64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                            5
                        } else {
                            u_var13 =
                                ((0x89f8f800i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                            21
                        }
                    }
                } else {
                    if (((0xfd000000u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        22
                    } else {
                        5
                    }
                }
            }
            // LAB_06d6465f
            5 => {
                slots[0x368 / 8] = 30_372;
                6
            }
            // LAB_06d6466a
            6 => {
                if ((u_var2 as i32) != 1i32) {
                    7
                } else {
                    9
                }
            }
            // LAB_06d64674
            7 => {
                if (((u_var2 as i32) != 0i32)
                    || (((0xff000000u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) == 0u64))
                {
                    23
                } else {
                    8
                }
            }
            // LAB_06d64692
            8 => {
                slots[0x370 / 8] = 30_974;
                24
            }
            // LAB_06d64a48
            9 => {
                if ((u_var8 & 0x1fu32) != 3u32) {
                    if (((7u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        8
                    } else {
                        slots[0x370 / 8] = 30_975;
                        24
                    }
                } else {
                    slots[0x370 / 8] = 30_973;
                    if ((u_var3 as i32) == 0i32) {
                        25
                    } else {
                        10
                    }
                }
            }
            // LAB_06d64a70
            10 => {
                slots[0x378 / 8] = 30_219;
                slots[0x380 / 8] = 30_222;
                slots[0x388 / 8] = 30_373;
                11
            }
            // joined_r0x06d64a94
            11 => {
                if ((u_var2 as i32) == 0i32) {
                    pc_var10 = 30_864;
                    if ((u_var8 & 0x1fu32) == 0x1fu32) {
                        pc_var10 = 30_865;
                        31
                    } else {
                        31
                    }
                } else {
                    if ((u_var2 as i32) != 1i32) {
                        12
                    } else {
                        pc_var10 = 30_864;
                        if ((u_var8 & 0x1fu32) == 1u32) {
                            pc_var10 = 30_865;
                            13
                        } else {
                            13
                        }
                    }
                }
            }
            // LAB_06d66334
            12 => {
                pc_var10 = 30_864;
                31
            }
            13 => {
                slots[0x390 / 8] = pc_var10;
                pc_var10 = 30_486;
                if (((0x8080000u64).wrapping_shr((((u_var8 & 0x1fu32) as i8) as i32) as u32)
                    & 1u64)
                    == 0u64)
                {
                    pc_var10 = 30_487;
                    14
                } else {
                    14
                }
            }
            14 => {
                slots[0x398 / 8] = pc_var10;
                if ((u_var3 as i32) == 0i32) {
                    32
                } else {
                    15
                }
            }
            // LAB_06d64780
            15 => {
                slots[0x3a0 / 8] = 30_401;
                if ((u_var2 as i32) == 0i32) {
                    34
                } else {
                    16
                }
            }
            // LAB_06d64794
            16 => {
                slots[0x3a8 / 8] = 30_883;
                if ((u_var2 as i32) != 2i32) {
                    if (((u_var2 as i32) == 1i32)
                        && (((0x70000000u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64)
                            != 0u64))
                    {
                        slots[0x3b0 / 8] = 30_931;
                        37
                    } else {
                        36
                    }
                } else {
                    if (((0x3e0u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((6u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            36
                        } else {
                            slots[0x3b0 / 8] = 30_931;
                            37
                        }
                    } else {
                        slots[0x3b0 / 8] = 30_930;
                        if ((u_var3 as i32) == 0i32) {
                            38
                        } else {
                            17
                        }
                    }
                }
            }
            // LAB_06d647d8
            17 => {
                slots[0x3b8 / 8] = 30_209;
                slots[0x3c0 / 8] = 30_938;
                if ((u_var2 as i32) != 1i32) {
                    18
                } else {
                    19
                }
            }
            // LAB_06d64b5f
            18 => {
                slots[0x3c8 / 8] = 30_215;
                slots[0x3d0 / 8] = 30_199;
                if ((u_var3 as i32) == 0i32) {
                    43
                } else {
                    44
                }
            }
            // LAB_06d647f8
            19 => {
                if (((0x10000400u64).wrapping_shr((u_var11 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    18
                } else {
                    slots[0x3c8 / 8] = 30_216;
                    slots[0x3d0 / 8] = 30_200;
                    if ((u_var3 as i32) == 0i32) {
                        43
                    } else {
                        if (((0x808000fu64).wrapping_shr((u_var11 & 0x1fu32) as u32) & 1u64)
                            != 0u64)
                        {
                            slots[0x3d8 / 8] = 30_739;
                            45
                        } else {
                            47
                        }
                    }
                }
            }
            // LAB_06d64a0b
            20 => {
                if (((0xc00u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    u_var13 = ((0x3e0i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                    21
                } else {
                    slots[0x368 / 8] = 30_370;
                    23
                }
            }
            // joined_r0x06d64be5
            21 => {
                if ((u_var13 & 1u64) == 0u64) {
                    22
                } else {
                    slots[0x368 / 8] = 30_371;
                    if ((u_var2 as i32) == 1i32) {
                        9
                    } else {
                        7
                    }
                }
            }
            // LAB_06d64beb
            22 => {
                slots[0x368 / 8] = 30_369;
                6
            }
            // LAB_06d6557b
            23 => {
                slots[0x370 / 8] = 30_975;
                24
            }
            // LAB_06d6469d
            24 => {
                if ((u_var3 as i32) != 0i32) {
                    10
                } else {
                    25
                }
            }
            // LAB_06d646a6
            25 => {
                if (((u_var1 as i32) & 0x1fi32) != 2i32) {
                    10
                } else {
                    if ((u_var2 as i32) == 1i32) {
                        if ((u_var8 & 0x1fu32) == 0x1fu32) {
                            28
                        } else {
                            u_var13 = ((7i64).wrapping_shr((u_var8 & 0x1fu32) as u32) as u64);
                            27
                        }
                    } else {
                        if ((u_var2 as i32) == 2i32) {
                            if (((0xc00u64).wrapping_shr((u_var8 & 0x1fu32) as u32) & 1u64) != 0u64)
                            {
                                28
                            } else {
                                26
                            }
                        } else {
                            if ((u_var2 as i32) == 0i32) {
                                u_var13 = ((0xff000000i64).wrapping_shr((u_var8 & 0x1fu32) as u32)
                                    as u64);
                                27
                            } else {
                                26
                            }
                        }
                    }
                }
            }
            // LAB_06d646e3
            26 => {
                slots[0x378 / 8] = 30_221;
                29
            }
            // joined_r0x06d6675a
            27 => {
                if ((u_var13 & 1u64) == 0u64) {
                    26
                } else {
                    slots[0x378 / 8] = 30_220;
                    29
                }
            }
            // LAB_06d6669e
            28 => {
                slots[0x378 / 8] = 30_219;
                29
            }
            29 => {
                if ((u_var2 as i32) != 2i32) {
                    slots[0x380 / 8] = 30_222;
                    slots[0x388 / 8] = 30_373;
                    11
                } else {
                    pc_var10 = 30_223;
                    b_var15 = (((0x3e0u64).wrapping_shr(((b_var4 as i32) & 0x1fi32) as u32)
                        & 1u64)
                        == 0u64);
                    if b_var15 {
                        pc_var10 = 30_222;
                        30
                    } else {
                        30
                    }
                }
            }
            30 => {
                slots[0x380 / 8] = pc_var10;
                if b_var15 {
                    slots[0x388 / 8] = 30_373;
                    12
                } else {
                    slots[0x388 / 8] = 30_374;
                    pc_var10 = 30_864;
                    31
                }
            }
            // LAB_06d64ab4
            31 => {
                slots[0x390 / 8] = pc_var10;
                slots[0x398 / 8] = 30_487;
                if ((u_var3 as i32) != 0i32) {
                    15
                } else {
                    32
                }
            }
            // LAB_06d64ad2
            32 => {
                if (((u_var1 as i32) & 0x1fi32) == 0i32) {
                    slots[0x3a0 / 8] = 30_403;
                    33
                } else {
                    if (((u_var1 as i32) & 0x1fi32) != 2i32) {
                        15
                    } else {
                        slots[0x3a0 / 8] = 30_402;
                        33
                    }
                }
            }
            33 => {
                if ((u_var2 as i32) != 0i32) {
                    16
                } else {
                    34
                }
            }
            // LAB_06d64af3
            34 => {
                pc_var10 = 30_883;
                if (((0x3000000u64).wrapping_shr(((b_var4 as i32) & 0x1fi32) as u32) & 1u64)
                    != 0u64)
                {
                    pc_var10 = 30_884;
                    35
                } else {
                    35
                }
            }
            35 => {
                slots[0x3a8 / 8] = pc_var10;
                36
            }
            // LAB_06d64b1e
            36 => {
                slots[0x3b0 / 8] = 30_929;
                37
            }
            // LAB_06d64b29
            37 => {
                if ((u_var3 as i32) != 0i32) {
                    17
                } else {
                    38
                }
            }
            // LAB_06d64b32
            38 => {
                if (((u_var1 as i32) & 0x1fi32) == 0i32) {
                    slots[0x3b8 / 8] = 30_211;
                    slots[0x3c0 / 8] = 30_937;
                    39
                } else {
                    if (((u_var1 as i32) & 0x1fi32) != 2i32) {
                        17
                    } else {
                        if ((u_var2 as i32) == 0i32) {
                            if (((0xff000000u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64)
                                != 0u64)
                            {
                                40
                            } else {
                                41
                            }
                        } else {
                            if (((u_var2 as i32) != 1i32)
                                || (((7u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64)
                                    == 0u64))
                            {
                                41
                            } else {
                                40
                            }
                        }
                    }
                }
            }
            // LAB_06d64b55
            39 => {
                if ((u_var2 as i32) == 1i32) {
                    19
                } else {
                    18
                }
            }
            // LAB_06d6673f
            40 => {
                slots[0x3b8 / 8] = 30_208;
                42
            }
            // LAB_06d6588a
            41 => {
                slots[0x3b8 / 8] = 30_210;
                42
            }
            42 => {
                if (((u_var2 as i32) != 0i32)
                    || (((0x1f000000u64).wrapping_shr((u_var11 & 0x1fu32) as u32) & 1u64) == 0u64))
                {
                    slots[0x3c0 / 8] = 30_939;
                    39
                } else {
                    slots[0x3c0 / 8] = 30_937;
                    slots[0x3c8 / 8] = 30_215;
                    slots[0x3d0 / 8] = 30_199;
                    43
                }
            }
            // LAB_06d658d8
            43 => {
                if (((u_var1 as i32) & 0x1fi32) == 0i32) {
                    slots[0x3d8 / 8] = 30_738;
                    if ((u_var2 as i32) == 0i32) {
                        54
                    } else {
                        53
                    }
                } else {
                    44
                }
            }
            // LAB_06d64b7e
            44 => {
                if ((u_var2 as i32) != 0i32) {
                    if (((u_var2 as i32) != 1i32)
                        || (((0x808000fu64).wrapping_shr((u_var11 & 0x1fu32) as u32) & 1u64)
                            == 0u64))
                    {
                        47
                    } else {
                        slots[0x3d8 / 8] = 30_739;
                        if ((u_var3 as i32) == 0i32) {
                            49
                        } else {
                            45
                        }
                    }
                } else {
                    if (((0xff000000u64).wrapping_shr((u_var11 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        47
                    } else {
                        slots[0x3d8 / 8] = 30_739;
                        if ((u_var3 as i32) == 0i32) {
                            49
                        } else {
                            slots[0x3e0 / 8] = 30_204;
                            50
                        }
                    }
                }
            }
            // LAB_06d6653d
            45 => {
                if (((0x3efu64).wrapping_shr((u_var11 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    55
                } else {
                    46
                }
            }
            // LAB_06d6654d
            46 => {
                pc_var10 = 30_204;
                56
            }
            // LAB_06d64840
            47 => {
                slots[0x3d8 / 8] = 30_740;
                if ((u_var3 as i32) == 0i32) {
                    49
                } else {
                    48
                }
            }
            // LAB_06d64854
            48 => {
                if ((u_var2 as i32) == 0i32) {
                    54
                } else {
                    53
                }
            }
            // LAB_06d65e90
            49 => {
                if (((u_var1 as i32) & 0x1fi32) != 1i32) {
                    48
                } else {
                    slots[0x3e0 / 8] = 30_203;
                    57
                }
            }
            // LAB_06d6487e
            50 => {
                slots[0x3e8 / 8] = 30_376;
                slots[0x3f0 / 8] = 31_259;
                51
            }
            // LAB_06d64894
            51 => {
                slots[0x3f8 / 8] = 31_057;
                slots[0x400 / 8] = 31_255;
                52
            }
            // LAB_06d648aa
            52 => {
                slots[0x408 / 8] = 31_148;
                60
            }
            // LAB_06d6485d
            53 => {
                if ((u_var2 as i32) == 1i32) {
                    45
                } else {
                    55
                }
            }
            // LAB_06d658f6
            54 => {
                if (((0xff000000u64).wrapping_shr((u_var11 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    46
                } else {
                    55
                }
            }
            // LAB_06d64867
            55 => {
                pc_var10 = 30_205;
                56
            }
            // LAB_06d6486e
            56 => {
                slots[0x3e0 / 8] = pc_var10;
                if ((u_var3 as i32) != 0i32) {
                    50
                } else {
                    if (((u_var1 as i32) & 0x1fi32) != 2i32) {
                        57
                    } else {
                        slots[0x3e8 / 8] = 30_378;
                        slots[0x3f0 / 8] = 31_260;
                        if (((u_var1 as i32) & 0x1fi32) == 0i32) {
                            58
                        } else {
                            slots[0x3f8 / 8] = 31_058;
                            slots[0x400 / 8] = 31_255;
                            if ((u_var2 as i32) != 0i32) {
                                if (((u_var2 as i32) != 1i32)
                                    || (((0x808000fu64).wrapping_shr((u_var11 & 0x1fu32) as u32)
                                        & 1u64)
                                        == 0u64))
                                {
                                    59
                                } else {
                                    52
                                }
                            } else {
                                if (((0xff000000u64).wrapping_shr((u_var11 & 0x1fu32) as u32)
                                    & 1u64)
                                    != 0u64)
                                {
                                    52
                                } else {
                                    59
                                }
                            }
                        }
                    }
                }
            }
            // LAB_06d660f7
            57 => {
                slots[0x3e8 / 8] = 30_376;
                slots[0x3f0 / 8] = 31_259;
                if (((u_var1 as i32) & 0x1fi32) == 0i32) {
                    58
                } else {
                    51
                }
            }
            // LAB_06d65edb
            58 => {
                slots[0x3f8 / 8] = 31_056;
                slots[0x400 / 8] = 31_254;
                52
            }
            // LAB_06d66154
            59 => {
                slots[0x408 / 8] = 31_147;
                60
            }
            60 => {
                if (((u_var2 as i32) == 0i32)
                    && (((0x1f000000u64).wrapping_shr((u_var11 & 0x1fu32) as u32) & 1u64) != 0u64))
                {
                    slots[0x410 / 8] = 30_673;
                    slots[0x418 / 8] = 30_285;
                    if ((u_var3 as i32) != 0i32) {
                        61
                    } else {
                        66
                    }
                } else {
                    slots[0x410 / 8] = 30_674;
                    slots[0x418 / 8] = 30_284;
                    if ((u_var3 as i32) == 0i32) {
                        66
                    } else {
                        61
                    }
                }
            }
            // LAB_06d64c42
            61 => {
                slots[0x420 / 8] = 30_625;
                62
            }
            // LAB_06d64c4d
            62 => {
                if ((u_var2 as i32) == 1i32) {
                    69
                } else {
                    if ((u_var2 as i32) != 2i32) {
                        63
                    } else {
                        64
                    }
                }
            }
            // LAB_06d64c61
            63 => {
                slots[0x428 / 8] = 30_547;
                72
            }
            // LAB_06d661bd
            64 => {
                pc_var10 = 30_549;
                b_var15 =
                    (((0xfe6u64).wrapping_shr(((b_var4 as i32) & 0x1fi32) as u32) & 1u64) == 0u64);
                if b_var15 {
                    pc_var10 = 30_547;
                    65
                } else {
                    65
                }
            }
            65 => {
                slots[0x428 / 8] = pc_var10;
                if b_var15 {
                    72
                } else {
                    pc_var10 = 30_870;
                    73
                }
            }
            // LAB_06d648f5
            66 => {
                if (((u_var1 as i32) & 0x1fi32) != 2i32) {
                    61
                } else {
                    if ((u_var2 as i32) == 0i32) {
                        u_var7 = (u_var11 & 0x1fu32);
                        if (u_var7 == 0x1du32) {
                            slots[0x420 / 8] = 30_621;
                            63
                        } else {
                            if (((0x3000000u64).wrapping_shr((u_var7) as u32) & 1u64) == 0u64) {
                                if (((0x1c000000u64).wrapping_shr((u_var7) as u32) & 1u64) == 0u64)
                                {
                                    if (((0xc0000000u64).wrapping_shr((u_var7) as u32) & 1u64)
                                        == 0u64)
                                    {
                                        68
                                    } else {
                                        67
                                    }
                                } else {
                                    slots[0x420 / 8] = 30_620;
                                    63
                                }
                            } else {
                                slots[0x420 / 8] = 30_619;
                                63
                            }
                        }
                    } else {
                        if ((u_var2 as i32) != 1i32) {
                            if ((u_var2 as i32) != 2i32) {
                                68
                            } else {
                                u_var7 = (u_var11 & 0x1fu32);
                                if (u_var7 == 10u32) {
                                    slots[0x420 / 8] = 30_616;
                                    64
                                } else {
                                    if (u_var7 == 11u32) {
                                        slots[0x420 / 8] = 30_617;
                                        64
                                    } else {
                                        if (u_var7 == 6u32) {
                                            slots[0x420 / 8] = 30_615;
                                            64
                                        } else {
                                            if (((0x3a0u64).wrapping_shr((u_var7) as u32) & 1u64)
                                                == 0u64)
                                            {
                                                68
                                            } else {
                                                slots[0x420 / 8] = 30_614;
                                                64
                                            }
                                        }
                                    }
                                }
                            }
                        } else {
                            u_var7 = (u_var11 & 0x1fu32);
                            if (u_var7 == 3u32) {
                                slots[0x420 / 8] = 30_624;
                                69
                            } else {
                                if (u_var7 == 10u32) {
                                    slots[0x420 / 8] = 30_610;
                                    69
                                } else {
                                    if (u_var7 == 0x1cu32) {
                                        slots[0x420 / 8] = 30_618;
                                        69
                                    } else {
                                        if (u_var7 == 0x1fu32) {
                                            slots[0x420 / 8] = 30_613;
                                            69
                                        } else {
                                            if (((6u64).wrapping_shr((u_var7) as u32) & 1u64)
                                                == 0u64)
                                            {
                                                if (((0x3e0u64).wrapping_shr((u_var7) as u32)
                                                    & 1u64)
                                                    == 0u64)
                                                {
                                                    if (((0x8f800u64)
                                                        .wrapping_shr((u_var7) as u32)
                                                        & 1u64)
                                                        == 0u64)
                                                    {
                                                        if (((0x9f00000u64)
                                                            .wrapping_shr((u_var7) as u32)
                                                            & 1u64)
                                                            == 0u64)
                                                        {
                                                            if (((u_var12 as i32) & 0x1fi32)
                                                                == 0i32)
                                                            {
                                                                67
                                                            } else {
                                                                68
                                                            }
                                                        } else {
                                                            slots[0x420 / 8] = 30_609;
                                                            69
                                                        }
                                                    } else {
                                                        slots[0x420 / 8] = 30_611;
                                                        69
                                                    }
                                                } else {
                                                    slots[0x420 / 8] = 30_626;
                                                    69
                                                }
                                            } else {
                                                slots[0x420 / 8] = 30_623;
                                                69
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            // LAB_06d6494b
            67 => {
                slots[0x420 / 8] = 30_622;
                62
            }
            // LAB_06d66aa8
            68 => {
                slots[0x420 / 8] = 30_612;
                62
            }
            // LAB_06d66235
            69 => {
                if (((0x9f8fc00u64).wrapping_shr((u_var11 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    pc_var10 = 30_549;
                    if (((0xf0000000u64).wrapping_shr((((u_var11 & 0x1fu32) as i8) as i32) as u32)
                        & 1u64)
                        == 0u64)
                    {
                        pc_var10 = 30_547;
                        70
                    } else {
                        70
                    }
                } else {
                    slots[0x428 / 8] = 30_548;
                    71
                }
            }
            70 => {
                slots[0x428 / 8] = pc_var10;
                71
            }
            71 => {
                if (((0xf0000000u64).wrapping_shr((u_var11 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    72
                } else {
                    pc_var10 = 30_870;
                    73
                }
            }
            // LAB_06d64c6c
            72 => {
                pc_var10 = 30_869;
                73
            }
            73 => {
                slots[0x430 / 8] = pc_var10;
                u_var7 = (u_var12 as u32);
                if ((u_var3 as i32) == 0i32) {
                    if (((u_var1 as i32) & 0x1fi32) == 0i32) {
                        slots[0x438 / 8] = 30_925;
                        slots[0x440 / 8] = 30_866;
                        slots[0x448 / 8] = 30_965;
                        75
                    } else {
                        if (((u_var1 as i32) & 0x1fi32) != 2i32) {
                            74
                        } else {
                            slots[0x438 / 8] = 30_924;
                            slots[0x440 / 8] = 30_867;
                            slots[0x448 / 8] = 30_967;
                            if ((u_var2 as i32) == 1i32) {
                                if (((0x70000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32)
                                    & 1u64)
                                    != 0u64)
                                {
                                    90
                                } else {
                                    76
                                }
                            } else {
                                if (((u_var2 as i32) != 2i32)
                                    || (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                                        == 0u64))
                                {
                                    76
                                } else {
                                    90
                                }
                            }
                        }
                    }
                } else {
                    74
                }
            }
            // LAB_06d64dfc
            74 => {
                slots[0x438 / 8] = 30_923;
                slots[0x440 / 8] = 30_866;
                slots[0x448 / 8] = 30_966;
                75
            }
            // joined_r0x06d64cb5
            75 => {
                if ((u_var2 as i32) != 1i32) {
                    if (((u_var2 as i32) == 2i32)
                        && (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64))
                    {
                        slots[0x450 / 8] = 30_295;
                        77
                    } else {
                        76
                    }
                } else {
                    if (((0x70000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        76
                    } else {
                        slots[0x450 / 8] = 30_295;
                        77
                    }
                }
            }
            // LAB_06d64cc5
            76 => {
                slots[0x450 / 8] = 30_297;
                91
            }
            // LAB_06d64e47
            77 => {
                if ((u_var2 as i32) == 1i32) {
                    92
                } else {
                    78
                }
            }
            // LAB_06d64cda
            78 => {
                pc_var10 = 30_298;
                if (((u_var2 as i32) == 2i32)
                    && (((0xfe6u64).wrapping_shr(((b_var4 as i32) & 0x1fi32) as u32) & 1u64)
                        != 0u64))
                {
                    pc_var10 = 30_299;
                    79
                } else {
                    79
                }
            }
            79 => {
                slots[0x458 / 8] = pc_var10;
                if ((u_var3 as i32) != 0i32) {
                    94
                } else {
                    80
                }
            }
            // LAB_06d64d14
            80 => {
                if (((u_var1 as i32) & 0x1fi32) == 0i32) {
                    slots[0x460 / 8] = 31_246;
                    pc_var10 = 30_251;
                    slots[0x468 / 8] = 30_829;
                    84
                } else {
                    if (((u_var1 as i32) & 0x1fi32) == 2i32) {
                        if ((u_var2 as i32) == 1i32) {
                            if ((u_var7 & 0x1fu32) == 0x1cu32) {
                                slots[0x460 / 8] = 31_244;
                                83
                            } else {
                                if (((0xe0000400u64).wrapping_shr((u_var7 & 0x1fu32) as u32)
                                    & 1u64)
                                    == 0u64)
                                {
                                    81
                                } else {
                                    82
                                }
                            }
                        } else {
                            if ((u_var2 as i32) == 2i32) {
                                if (((0xbe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                                    != 0u64)
                                {
                                    slots[0x460 / 8] = 31_243;
                                    83
                                } else {
                                    if (((0x406u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                                        != 0u64)
                                    {
                                        82
                                    } else {
                                        81
                                    }
                                }
                            } else {
                                81
                            }
                        }
                    } else {
                        slots[0x460 / 8] = 31_245;
                        83
                    }
                }
            }
            // LAB_06d65a80
            81 => {
                slots[0x460 / 8] = 31_241;
                83
            }
            // LAB_06d6698e
            82 => {
                slots[0x460 / 8] = 31_242;
                83
            }
            // LAB_06d65a8b
            83 => {
                slots[0x468 / 8] = 30_830;
                pc_var10 = 30_252;
                84
            }
            84 => {
                slots[0x470 / 8] = pc_var10;
                if ((u_var2 as i32) == 1i32) {
                    95
                } else {
                    85
                }
            }
            // LAB_06d64d4f
            85 => {
                if ((u_var2 as i32) == 2i32) {
                    if (((0xc00u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        u_var13 = ((0x3e6i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                        88
                    } else {
                        87
                    }
                } else {
                    86
                }
            }
            // LAB_06d64d59
            86 => {
                slots[0x478 / 8] = 30_703;
                89
            }
            // LAB_06d64ec1
            87 => {
                slots[0x478 / 8] = 30_701;
                89
            }
            // joined_r0x06d6661a
            88 => {
                if ((u_var13 & 1u64) == 0u64) {
                    86
                } else {
                    slots[0x478 / 8] = 30_702;
                    89
                }
            }
            89 => {
                pc_var10 = 31_164;
                if (((u_var2 as i32) == 0i32)
                    && (((0x3f000000u64).wrapping_shr(((b_var4 as i32) & 0x1fi32) as u32) & 1u64)
                        != 0u64))
                {
                    pc_var10 = 31_165;
                    96
                } else {
                    96
                }
            }
            // LAB_06d65af2
            90 => {
                slots[0x450 / 8] = 30_296;
                91
            }
            // LAB_06d64cd0
            91 => {
                if ((u_var2 as i32) != 1i32) {
                    78
                } else {
                    92
                }
            }
            // LAB_06d64e51
            92 => {
                pc_var10 = 30_298;
                if (((0xf0000000u64).wrapping_shr(((b_var4 as i32) & 0x1fi32) as u32) & 1u64)
                    != 0u64)
                {
                    pc_var10 = 30_299;
                    93
                } else {
                    93
                }
            }
            93 => {
                slots[0x458 / 8] = pc_var10;
                if ((u_var3 as i32) == 0i32) {
                    80
                } else {
                    94
                }
            }
            // LAB_06d64e85
            94 => {
                slots[0x460 / 8] = 31_245;
                slots[0x468 / 8] = 30_830;
                slots[0x470 / 8] = 30_252;
                if ((u_var2 as i32) != 1i32) {
                    85
                } else {
                    95
                }
            }
            // LAB_06d64eb3
            95 => {
                u_var8 = (u_var7 & 0x1fu32);
                if (u_var8 == 0x1fu32) {
                    87
                } else {
                    if (((0x9f8ffe0u64).wrapping_shr((u_var8) as u32) & 1u64) == 0u64) {
                        u_var13 = ((0x70000000i64).wrapping_shr((u_var8) as u32) as u64);
                        88
                    } else {
                        slots[0x478 / 8] = 30_704;
                        pc_var10 = 31_164;
                        96
                    }
                }
            }
            96 => {
                slots[0x480 / 8] = pc_var10;
                if (((u_var3 as i32) == 0i32) && (((u_var1 as i32) & 0x1fi32) == 2i32)) {
                    slots[0x488 / 8] = 30_432;
                    if ((u_var2 as i32) != 1i32) {
                        if ((u_var2 as i32) == 2i32) {
                            u_var13 = ((0xfe6i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                            131
                        } else {
                            97
                        }
                    } else {
                        u_var8 = (u_var7 & 0x1fu32);
                        if (((0x9f8f800u64).wrapping_shr((u_var8) as u32) & 1u64) == 0u64) {
                            u_var13 = ((0xf0000000i64).wrapping_shr((u_var8) as u32) as u64);
                            131
                        } else {
                            slots[0x490 / 8] = 31_199;
                            pc_var10 = 30_960;
                            if (((0x70000000u64).wrapping_shr(((u_var8 as i8) as i32) as u32)
                                & 1u64)
                                == 0u64)
                            {
                                pc_var10 = 30_959;
                                132
                            } else {
                                132
                            }
                        }
                    }
                } else {
                    slots[0x488 / 8] = 30_431;
                    97
                }
            }
            // LAB_06d64ee3
            97 => {
                slots[0x490 / 8] = 31_198;
                98
            }
            // LAB_06d64eee
            98 => {
                if ((u_var2 as i32) == 1i32) {
                    pc_var10 = 30_959;
                    if (((0x70000000u64).wrapping_shr(((b_var4 as i32) & 0x1fi32) as u32) & 1u64)
                        != 0u64)
                    {
                        pc_var10 = 30_960;
                        99
                    } else {
                        99
                    }
                } else {
                    if ((u_var2 as i32) == 2i32) {
                        pc_var10 = 30_959;
                        if (((6u64).wrapping_shr((((u_var7 & 0x1fu32) as i8) as i32) as u32)
                            & 1u64)
                            != 0u64)
                        {
                            pc_var10 = 30_960;
                            100
                        } else {
                            100
                        }
                    } else {
                        slots[0x498 / 8] = 30_959;
                        if (((u_var3 as i32) == 0i32) && (((u_var1 as i32) & 0x1fi32) == 0i32)) {
                            136
                        } else {
                            101
                        }
                    }
                }
            }
            99 => {
                slots[0x498 / 8] = pc_var10;
                if ((u_var3 as i32) == 0i32) {
                    133
                } else {
                    134
                }
            }
            100 => {
                slots[0x498 / 8] = pc_var10;
                if (((u_var3 as i32) == 0i32) && (((u_var1 as i32) & 0x1fi32) == 0i32)) {
                    136
                } else {
                    u_var13 = ((0xfe6i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                    135
                }
            }
            // LAB_06d64f16
            101 => {
                slots[0x4a0 / 8] = 30_872;
                102
            }
            // joined_r0x06d64f24
            102 => {
                if (((u_var3 as i32) == 0i32) && (((u_var1 as i32) & 0x1fi32) == 0i32)) {
                    103
                } else {
                    if ((u_var2 as i32) == 1i32) {
                        105
                    } else {
                        if (((u_var2 as i32) != 2i32)
                            || (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64))
                        {
                            106
                        } else {
                            104
                        }
                    }
                }
            }
            // LAB_06d660aa
            103 => {
                slots[0x4a8 / 8] = 30_885;
                137
            }
            // LAB_06d667c5
            104 => {
                slots[0x4a8 / 8] = 30_886;
                108
            }
            // LAB_06d667e2
            105 => {
                if ((u_var7 & 0x1fu32) == 0x1cu32) {
                    107
                } else {
                    if (((0x60000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        104
                    } else {
                        106
                    }
                }
            }
            // LAB_06d64f3e
            106 => {
                slots[0x4a8 / 8] = 30_885;
                108
            }
            // LAB_06d65de2
            107 => {
                slots[0x4a8 / 8] = 30_887;
                108
            }
            108 => {
                if (((u_var3 as i32) == 0i32) && (((u_var1 as i32) & 0x1fi32) == 0i32)) {
                    137
                } else {
                    if ((u_var2 as i32) != 1i32) {
                        slots[0x4b0 / 8] = 30_952;
                        if ((u_var3 as i32) == 0i32) {
                            if (((u_var1 as i32) & 0x1fi32) != 0i32) {
                                slots[0x4b8 / 8] = 30_954;
                                113
                            } else {
                                138
                            }
                        } else {
                            slots[0x4b8 / 8] = 30_954;
                            109
                        }
                    } else {
                        pc_var10 = 30_953;
                        u_var13 = ((0x10000000i64)
                            .wrapping_shr((((u_var7 & 0x1fu32) as i8) as i32) as u32)
                            as u64);
                        if ((u_var13 & 1u64) == 0u64) {
                            pc_var10 = 30_952;
                            111
                        } else {
                            111
                        }
                    }
                }
            }
            // LAB_06d64f7b
            109 => {
                if ((u_var2 as i32) == 2i32) {
                    if (((0xfe6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        slots[0x4c0 / 8] = 30_944;
                        if ((u_var3 as i32) == 0i32) {
                            116
                        } else {
                            110
                        }
                    } else {
                        slots[0x4c0 / 8] = 30_945;
                        if (((u_var3 as i32) == 0i32) && (((u_var1 as i32) & 0x1fi32) == 0i32)) {
                            140
                        } else {
                            110
                        }
                    }
                } else {
                    slots[0x4c0 / 8] = 30_944;
                    if ((u_var3 as i32) == 0i32) {
                        116
                    } else {
                        140
                    }
                }
            }
            // LAB_06d662b9
            110 => {
                if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    118
                } else {
                    140
                }
            }
            111 => {
                slots[0x4b0 / 8] = pc_var10;
                if ((u_var3 as i32) == 0i32) {
                    if (((u_var1 as i32) & 0x1fi32) == 0i32) {
                        138
                    } else {
                        pc_var10 = 30_955;
                        if ((u_var13 & 1u64) == 0u64) {
                            pc_var10 = 30_954;
                            112
                        } else {
                            112
                        }
                    }
                } else {
                    if ((u_var13 & 1u64) == 0u64) {
                        slots[0x4b8 / 8] = 30_954;
                        114
                    } else {
                        slots[0x4b8 / 8] = 30_955;
                        if (((0xe0000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                            == 0u64)
                        {
                            slots[0x4c0 / 8] = 30_944;
                            117
                        } else {
                            slots[0x4c0 / 8] = 30_945;
                            117
                        }
                    }
                }
            }
            112 => {
                slots[0x4b8 / 8] = pc_var10;
                113
            }
            // LAB_06d6542a
            113 => {
                if (((u_var1 as i32) & 0x1fi32) != 0i32) {
                    if ((u_var2 as i32) != 1i32) {
                        109
                    } else {
                        114
                    }
                } else {
                    139
                }
            }
            // LAB_06d6543e
            114 => {
                if (((0xe0000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x4c0 / 8] = 30_944;
                    115
                } else {
                    slots[0x4c0 / 8] = 30_945;
                    115
                }
            }
            115 => {
                if ((u_var3 as i32) == 0i32) {
                    116
                } else {
                    117
                }
            }
            // LAB_06d65468
            116 => {
                if (((u_var1 as i32) & 0x1fi32) != 0i32) {
                    if ((u_var2 as i32) == 1i32) {
                        117
                    } else {
                        if ((u_var2 as i32) == 2i32) {
                            110
                        } else {
                            140
                        }
                    }
                } else {
                    140
                }
            }
            // LAB_06d65483
            117 => {
                if (((0x60000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    140
                } else {
                    118
                }
            }
            // LAB_06d65492
            118 => {
                slots[0x4c8 / 8] = 30_948;
                if ((u_var2 as i32) == 1i32) {
                    141
                } else {
                    119
                }
            }
            // LAB_06d64fae
            119 => {
                if ((u_var2 as i32) != 2i32) {
                    slots[0x4d0 / 8] = 30_881;
                    slots[0x4d8 / 8] = 30_523;
                    if ((u_var2 as i32) != 0i32) {
                        123
                    } else {
                        pc_var10 = 31_236;
                        if (((0xff000000u64).wrapping_shr(((b_var4 as i32) & 0x1fi32) as u32)
                            & 1u64)
                            != 0u64)
                        {
                            pc_var10 = 31_237;
                            120
                        } else {
                            120
                        }
                    }
                } else {
                    if (((0xfe6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        slots[0x4d0 / 8] = 30_881;
                        slots[0x4d8 / 8] = 30_523;
                        123
                    } else {
                        slots[0x4d0 / 8] = 30_882;
                        122
                    }
                }
            }
            120 => {
                slots[0x4e0 / 8] = pc_var10;
                if ((u_var3 as i32) == 0i32) {
                    if (((u_var1 as i32) & 0x1fi32) == 2i32) {
                        124
                    } else {
                        126
                    }
                } else {
                    slots[0x4e8 / 8] = 31_181;
                    121
                }
            }
            // LAB_06d65051
            121 => {
                pc_var10 = 30_189;
                147
            }
            // LAB_06d65b78
            122 => {
                slots[0x4d8 / 8] = 30_525;
                if ((u_var2 as i32) == 1i32) {
                    143
                } else {
                    123
                }
            }
            // LAB_06d65b89
            123 => {
                slots[0x4e0 / 8] = 31_236;
                if ((u_var3 as i32) == 0i32) {
                    if (((u_var1 as i32) & 0x1fi32) == 2i32) {
                        if ((u_var2 as i32) == 2i32) {
                            pc_var10 = 31_181;
                            if (((0xfe6u64).wrapping_shr(((b_var4 as i32) & 0x1fi32) as u32)
                                & 1u64)
                                != 0u64)
                            {
                                pc_var10 = 31_179;
                                149
                            } else {
                                149
                            }
                        } else {
                            124
                        }
                    } else {
                        if ((u_var2 as i32) == 1i32) {
                            148
                        } else {
                            125
                        }
                    }
                } else {
                    125
                }
            }
            // LAB_06d668c0
            124 => {
                pc_var10 = 31_181;
                149
            }
            125 => {
                if (((u_var2 as i32) != 2i32)
                    || (((0xfe6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64))
                {
                    126
                } else {
                    slots[0x4e8 / 8] = 31_180;
                    if ((u_var3 as i32) == 0i32) {
                        if (((u_var1 as i32) & 0x1fi32) == 2i32) {
                            150
                        } else {
                            127
                        }
                    } else {
                        slots[0x4f0 / 8] = 30_188;
                        128
                    }
                }
            }
            // LAB_06d6501c
            126 => {
                slots[0x4e8 / 8] = 31_181;
                if (((u_var3 as i32) == 0i32) && (((u_var1 as i32) & 0x1fi32) == 2i32)) {
                    150
                } else {
                    if ((u_var2 as i32) == 1i32) {
                        145
                    } else {
                        if ((u_var2 as i32) == 2i32) {
                            127
                        } else {
                            121
                        }
                    }
                }
            }
            // LAB_06d668a1
            127 => {
                if (((0xfe6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    146
                } else {
                    121
                }
            }
            // LAB_06d65068
            128 => {
                slots[0x4f8 / 8] = 31_256;
                if ((u_var2 as i32) != 1i32) {
                    152
                } else {
                    129
                }
            }
            // LAB_06d65d55
            129 => {
                if ((u_var7 & 0x1fu32) != 0x1fu32) {
                    152
                } else {
                    slots[0x500 / 8] = 31_204;
                    slots[0x508 / 8] = 31_205;
                    slots[0x510 / 8] = 31_015;
                    slots[0x518 / 8] = 30_212;
                    130
                }
            }
            // LAB_06d650b3
            130 => {
                slots[0x520 / 8] = 30_545;
                pc_var10 = 31_142;
                slots[0x528 / 8] = 30_935;
                155
            }
            // joined_r0x06d64dda
            131 => {
                if ((u_var13 & 1u64) == 0u64) {
                    97
                } else {
                    slots[0x490 / 8] = 31_200;
                    98
                }
            }
            132 => {
                slots[0x498 / 8] = pc_var10;
                133
            }
            // LAB_06d66516
            133 => {
                if (((u_var1 as i32) & 0x1fi32) != 0i32) {
                    134
                } else {
                    136
                }
            }
            // joined_r0x06d65dcc
            134 => {
                if ((u_var7 & 0x1fu32) != 0x1cu32) {
                    u_var13 = ((0x60000000i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                    135
                } else {
                    slots[0x4a0 / 8] = 30_874;
                    if ((u_var3 as i32) != 0i32) {
                        107
                    } else {
                        if (((u_var1 as i32) & 0x1fi32) != 0i32) {
                            105
                        } else {
                            103
                        }
                    }
                }
            }
            // joined_r0x06d66086
            135 => {
                if ((u_var13 & 1u64) == 0u64) {
                    101
                } else {
                    slots[0x4a0 / 8] = 30_873;
                    102
                }
            }
            // LAB_06d6634a
            136 => {
                slots[0x4a0 / 8] = 30_872;
                slots[0x4a8 / 8] = 30_885;
                137
            }
            // LAB_06d65e10
            137 => {
                slots[0x4b0 / 8] = 30_952;
                138
            }
            // LAB_06d65e1b
            138 => {
                slots[0x4b8 / 8] = 30_954;
                139
            }
            // LAB_06d65e26
            139 => {
                slots[0x4c0 / 8] = 30_944;
                140
            }
            // LAB_06d64f99
            140 => {
                slots[0x4c8 / 8] = 30_947;
                if ((u_var2 as i32) != 1i32) {
                    119
                } else {
                    141
                }
            }
            // LAB_06d654a7
            141 => {
                u_var8 = (u_var7 & 0x1fu32);
                pc_var10 = 30_882;
                if (((0xf9f8fc00u64).wrapping_shr(((u_var8 as i8) as i32) as u32) & 1u64) == 0u64) {
                    pc_var10 = 30_881;
                    142
                } else {
                    142
                }
            }
            142 => {
                slots[0x4d0 / 8] = pc_var10;
                if (((0x19f8fc00u64).wrapping_shr((u_var8) as u32) & 1u64) == 0u64) {
                    if (((0xe0000000u64).wrapping_shr((u_var8) as u32) & 1u64) == 0u64) {
                        slots[0x4d8 / 8] = 30_523;
                        143
                    } else {
                        122
                    }
                } else {
                    slots[0x4d8 / 8] = 30_524;
                    143
                }
            }
            // LAB_06d654ed
            143 => {
                pc_var10 = 31_236;
                if (((0x3efu64).wrapping_shr((((u_var7 & 0x1fu32) as i8) as i32) as u32) & 1u64)
                    != 0u64)
                {
                    pc_var10 = 31_237;
                    144
                } else {
                    144
                }
            }
            144 => {
                slots[0x4e0 / 8] = pc_var10;
                if ((u_var3 as i32) == 0i32) {
                    if (((u_var1 as i32) & 0x1fi32) == 2i32) {
                        pc_var10 = 31_179;
                        if (((0xf9f8fc00u64).wrapping_shr(((b_var4 as i32) & 0x1fi32) as u32)
                            & 1u64)
                            == 0u64)
                        {
                            pc_var10 = 31_181;
                            149
                        } else {
                            149
                        }
                    } else {
                        148
                    }
                } else {
                    if (((0xe0000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        slots[0x4e8 / 8] = 31_181;
                        145
                    } else {
                        slots[0x4e8 / 8] = 31_180;
                        145
                    }
                }
            }
            // LAB_06d66842
            145 => {
                if (((0xf9f8ffe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    121
                } else {
                    146
                }
            }
            // LAB_06d66852
            146 => {
                pc_var10 = 30_188;
                147
            }
            // LAB_06d65058
            147 => {
                slots[0x4f0 / 8] = pc_var10;
                if ((u_var3 as i32) != 0i32) {
                    128
                } else {
                    151
                }
            }
            // LAB_06d6680c
            148 => {
                if (((0xe0000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    126
                } else {
                    slots[0x4e8 / 8] = 31_180;
                    if (((u_var1 as i32) & 0x1fi32) != 2i32) {
                        145
                    } else {
                        150
                    }
                }
            }
            // LAB_06d65551
            149 => {
                slots[0x4e8 / 8] = pc_var10;
                150
            }
            // LAB_06d65558
            150 => {
                slots[0x4f0 / 8] = 30_189;
                151
            }
            151 => {
                if (((u_var1 as i32) & 0x1fi32) != 1i32) {
                    128
                } else {
                    if ((u_var2 as i32) == 1i32) {
                        if (((0x9f8ffe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64)
                        {
                            slots[0x4f8 / 8] = 31_256;
                            129
                        } else {
                            slots[0x4f8 / 8] = 31_258;
                            129
                        }
                    } else {
                        slots[0x4f8 / 8] = 31_256;
                        152
                    }
                }
            }
            // LAB_06d6507d
            152 => {
                slots[0x500 / 8] = 31_203;
                slots[0x508 / 8] = 31_206;
                slots[0x510 / 8] = 31_016;
                slots[0x518 / 8] = 30_213;
                if ((u_var2 as i32) != 2i32) {
                    130
                } else {
                    b_var6 = (((b_var4 as i32) & 0x1fi32) as u8);
                    pc_var10 = 30_545;
                    if (((0xfe0u64).wrapping_shr((b_var6 as i32) as u32) & 1u64) != 0u64) {
                        pc_var10 = 30_546;
                        153
                    } else {
                        153
                    }
                }
            }
            153 => {
                slots[0x520 / 8] = pc_var10;
                pc_var10 = 30_936;
                if (((0x3e0u64).wrapping_shr((b_var6 as i32) as u32) & 1u64) == 0u64) {
                    pc_var10 = 30_935;
                    154
                } else {
                    154
                }
            }
            154 => {
                slots[0x528 / 8] = pc_var10;
                pc_var10 = 31_143;
                if (((0xbe0u64).wrapping_shr((b_var6 as i32) as u32) & 1u64) == 0u64) {
                    pc_var10 = 31_142;
                    155
                } else {
                    155
                }
            }
            155 => {
                slots[0x530 / 8] = pc_var10;
                if ((u_var3 as i32) == 0i32) {
                    u_var12 = (((u_var1 as i32) & 0x1fi32) as u16);
                    if (((u_var1 as i32) & 0x1fi32) != 2i32) {
                        slots[0x538 / 8] = 31_207;
                        if ((u_var12 as i32) == 0i32) {
                            180
                        } else {
                            slots[0x540 / 8] = 30_605;
                            156
                        }
                    } else {
                        if ((u_var2 as i32) == 2i32) {
                            pc_var10 = 31_208;
                            if (((0xc00u64).wrapping_shr(((b_var4 as i32) & 0x1fi32) as u32)
                                & 1u64)
                                == 0u64)
                            {
                                pc_var10 = 31_207;
                                182
                            } else {
                                182
                            }
                        } else {
                            slots[0x538 / 8] = 31_207;
                            if ((u_var12 as i32) == 0i32) {
                                180
                            } else {
                                if ((u_var2 as i32) == 0i32) {
                                    u_var13 = ((0xe0000000i64)
                                        .wrapping_shr((u_var7 & 0x1fu32) as u32)
                                        as u64);
                                    184
                                } else {
                                    if ((u_var2 as i32) == 1i32) {
                                        if (((0xf9f8ffefu64)
                                            .wrapping_shr((u_var7 & 0x1fu32) as u32)
                                            & 1u64)
                                            != 0u64)
                                        {
                                            185
                                        } else {
                                            181
                                        }
                                    } else {
                                        if ((u_var2 as i32) == 2i32) {
                                            183
                                        } else {
                                            181
                                        }
                                    }
                                }
                            }
                        }
                    }
                } else {
                    slots[0x538 / 8] = 31_207;
                    slots[0x540 / 8] = 30_605;
                    156
                }
            }
            // LAB_06d655ad
            156 => {
                slots[0x548 / 8] = 30_187;
                if ((u_var2 as i32) == 1i32) {
                    187
                } else {
                    157
                }
            }
            // LAB_06d655be
            157 => {
                slots[0x550 / 8] = 30_643;
                if ((u_var2 as i32) != 0i32) {
                    slots[0x558 / 8] = 30_302;
                    if ((u_var2 as i32) != 2i32) {
                        slots[0x560 / 8] = 30_475;
                        159
                    } else {
                        if (((0xfe6u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) != 0u64) {
                            190
                        } else {
                            slots[0x560 / 8] = 30_475;
                            slots[0x568 / 8] = 31_022;
                            191
                        }
                    }
                } else {
                    slots[0x560 / 8] = 30_475;
                    pc_var10 = 30_302;
                    if (((0xff000000u64).wrapping_shr(((b_var4 as i32) & 0x1fi32) as u32) & 1u64)
                        != 0u64)
                    {
                        pc_var10 = 30_303;
                        158
                    } else {
                        158
                    }
                }
            }
            158 => {
                slots[0x558 / 8] = pc_var10;
                159
            }
            // LAB_06d65608
            159 => {
                slots[0x568 / 8] = 31_022;
                if ((u_var2 as i32) != 0i32) {
                    slots[0x570 / 8] = 31_279;
                    192
                } else {
                    if (((0x1f000000u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        slots[0x570 / 8] = 31_279;
                        slots[0x578 / 8] = 30_551;
                        160
                    } else {
                        slots[0x570 / 8] = 31_278;
                        slots[0x578 / 8] = 30_551;
                        160
                    }
                }
            }
            // LAB_06d65647
            160 => {
                u_var13 = ((0xff000000i64).wrapping_shr((u_var9 & 0x1fu32) as u32) as u64);
                161
            }
            // joined_r0x06d65656
            161 => {
                if ((u_var13 & 1u64) == 0u64) {
                    162
                } else {
                    slots[0x580 / 8] = 30_921;
                    163
                }
            }
            // LAB_06d6565c
            162 => {
                slots[0x580 / 8] = 30_922;
                163
            }
            163 => {
                if ((u_var2 as i32) != 1i32) {
                    196
                } else {
                    164
                }
            }
            // LAB_06d65235
            164 => {
                if ((u_var9 & 0x1fu32) == 0x14u32) {
                    slots[0x588 / 8] = 30_896;
                    slots[0x590 / 8] = 30_888;
                    165
                } else {
                    slots[0x588 / 8] = 30_895;
                    slots[0x590 / 8] = 30_888;
                    if (((0xe0000000u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        165
                    } else {
                        slots[0x598 / 8] = 30_481;
                        slots[0x5a0 / 8] = 31_116;
                        166
                    }
                }
            }
            // LAB_06d66436
            165 => {
                slots[0x598 / 8] = 30_482;
                slots[0x5a0 / 8] = 31_116;
                166
            }
            166 => {
                u_var7 = (u_var9 & 0x1fu32);
                pc_var10 = 30_287;
                if (((0xf0000000u64).wrapping_shr(((u_var7 as i8) as i32) as u32) & 1u64) != 0u64) {
                    pc_var10 = 30_286;
                    167
                } else {
                    167
                }
            }
            167 => {
                slots[0x5a8 / 8] = pc_var10;
                if (((0x3e8u64).wrapping_shr((u_var7) as u32) & 1u64) == 0u64) {
                    if (((7u64).wrapping_shr((u_var7) as u32) & 1u64) != 0u64) {
                        197
                    } else {
                        if (u_var7 == 10u32) {
                            198
                        } else {
                            203
                        }
                    }
                } else {
                    slots[0x5b0 / 8] = 31_107;
                    if (((0x9f8fc00u64).wrapping_shr((u_var7) as u32) & 1u64) == 0u64) {
                        207
                    } else {
                        168
                    }
                }
            }
            // LAB_06d652d5
            168 => {
                slots[0x5b8 / 8] = 31_095;
                169
            }
            // LAB_06d652e0
            169 => {
                slots[0x5c0 / 8] = 31_127;
                if ((u_var3 as i32) == 0i32) {
                    173
                } else {
                    170
                }
            }
            // LAB_06d652f4
            170 => {
                slots[0x5c8 / 8] = 30_978;
                if ((u_var2 as i32) != 1i32) {
                    174
                } else {
                    171
                }
            }
            // LAB_06d6530c
            171 => {
                if ((u_var9 & 0x1fu32) != 0x1cu32) {
                    if (((0x60000000u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        slots[0x5d0 / 8] = 30_979;
                        172
                    } else {
                        175
                    }
                } else {
                    slots[0x5d0 / 8] = 30_980;
                    172
                }
            }
            // LAB_06d65325
            172 => {
                if (((7u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    211
                } else {
                    if ((u_var9 & 0x1fu32) == 3u32) {
                        212
                    } else {
                        176
                    }
                }
            }
            // LAB_06d659d0
            173 => {
                if (((u_var1 as i32) & 0x1fi32) != 2i32) {
                    170
                } else {
                    slots[0x5c8 / 8] = 30_977;
                    if ((u_var2 as i32) == 1i32) {
                        171
                    } else {
                        174
                    }
                }
            }
            // LAB_06d659f7
            174 => {
                if ((u_var2 as i32) == 2i32) {
                    if (((0x3e6u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        175
                    } else {
                        slots[0x5d0 / 8] = 30_979;
                        176
                    }
                } else {
                    slots[0x5d0 / 8] = 30_981;
                    if ((u_var2 as i32) == 0i32) {
                        210
                    } else {
                        176
                    }
                }
            }
            // LAB_06d664a0
            175 => {
                slots[0x5d0 / 8] = 30_981;
                if ((u_var2 as i32) == 1i32) {
                    172
                } else {
                    176
                }
            }
            // LAB_06d65340
            176 => {
                slots[0x5d8 / 8] = 30_292;
                177
            }
            // LAB_06d6534b
            177 => {
                if ((u_var2 as i32) != 0i32) {
                    213
                } else {
                    178
                }
            }
            // LAB_06d65354
            178 => {
                if (((0xc0000000u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    214
                } else {
                    if (((0x3f000000u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        215
                    } else {
                        179
                    }
                }
            }
            // LAB_06d65379
            179 => {
                slots[0x5e0 / 8] = 30_798;
                216
            }
            // LAB_06d6619d
            180 => {
                slots[0x540 / 8] = 30_604;
                156
            }
            // LAB_06d65133
            181 => {
                slots[0x540 / 8] = 30_604;
                186
            }
            182 => {
                slots[0x538 / 8] = pc_var10;
                if ((u_var12 as i32) == 0i32) {
                    180
                } else {
                    183
                }
            }
            // LAB_06d666e5
            183 => {
                u_var13 = ((0xfe6i64).wrapping_shr((u_var9 & 0x1fu32) as u32) as u64);
                184
            }
            // joined_r0x06d666f4
            184 => {
                if ((u_var13 & 1u64) == 0u64) {
                    181
                } else {
                    185
                }
            }
            // LAB_06d666fa
            185 => {
                slots[0x540 / 8] = 30_606;
                186
            }
            186 => {
                slots[0x548 / 8] = 30_186;
                if ((u_var2 as i32) != 1i32) {
                    157
                } else {
                    187
                }
            }
            // LAB_06d65160
            187 => {
                s_var5 = ((u_var9 & 0x1fu32) as i8);
                pc_var10 = 30_643;
                if (((0x8080000u64).wrapping_shr((s_var5 as i32) as u32) & 1u64) != 0u64) {
                    pc_var10 = 30_644;
                    188
                } else {
                    188
                }
            }
            188 => {
                slots[0x550 / 8] = pc_var10;
                pc_var10 = 30_302;
                if (((0x3efu64).wrapping_shr((s_var5 as i32) as u32) & 1u64) != 0u64) {
                    pc_var10 = 30_303;
                    189
                } else {
                    189
                }
            }
            189 => {
                slots[0x558 / 8] = pc_var10;
                if (((0xf9f8fc00u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    190
                } else {
                    slots[0x560 / 8] = 30_475;
                    slots[0x568 / 8] = 31_022;
                    slots[0x570 / 8] = 31_279;
                    193
                }
            }
            // LAB_06d651c1
            190 => {
                slots[0x560 / 8] = 30_476;
                slots[0x568 / 8] = 31_023;
                191
            }
            // LAB_06d651d7
            191 => {
                slots[0x570 / 8] = 31_279;
                if ((u_var2 as i32) == 1i32) {
                    193
                } else {
                    192
                }
            }
            // LAB_06d65f7b
            192 => {
                slots[0x578 / 8] = 30_551;
                if ((u_var2 as i32) == 2i32) {
                    if (((0xc00u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        162
                    } else {
                        slots[0x580 / 8] = 30_920;
                        195
                    }
                } else {
                    if ((u_var2 as i32) == 0i32) {
                        160
                    } else {
                        162
                    }
                }
            }
            // LAB_06d651ec
            193 => {
                u_var7 = (u_var9 & 0x1fu32);
                pc_var10 = 30_551;
                if (((0x3e0u64).wrapping_shr(((u_var7 as i8) as i32) as u32) & 1u64) != 0u64) {
                    pc_var10 = 30_552;
                    194
                } else {
                    194
                }
            }
            194 => {
                slots[0x578 / 8] = pc_var10;
                if (u_var7 != 0x1fu32) {
                    u_var13 = ((15i64).wrapping_shr((u_var7) as u32) as u64);
                    161
                } else {
                    slots[0x580 / 8] = 30_920;
                    195
                }
            }
            // LAB_06d6522b
            195 => {
                if ((u_var2 as i32) == 1i32) {
                    164
                } else {
                    196
                }
            }
            // LAB_06d65671
            196 => {
                slots[0x588 / 8] = 30_895;
                if ((u_var2 as i32) == 2i32) {
                    pc_var10 = 30_888;
                    u_var7 = (u_var9 & 0x1fu32);
                    if (u_var7 == 5u32) {
                        pc_var10 = 30_889;
                        199
                    } else {
                        199
                    }
                } else {
                    slots[0x590 / 8] = 30_888;
                    slots[0x598 / 8] = 30_482;
                    slots[0x5a0 / 8] = 31_116;
                    slots[0x5a8 / 8] = 30_287;
                    if ((u_var2 as i32) != 0i32) {
                        203
                    } else {
                        if (((0xe0000000u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64)
                            == 0u64)
                        {
                            if (((0x1f000000u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64)
                                == 0u64)
                            {
                                203
                            } else {
                                198
                            }
                        } else {
                            197
                        }
                    }
                }
            }
            // LAB_06d65d00
            197 => {
                slots[0x5b0 / 8] = 31_106;
                204
            }
            // LAB_06d6596a
            198 => {
                slots[0x5b0 / 8] = 31_104;
                204
            }
            199 => {
                pc_var14 = 30_481;
                slots[0x590 / 8] = pc_var10;
                u_var13 = ((0xfe6i64).wrapping_shr(((u_var7 as i8) as i32) as u32) as u64);
                if ((u_var13 & 1u64) == 0u64) {
                    pc_var14 = 30_482;
                    200
                } else {
                    200
                }
            }
            200 => {
                slots[0x598 / 8] = pc_var14;
                if (((0xfe0u64).wrapping_shr((u_var7) as u32) & 1u64) == 0u64) {
                    slots[0x5a0 / 8] = 31_116;
                    201
                } else {
                    slots[0x5a0 / 8] = 31_115;
                    201
                }
            }
            201 => {
                pc_var10 = 30_287;
                if ((u_var13 & 1u64) != 0u64) {
                    pc_var10 = 30_286;
                    202
                } else {
                    202
                }
            }
            202 => {
                slots[0x5a8 / 8] = pc_var10;
                203
            }
            // LAB_06d65704
            203 => {
                slots[0x5b0 / 8] = 31_105;
                204
            }
            204 => {
                if ((u_var2 as i32) == 1i32) {
                    if (((0x9f8fc00u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        168
                    } else {
                        207
                    }
                } else {
                    if ((u_var2 as i32) == 2i32) {
                        pc_var10 = 31_097;
                        if (((0xfe6u64).wrapping_shr(((b_var4 as i32) & 0x1fi32) as u32) & 1u64)
                            != 0u64)
                        {
                            pc_var10 = 31_096;
                            205
                        } else {
                            205
                        }
                    } else {
                        206
                    }
                }
            }
            205 => {
                slots[0x5b8 / 8] = pc_var10;
                169
            }
            // LAB_06d65723
            206 => {
                pc_var10 = 31_097;
                208
            }
            // LAB_06d65994
            207 => {
                pc_var10 = 31_096;
                if (((0xf0000000u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    206
                } else {
                    208
                }
            }
            208 => {
                slots[0x5b8 / 8] = pc_var10;
                if ((u_var2 as i32) != 0i32) {
                    169
                } else {
                    pc_var10 = 31_128;
                    if ((u_var9 & 0x1fu32) != 0x18u32) {
                        pc_var10 = 31_127;
                        209
                    } else {
                        209
                    }
                }
            }
            209 => {
                slots[0x5c0 / 8] = pc_var10;
                if ((u_var3 as i32) == 0i32) {
                    173
                } else {
                    slots[0x5c8 / 8] = 30_978;
                    slots[0x5d0 / 8] = 30_981;
                    210
                }
            }
            // LAB_06d6577a
            210 => {
                if (((0xc0000000u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    211
                } else {
                    if (((0x3f000000u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        176
                    } else {
                        212
                    }
                }
            }
            // LAB_06d65a30
            211 => {
                slots[0x5d8 / 8] = 30_291;
                177
            }
            // LAB_06d6579f
            212 => {
                slots[0x5d8 / 8] = 30_290;
                if ((u_var2 as i32) == 0i32) {
                    178
                } else {
                    213
                }
            }
            // LAB_06d657b3
            213 => {
                if ((u_var2 as i32) != 1i32) {
                    179
                } else {
                    if (((7u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if ((u_var9 & 0x1fu32) != 3u32) {
                            179
                        } else {
                            215
                        }
                    } else {
                        214
                    }
                }
            }
            // LAB_06d657d2
            214 => {
                slots[0x5e0 / 8] = 30_800;
                216
            }
            // LAB_06d659b9
            215 => {
                slots[0x5e0 / 8] = 30_799;
                216
            }
            216 => {
                if (((u_var3 as i32) != 0i32) || (((u_var1 as i32) & 0x1fi32) != 2i32)) {
                    slots[0x5e8 / 8] = 30_323;
                    219
                } else {
                    if ((u_var2 as i32) == 0i32) {
                        u_var13 = ((0xff000000i64).wrapping_shr((u_var9 & 0x1fu32) as u32) as u64);
                        217
                    } else {
                        if ((u_var2 as i32) == 1i32) {
                            u_var13 = ((0x3efi64).wrapping_shr((u_var9 & 0x1fu32) as u32) as u64);
                            217
                        } else {
                            218
                        }
                    }
                }
            }
            // joined_r0x06d66574
            217 => {
                if ((u_var13 & 1u64) != 0u64) {
                    slots[0x5e8 / 8] = 30_324;
                    219
                } else {
                    218
                }
            }
            218 => {
                slots[0x5e8 / 8] = 30_322;
                219
            }
            // LAB_06d657f1
            219 => {
                if ((u_var2 as i32) == 1i32) {
                    u_var9 = (u_var9 & 0x1fu32);
                    pc_var10 = 31_253;
                    if (((0x79f8fc00u64).wrapping_shr(((u_var9 as i8) as i32) as u32) & 1u64)
                        == 0u64)
                    {
                        pc_var10 = 31_252;
                        221
                    } else {
                        221
                    }
                } else {
                    if ((u_var2 as i32) == 2i32) {
                        pc_var10 = 31_253;
                        if (((0x3e6u64).wrapping_shr((((u_var9 & 0x1fu32) as i8) as i32) as u32)
                            & 1u64)
                            == 0u64)
                        {
                            pc_var10 = 31_252;
                            220
                        } else {
                            220
                        }
                    } else {
                        slots[0x5f0 / 8] = 31_252;
                        222
                    }
                }
            }
            220 => {
                slots[0x5f0 / 8] = pc_var10;
                if (((0xfe6u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    slots[0x5f8 / 8] = 30_796;
                    return;
                } else {
                    222
                }
            }
            221 => {
                slots[0x5f0 / 8] = pc_var10;
                if (((0x9f8fc00u64).wrapping_shr((u_var9) as u32) & 1u64) != 0u64) {
                    slots[0x5f8 / 8] = 30_795;
                    return;
                } else {
                    if (((0xf0000000u64).wrapping_shr((u_var9) as u32) & 1u64) != 0u64) {
                        slots[0x5f8 / 8] = 30_796;
                        return;
                    } else {
                        222
                    }
                }
            }
            222 => {
                slots[0x5f8 / 8] = 30_794;
                return;
            }
            _ => unreachable!(),
        };
    }
}

pub(crate) fn _nv005982rm(slots: &mut Slots, input: Input) {
    let mut b_var6: u8 = 0;
    let mut b_var7: u8 = 0;
    let mut b_var16: bool = false;
    let mut pc_var13: u32 = 0;
    let mut s_var8: i8 = 0;
    let mut u_var1: u16 = 0;
    let mut u_var2: u16 = 0;
    let mut u_var3: u16 = 0;
    let mut u_var4: u16 = 0;
    let mut u_var5: u16 = 0;
    let mut u_var9: u32 = 0;
    let mut u_var10: u32 = 0;
    let mut u_var11: u32 = 0;
    let mut u_var12: u32 = 0;
    let mut u_var14: u32 = 0;
    let mut u_var15: u64 = 0;
    let mut block = 0;
    loop {
        block = match block {
            0 => {
                u_var1 = input.chip;
                u_var2 = input.chip_flags;
                u_var3 = input.rm;
                u_var4 = ((u_var1 as i32).wrapping_shr((5i32) as u32) as u16);
                u_var9 = (u_var1 as u32);
                if ((u_var4 as i32) == 1i32) {
                    if (((0x19f8fc00u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((0x60000000u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64)
                            == 0u64)
                        {
                            1
                        } else {
                            slots[0x600 / 8] = 30_793;
                            2
                        }
                    } else {
                        slots[0x600 / 8] = 30_792;
                        2
                    }
                } else {
                    if (((u_var4 as i32) == 2i32)
                        && (((0x3e6u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) != 0u64))
                    {
                        slots[0x600 / 8] = 30_793;
                        2
                    } else {
                        1
                    }
                }
            }
            // LAB_06d66ca6
            1 => {
                slots[0x600 / 8] = 30_791;
                2
            }
            2 => {
                u_var5 = ((u_var3 as i32).wrapping_shr((5i32) as u32) as u16);
                u_var11 = (u_var1 as u32);
                u_var10 = (u_var1 as u32);
                u_var12 = (u_var1 as u32);
                u_var14 = (u_var1 as u32);
                b_var6 = (u_var1 as u8);
                if (((u_var5 as i32) == 0i32) && (((u_var3 as i32) & 0x1fi32) == 2i32)) {
                    if ((u_var4 as i32) == 0i32) {
                        if (((0x1f000000u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64)
                            == 0u64)
                        {
                            if (((0xe0000000u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64)
                                == 0u64)
                            {
                                88
                            } else {
                                89
                            }
                        } else {
                            slots[0x608 / 8] = 31_119;
                            90
                        }
                    } else {
                        if ((u_var4 as i32) == 1i32) {
                            if (((0x8ffe8u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64)
                                != 0u64)
                            {
                                slots[0x608 / 8] = 31_121;
                                slots[0x610 / 8] = 31_273;
                                91
                            } else {
                                if (((7u64).wrapping_shr((u_var9 & 0x1fu32) as u32) & 1u64) != 0u64)
                                {
                                    89
                                } else {
                                    88
                                }
                            }
                        } else {
                            88
                        }
                    }
                } else {
                    slots[0x608 / 8] = 31_117;
                    slots[0x610 / 8] = 31_274;
                    if ((u_var4 as i32) == 1i32) {
                        91
                    } else {
                        3
                    }
                }
            }
            // LAB_06d66ce9
            3 => {
                if ((u_var4 as i32) == 2i32) {
                    if (((0xfe6u64).wrapping_shr((u_var11 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        slots[0x618 / 8] = 31_136;
                        4
                    } else {
                        slots[0x618 / 8] = 31_137;
                        slots[0x620 / 8] = 31_247;
                        6
                    }
                } else {
                    slots[0x618 / 8] = 31_136;
                    if ((u_var4 as i32) != 0i32) {
                        if ((u_var4 as i32) != 1i32) {
                            4
                        } else {
                            92
                        }
                    } else {
                        if ((u_var11 & 0x1fu32) != 0x1bu32) {
                            if ((u_var11 & 0x1fu32) != 0x1eu32) {
                                4
                            } else {
                                slots[0x620 / 8] = 31_249;
                                5
                            }
                        } else {
                            slots[0x620 / 8] = 31_248;
                            7
                        }
                    }
                }
            }
            // LAB_06d67f90
            4 => {
                slots[0x620 / 8] = 31_247;
                if ((u_var4 as i32) == 0i32) {
                    5
                } else {
                    6
                }
            }
            // LAB_06d66ea4
            5 => {
                if (((0x3000000u64).wrapping_shr((u_var11 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    7
                } else {
                    slots[0x628 / 8] = 30_761;
                    94
                }
            }
            // LAB_06d67fa4
            6 => {
                slots[0x628 / 8] = 30_760;
                94
            }
            // LAB_06d66eb9
            7 => {
                if (((0x1c000000u64).wrapping_shr((u_var11 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    slots[0x628 / 8] = 30_762;
                    94
                } else {
                    if (((0xe0000000u64).wrapping_shr((u_var11 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        6
                    } else {
                        8
                    }
                }
            }
            // LAB_06d66ed9
            8 => {
                slots[0x628 / 8] = 30_763;
                if ((u_var5 as i32) == 0i32) {
                    95
                } else {
                    9
                }
            }
            // LAB_06d66ef0
            9 => {
                slots[0x630 / 8] = 31_163;
                slots[0x638 / 8] = 31_150;
                10
            }
            // LAB_06d66f06
            10 => {
                slots[0x640 / 8] = 30_273;
                if ((u_var4 as i32) != 1i32) {
                    100
                } else {
                    11
                }
            }
            // LAB_06d66dc0
            11 => {
                u_var9 = (u_var10 & 0x1fu32);
                if (((0xf0000000u64).wrapping_shr((u_var9) as u32) & 1u64) == 0u64) {
                    slots[0x648 / 8] = 31_125;
                    slots[0x650 / 8] = 31_275;
                    12
                } else {
                    slots[0x648 / 8] = 31_124;
                    slots[0x650 / 8] = 31_276;
                    12
                }
            }
            12 => {
                pc_var13 = 30_178;
                if (u_var9 == 10u32) {
                    pc_var13 = 30_177;
                    13
                } else {
                    13
                }
            }
            13 => {
                slots[0x658 / 8] = pc_var13;
                if (((0x8080000u64).wrapping_shr((u_var9) as u32) & 1u64) == 0u64) {
                    slots[0x660 / 8] = 31_079;
                    slots[0x668 / 8] = 30_603;
                    slots[0x670 / 8] = 31_178;
                    14
                } else {
                    slots[0x660 / 8] = 31_078;
                    slots[0x668 / 8] = 30_602;
                    slots[0x670 / 8] = 31_177;
                    14
                }
            }
            // LAB_06d66e38
            14 => {
                if (((u_var1 as i32) & 0x1fi32) == 0i32) {
                    slots[0x678 / 8] = 31_017;
                    16
                } else {
                    slots[0x678 / 8] = 31_018;
                    if (((0xf9f8ffefu64).wrapping_shr(((u_var1 as i32) & 0x1fi32) as u32) & 1u64)
                        != 0u64)
                    {
                        16
                    } else {
                        15
                    }
                }
            }
            // LAB_06d67894
            15 => {
                slots[0x680 / 8] = 30_311;
                17
            }
            // LAB_06d66e4f
            16 => {
                slots[0x680 / 8] = 30_312;
                17
            }
            17 => {
                slots[0x688 / 8] = 30_841;
                if ((u_var4 as i32) != 2i32) {
                    18
                } else {
                    b_var7 = ((u_var10 & 0x1fu32) as u8);
                    if (((0x3e0u64).wrapping_shr((u_var10 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        19
                    } else {
                        slots[0x690 / 8] = 30_807;
                        23
                    }
                }
            }
            // LAB_06d67246
            18 => {
                if ((u_var4 as i32) != 1i32) {
                    if ((u_var4 as i32) != 2i32) {
                        104
                    } else {
                        b_var7 = (((b_var6 as i32) & 0x1fi32) as u8);
                        19
                    }
                } else {
                    u_var9 = (u_var10 & 0x1fu32);
                    pc_var13 = 30_806;
                    if (((0xf0000000u64).wrapping_shr(((u_var9 as i8) as i32) as u32) & 1u64)
                        != 0u64)
                    {
                        pc_var13 = 30_808;
                        21
                    } else {
                        21
                    }
                }
            }
            // LAB_06d678c9
            19 => {
                pc_var13 = 30_808;
                if (((0xc06u64).wrapping_shr((b_var7 as i32) as u32) & 1u64) == 0u64) {
                    pc_var13 = 30_806;
                    20
                } else {
                    20
                }
            }
            20 => {
                slots[0x690 / 8] = pc_var13;
                23
            }
            21 => {
                slots[0x690 / 8] = pc_var13;
                u_var15 = ((0x60000000i64).wrapping_shr(((u_var9 as i8) as i32) as u32) as u64);
                if (((0x1f0ffe0u64).wrapping_shr((u_var9) as u32) & 1u64) == 0u64) {
                    if ((u_var15 & 1u64) == 0u64) {
                        u_var15 = ((0x90000000i64).wrapping_shr((u_var9) as u32) as u64);
                        24
                    } else {
                        25
                    }
                } else {
                    slots[0x698 / 8] = 31_132;
                    if ((u_var15 & 1u64) == 0u64) {
                        108
                    } else {
                        22
                    }
                }
            }
            // LAB_06d672ab
            22 => {
                slots[0x6a0 / 8] = 30_239;
                109
            }
            // joined_r0x06d68025
            23 => {
                if (((6u64).wrapping_shr((u_var10 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    u_var15 = ((0xfe0i64).wrapping_shr((u_var10 & 0x1fu32) as u32) as u64);
                    24
                } else {
                    25
                }
            }
            // joined_r0x06d68035
            24 => {
                if ((u_var15 & 1u64) == 0u64) {
                    105
                } else {
                    slots[0x698 / 8] = 31_131;
                    106
                }
            }
            // LAB_06d67904
            25 => {
                slots[0x698 / 8] = 31_130;
                if ((u_var4 as i32) == 1i32) {
                    107
                } else {
                    26
                }
            }
            // LAB_06d66ff1
            26 => {
                if ((u_var4 as i32) == 2i32) {
                    pc_var13 = 30_240;
                    if (((6u64).wrapping_shr((((u_var10 & 0x1fu32) as i8) as i32) as u32) & 1u64)
                        != 0u64)
                    {
                        pc_var13 = 30_239;
                        27
                    } else {
                        27
                    }
                } else {
                    slots[0x6a0 / 8] = 30_240;
                    29
                }
            }
            27 => {
                slots[0x6a0 / 8] = pc_var13;
                u_var15 = ((0x3e6i64).wrapping_shr((u_var10 & 0x1fu32) as u32) as u64);
                28
            }
            // joined_r0x06d67a45
            28 => {
                if ((u_var15 & 1u64) == 0u64) {
                    29
                } else {
                    slots[0x6a8 / 8] = 30_554;
                    if ((u_var4 as i32) == 1i32) {
                        110
                    } else {
                        slots[0x6b0 / 8] = 30_832;
                        if ((u_var4 as i32) != 0i32) {
                            33
                        } else {
                            if (((0xff000000u64).wrapping_shr((u_var10 & 0x1fu32) as u32) & 1u64)
                                != 0u64)
                            {
                                31
                            } else {
                                115
                            }
                        }
                    }
                }
            }
            // LAB_06d67006
            29 => {
                slots[0x6a8 / 8] = 30_553;
                if ((u_var4 as i32) == 0i32) {
                    b_var16 = (((0xff000000u64).wrapping_shr(((b_var6 as i32) & 0x1fi32) as u32)
                        & 1u64)
                        == 0u64);
                    pc_var13 = 30_831;
                    if b_var16 {
                        pc_var13 = 30_832;
                        30
                    } else {
                        30
                    }
                } else {
                    if ((u_var4 as i32) == 1i32) {
                        110
                    } else {
                        slots[0x6b0 / 8] = 30_832;
                        33
                    }
                }
            }
            30 => {
                slots[0x6b0 / 8] = pc_var13;
                if b_var16 {
                    slots[0x6b8 / 8] = 30_253;
                    116
                } else {
                    31
                }
            }
            // LAB_06d6704b
            31 => {
                slots[0x6b8 / 8] = 30_254;
                32
            }
            // LAB_06d67056
            32 => {
                slots[0x6c0 / 8] = 31_225;
                slots[0x6c8 / 8] = 31_073;
                slots[0x6d0 / 8] = 30_218;
                slots[0x6d8 / 8] = 30_201;
                117
            }
            // LAB_06d67982
            33 => {
                slots[0x6b8 / 8] = 30_253;
                34
            }
            // LAB_06d6798d
            34 => {
                slots[0x6c0 / 8] = 31_226;
                slots[0x6c8 / 8] = 31_074;
                slots[0x6d0 / 8] = 30_217;
                slots[0x6d8 / 8] = 30_202;
                if ((u_var4 as i32) == 2i32) {
                    u_var15 = ((6i64).wrapping_shr((u_var10 & 0x1fu32) as u32) as u64);
                    113
                } else {
                    35
                }
            }
            // LAB_06d6709b
            35 => {
                slots[0x6e0 / 8] = 31_100;
                36
            }
            // LAB_06d670a6
            36 => {
                if ((u_var4 as i32) != 1i32) {
                    119
                } else {
                    37
                }
            }
            // LAB_06d67358
            37 => {
                u_var10 = (u_var10 & 0x1fu32);
                if (u_var10 == 0x1cu32) {
                    slots[0x6e8 / 8] = 31_032;
                    38
                } else {
                    pc_var13 = 31_029;
                    if (((0x3e0u64).wrapping_shr(((u_var10 as i8) as i32) as u32) & 1u64) != 0u64) {
                        pc_var13 = 31_033;
                        39
                    } else {
                        39
                    }
                }
            }
            // LAB_06d67fec
            38 => {
                if (((7u64).wrapping_shr((u_var10) as u32) & 1u64) != 0u64) {
                    121
                } else {
                    slots[0x6f0 / 8] = 30_175;
                    123
                }
            }
            39 => {
                slots[0x6e8 / 8] = pc_var13;
                if (u_var10 != 3u32) {
                    38
                } else {
                    slots[0x6f0 / 8] = 30_174;
                    if ((u_var5 as i32) == 0i32) {
                        124
                    } else {
                        40
                    }
                }
            }
            // LAB_06d673b0
            40 => {
                slots[0x6f8 / 8] = 31_025;
                if ((u_var4 as i32) != 2i32) {
                    slots[0x700 / 8] = 31_122;
                    128
                } else {
                    if (((0xc00u64).wrapping_shr((u_var12 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        42
                    } else {
                        slots[0x700 / 8] = 31_123;
                        slots[0x708 / 8] = 30_390;
                        41
                    }
                }
            }
            // LAB_06d677d3
            41 => {
                slots[0x710 / 8] = 30_393;
                if ((u_var5 as i32) == 0i32) {
                    46
                } else {
                    47
                }
            }
            // LAB_06d68169
            42 => {
                slots[0x700 / 8] = 31_122;
                if ((u_var5 as i32) == 0i32) {
                    127
                } else {
                    43
                }
            }
            // LAB_06d6817d
            43 => {
                slots[0x708 / 8] = 30_390;
                if ((u_var5 as i32) == 0i32) {
                    44
                } else {
                    45
                }
            }
            // LAB_06d68128
            44 => {
                if (((u_var3 as i32) & 0x1fi32) == 0i32) {
                    134
                } else {
                    if ((u_var4 as i32) == 0i32) {
                        if (((0xe0000000u64).wrapping_shr((u_var12 & 0x1fu32) as u32) & 1u64)
                            != 0u64)
                        {
                            130
                        } else {
                            41
                        }
                    } else {
                        45
                    }
                }
            }
            45 => {
                if (((u_var4 as i32) != 1i32)
                    || (((7u64).wrapping_shr((u_var12 & 0x1fu32) as u32) & 1u64) == 0u64))
                {
                    41
                } else {
                    slots[0x710 / 8] = 30_395;
                    if ((u_var5 as i32) != 0i32) {
                        131
                    } else {
                        46
                    }
                }
            }
            // LAB_06d67ea5
            46 => {
                if (((u_var3 as i32) & 0x1fi32) == 0i32) {
                    135
                } else {
                    47
                }
            }
            47 => {
                if ((u_var4 as i32) == 0i32) {
                    if (((0xe0000000u64).wrapping_shr((u_var12 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        48
                    } else {
                        53
                    }
                } else {
                    if (((u_var4 as i32) == 1i32)
                        && (((7u64).wrapping_shr((u_var12 & 0x1fu32) as u32) & 1u64) != 0u64))
                    {
                        53
                    } else {
                        48
                    }
                }
            }
            // LAB_06d677fa
            48 => {
                slots[0x718 / 8] = 30_381;
                if ((u_var5 as i32) == 0i32) {
                    54
                } else {
                    if ((u_var4 as i32) == 0i32) {
                        55
                    } else {
                        49
                    }
                }
            }
            // LAB_06d67817
            49 => {
                if ((u_var4 as i32) == 1i32) {
                    if (((7u64).wrapping_shr((u_var12 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        56
                    } else {
                        50
                    }
                } else {
                    slots[0x720 / 8] = 30_384;
                    if ((u_var5 as i32) == 0i32) {
                        51
                    } else {
                        slots[0x728 / 8] = 30_387;
                        slots[0x730 / 8] = 30_916;
                        62
                    }
                }
            }
            // LAB_06d67f25
            50 => {
                slots[0x720 / 8] = 30_386;
                if ((u_var5 as i32) == 0i32) {
                    51
                } else {
                    133
                }
            }
            // LAB_06d67f39
            51 => {
                if (((u_var3 as i32) & 0x1fi32) == 0i32) {
                    137
                } else {
                    if ((u_var4 as i32) != 0i32) {
                        57
                    } else {
                        52
                    }
                }
            }
            // LAB_06d67b1e
            52 => {
                pc_var13 = 30_389;
                if (((0xe0000000u64).wrapping_shr(((b_var6 as i32) & 0x1fi32) as u32) & 1u64)
                    == 0u64)
                {
                    pc_var13 = 30_387;
                    58
                } else {
                    58
                }
            }
            // LAB_06d67ac5
            53 => {
                slots[0x718 / 8] = 30_383;
                if ((u_var5 as i32) != 0i32) {
                    132
                } else {
                    54
                }
            }
            // LAB_06d67ad9
            54 => {
                if (((u_var3 as i32) & 0x1fi32) == 0i32) {
                    136
                } else {
                    if ((u_var4 as i32) != 0i32) {
                        49
                    } else {
                        55
                    }
                }
            }
            // LAB_06d67aec
            55 => {
                if (((0xe0000000u64).wrapping_shr((u_var12 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    50
                } else {
                    56
                }
            }
            // LAB_06d67b01
            56 => {
                slots[0x720 / 8] = 30_384;
                if ((u_var5 as i32) == 0i32) {
                    51
                } else {
                    if ((u_var4 as i32) == 0i32) {
                        52
                    } else {
                        57
                    }
                }
            }
            // LAB_06d67f4c
            57 => {
                pc_var13 = 30_387;
                if (((u_var4 as i32) == 1i32)
                    && (((7u64).wrapping_shr(((b_var6 as i32) & 0x1fi32) as u32) & 1u64) != 0u64))
                {
                    pc_var13 = 30_389;
                    58
                } else {
                    58
                }
            }
            // LAB_06d67b42
            58 => {
                slots[0x728 / 8] = pc_var13;
                if ((u_var5 as i32) == 0i32) {
                    if (((u_var3 as i32) & 0x1fi32) == 0i32) {
                        138
                    } else {
                        if (((u_var3 as i32) & 0x1fi32) == 2i32) {
                            if ((u_var4 as i32) == 1i32) {
                                if (((0x80000400u64).wrapping_shr((u_var12 & 0x1fu32) as u32)
                                    & 1u64)
                                    != 0u64)
                                {
                                    61
                                } else {
                                    u_var15 = ((0x3efi64).wrapping_shr((u_var12 & 0x1fu32) as u32)
                                        as u64);
                                    59
                                }
                            } else {
                                if ((u_var4 as i32) == 2i32) {
                                    if (((0xc00u64).wrapping_shr((u_var12 & 0x1fu32) as u32)
                                        & 1u64)
                                        != 0u64)
                                    {
                                        61
                                    } else {
                                        60
                                    }
                                } else {
                                    if ((u_var4 as i32) == 0i32) {
                                        u_var15 = ((0xff000000i64)
                                            .wrapping_shr((u_var12 & 0x1fu32) as u32)
                                            as u64);
                                        59
                                    } else {
                                        60
                                    }
                                }
                            }
                        } else {
                            61
                        }
                    }
                } else {
                    61
                }
            }
            // joined_r0x06d67b97
            59 => {
                if ((u_var15 & 1u64) != 0u64) {
                    slots[0x730 / 8] = 30_919;
                    139
                } else {
                    60
                }
            }
            60 => {
                slots[0x730 / 8] = 30_918;
                139
            }
            // LAB_06d6742e
            61 => {
                slots[0x730 / 8] = 30_916;
                62
            }
            62 => {
                if ((u_var4 as i32) != 1i32) {
                    140
                } else {
                    63
                }
            }
            // LAB_06d67443
            63 => {
                if (((0xf0000000u64).wrapping_shr((u_var12 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x738 / 8] = 30_915;
                    64
                } else {
                    slots[0x738 / 8] = 30_914;
                    64
                }
            }
            // LAB_06d67463
            64 => {
                u_var9 = (u_var12 & 0x1fu32);
                if (u_var9 == 3u32) {
                    slots[0x740 / 8] = 30_423;
                    72
                } else {
                    if (u_var9 == 10u32) {
                        slots[0x740 / 8] = 30_406;
                        65
                    } else {
                        if (u_var9 == 0x1cu32) {
                            slots[0x740 / 8] = 30_415;
                            65
                        } else {
                            if (u_var9 == 0x1du32) {
                                slots[0x740 / 8] = 30_408;
                                65
                            } else {
                                if (u_var9 == 0x1eu32) {
                                    slots[0x740 / 8] = 30_409;
                                    65
                                } else {
                                    if (u_var9 == 0x1fu32) {
                                        if (((u_var2 as i32).wrapping_shr((5i32) as u32) == 0i32)
                                            && (((u_var2 as i32) & 0x1fi32) == 1i32))
                                        {
                                            slots[0x740 / 8] = 30_424;
                                            65
                                        } else {
                                            slots[0x740 / 8] = 30_410;
                                            65
                                        }
                                    } else {
                                        if (((6u64).wrapping_shr((u_var9) as u32) & 1u64) == 0u64) {
                                            if (((0x300u64).wrapping_shr((u_var9) as u32) & 1u64)
                                                == 0u64)
                                            {
                                                if (((0x8080000u64).wrapping_shr((u_var9) as u32)
                                                    & 1u64)
                                                    == 0u64)
                                                {
                                                    if (((0xe0u64).wrapping_shr((u_var9) as u32)
                                                        & 1u64)
                                                        == 0u64)
                                                    {
                                                        if (((0xf800u64)
                                                            .wrapping_shr((u_var9) as u32)
                                                            & 1u64)
                                                            == 0u64)
                                                        {
                                                            if (((0x1f00000u64)
                                                                .wrapping_shr((u_var9) as u32)
                                                                & 1u64)
                                                                == 0u64)
                                                            {
                                                                154
                                                            } else {
                                                                slots[0x740 / 8] = 30_405;
                                                                65
                                                            }
                                                        } else {
                                                            slots[0x740 / 8] = 30_407;
                                                            65
                                                        }
                                                    } else {
                                                        slots[0x740 / 8] = 30_425;
                                                        65
                                                    }
                                                } else {
                                                    slots[0x740 / 8] = 30_404;
                                                    65
                                                }
                                            } else {
                                                slots[0x740 / 8] = 30_426;
                                                65
                                            }
                                        } else {
                                            slots[0x740 / 8] = 30_422;
                                            65
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            // LAB_06d690f0
            65 => {
                u_var9 = (u_var12 & 0x1fu32);
                if (u_var9 == 10u32) {
                    slots[0x748 / 8] = 30_711;
                    71
                } else {
                    if (u_var9 == 0x1cu32) {
                        slots[0x748 / 8] = 30_720;
                        68
                    } else {
                        if (u_var9 == 0x1du32) {
                            slots[0x748 / 8] = 30_713;
                            68
                        } else {
                            if (u_var9 == 0x1eu32) {
                                slots[0x748 / 8] = 30_714;
                                67
                            } else {
                                if (u_var9 == 0x1fu32) {
                                    if (((u_var2 as i32).wrapping_shr((5i32) as u32) == 0i32)
                                        && (((u_var2 as i32) & 0x1fi32) == 1i32))
                                    {
                                        slots[0x748 / 8] = 30_729;
                                        67
                                    } else {
                                        slots[0x748 / 8] = 30_715;
                                        67
                                    }
                                } else {
                                    if (((6u64).wrapping_shr((u_var9) as u32) & 1u64) == 0u64) {
                                        if (((0x300u64).wrapping_shr((u_var9) as u32) & 1u64)
                                            == 0u64)
                                        {
                                            if (((0x8080000u64).wrapping_shr((u_var9) as u32)
                                                & 1u64)
                                                == 0u64)
                                            {
                                                if (((0xe0u64).wrapping_shr((u_var9) as u32)
                                                    & 1u64)
                                                    == 0u64)
                                                {
                                                    if (((0xf800u64).wrapping_shr((u_var9) as u32)
                                                        & 1u64)
                                                        == 0u64)
                                                    {
                                                        pc_var13 = 30_726;
                                                        if (((0x1f00000u64).wrapping_shr(
                                                            ((u_var9 as i8) as i32) as u32,
                                                        ) & 1u64)
                                                            != 0u64)
                                                        {
                                                            pc_var13 = 30_710;
                                                            66
                                                        } else {
                                                            66
                                                        }
                                                    } else {
                                                        slots[0x748 / 8] = 30_712;
                                                        67
                                                    }
                                                } else {
                                                    slots[0x748 / 8] = 30_730;
                                                    67
                                                }
                                            } else {
                                                slots[0x748 / 8] = 30_709;
                                                67
                                            }
                                        } else {
                                            slots[0x748 / 8] = 30_731;
                                            67
                                        }
                                    } else {
                                        slots[0x748 / 8] = 30_727;
                                        67
                                    }
                                }
                            }
                        }
                    }
                }
            }
            66 => {
                slots[0x748 / 8] = pc_var13;
                67
            }
            67 => {
                if (u_var9 == 10u32) {
                    71
                } else {
                    68
                }
            }
            // LAB_06d67dfd
            68 => {
                if (((0x3e0u64).wrapping_shr((u_var12 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    69
                } else {
                    slots[0x750 / 8] = 30_520;
                    73
                }
            }
            // LAB_06d68f30
            69 => {
                if (((7u64).wrapping_shr((u_var12 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    150
                } else {
                    u_var15 = ((0xf0000000i64).wrapping_shr((u_var12 & 0x1fu32) as u32) as u64);
                    70
                }
            }
            // joined_r0x06d68f4f
            70 => {
                if ((u_var15 & 1u64) == 0u64) {
                    144
                } else {
                    slots[0x750 / 8] = 30_516;
                    145
                }
            }
            // LAB_06d69104
            71 => {
                slots[0x750 / 8] = 30_512;
                73
            }
            // LAB_06d67477
            72 => {
                slots[0x748 / 8] = 30_728;
                slots[0x750 / 8] = 30_519;
                73
            }
            // LAB_06d67492
            73 => {
                u_var12 = (u_var12 & 0x1fu32);
                s_var8 = (u_var12 as i8);
                pc_var13 = 30_891;
                if (((7u64).wrapping_shr((s_var8 as i32) as u32) & 1u64) != 0u64) {
                    pc_var13 = 30_890;
                    74
                } else {
                    74
                }
            }
            74 => {
                slots[0x758 / 8] = pc_var13;
                pc_var13 = 30_901;
                if (((0x3e8u64).wrapping_shr((s_var8 as i32) as u32) & 1u64) != 0u64) {
                    pc_var13 = 30_902;
                    75
                } else {
                    75
                }
            }
            75 => {
                slots[0x760 / 8] = pc_var13;
                if (((0x9f8f800u64).wrapping_shr((u_var12) as u32) & 1u64) == 0u64) {
                    pc_var13 = 30_894;
                    if (((0xf0000000u64).wrapping_shr((s_var8 as i32) as u32) & 1u64) != 0u64) {
                        pc_var13 = 30_893;
                        78
                    } else {
                        78
                    }
                } else {
                    slots[0x768 / 8] = 30_892;
                    pc_var13 = 30_563;
                    if (((0xe0000000u64).wrapping_shr((s_var8 as i32) as u32) & 1u64) != 0u64) {
                        pc_var13 = 30_564;
                        76
                    } else {
                        76
                    }
                }
            }
            76 => {
                slots[0x770 / 8] = pc_var13;
                if (((0x9f00000u64).wrapping_shr((u_var12) as u32) & 1u64) == 0u64) {
                    80
                } else {
                    77
                }
            }
            // LAB_06d6752f
            77 => {
                slots[0x778 / 8] = 31_085;
                81
            }
            78 => {
                slots[0x768 / 8] = pc_var13;
                pc_var13 = 30_564;
                if (((0xe0000000u64).wrapping_shr((s_var8 as i32) as u32) & 1u64) == 0u64) {
                    pc_var13 = 30_563;
                    79
                } else {
                    79
                }
            }
            79 => {
                slots[0x770 / 8] = pc_var13;
                if (((0x9f00000u64).wrapping_shr((u_var12) as u32) & 1u64) != 0u64) {
                    77
                } else {
                    80
                }
            }
            // LAB_06d689b4
            80 => {
                if (((0x8ffe8u64).wrapping_shr((u_var12) as u32) & 1u64) == 0u64) {
                    if (((0x70000000u64).wrapping_shr((u_var12) as u32) & 1u64) != 0u64) {
                        164
                    } else {
                        167
                    }
                } else {
                    slots[0x778 / 8] = 31_088;
                    81
                }
            }
            // LAB_06d6753a
            81 => {
                if (((0x9f8fc00u64).wrapping_shr((u_var12) as u32) & 1u64) == 0u64) {
                    if (((0xf0000000u64).wrapping_shr(((u_var12 as i8) as i32) as u32) & 1u64)
                        == 0u64)
                    {
                        166
                    } else {
                        82
                    }
                } else {
                    slots[0x780 / 8] = 31_066;
                    86
                }
            }
            // LAB_06d68cd9
            82 => {
                slots[0x780 / 8] = 31_067;
                83
            }
            // joined_r0x06d685d6
            83 => {
                if ((u_var4 as i32) != 1i32) {
                    if ((u_var4 as i32) != 2i32) {
                        169
                    } else {
                        pc_var13 = 31_065;
                        if (((0xfe6u64).wrapping_shr(((b_var6 as i32) & 0x1fi32) as u32) & 1u64)
                            != 0u64)
                        {
                            pc_var13 = 31_064;
                            84
                        } else {
                            84
                        }
                    }
                } else {
                    85
                }
            }
            84 => {
                slots[0x788 / 8] = pc_var13;
                173
            }
            // LAB_06d68cf1
            85 => {
                u_var12 = (u_var14 & 0x1fu32);
                86
            }
            86 => {
                pc_var13 = 31_065;
                if (((0xf0000000u64).wrapping_shr(((u_var12 as i8) as i32) as u32) & 1u64) != 0u64)
                {
                    pc_var13 = 31_064;
                    87
                } else {
                    87
                }
            }
            87 => {
                slots[0x788 / 8] = pc_var13;
                if (((0x19f8ffe8u64).wrapping_shr((u_var12) as u32) & 1u64) == 0u64) {
                    if (((7u64).wrapping_shr((u_var12) as u32) & 1u64) != 0u64) {
                        172
                    } else {
                        slots[0x790 / 8] = 30_956;
                        174
                    }
                } else {
                    slots[0x790 / 8] = 30_958;
                    174
                }
            }
            // LAB_06d690d0
            88 => {
                slots[0x608 / 8] = 31_118;
                90
            }
            // LAB_06d691c0
            89 => {
                slots[0x608 / 8] = 31_120;
                90
            }
            90 => {
                slots[0x610 / 8] = 31_273;
                if ((u_var4 as i32) != 1i32) {
                    3
                } else {
                    91
                }
            }
            // LAB_06d67179
            91 => {
                if (((0xf9f8f800u64).wrapping_shr((u_var11 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x618 / 8] = 31_136;
                    92
                } else {
                    slots[0x618 / 8] = 31_137;
                    92
                }
            }
            // LAB_06d67199
            92 => {
                if ((u_var11 & 0x1fu32) == 3u32) {
                    slots[0x620 / 8] = 31_249;
                    93
                } else {
                    slots[0x620 / 8] = 31_247;
                    u_var11 = (u_var11 & 0x1fu32);
                    if (((8u64).wrapping_shr((u_var11) as u32) & 1u64) != 0u64) {
                        93
                    } else {
                        if (((6u64).wrapping_shr((u_var11) as u32) & 1u64) == 0u64) {
                            if (((0x3e0u64).wrapping_shr((u_var11) as u32) & 1u64) == 0u64) {
                                if (((u_var1 as i32) & 0x1fi32) == 0i32) {
                                    8
                                } else {
                                    6
                                }
                            } else {
                                slots[0x628 / 8] = 30_766;
                                94
                            }
                        } else {
                            slots[0x628 / 8] = 30_764;
                            94
                        }
                    }
                }
            }
            // LAB_06d671ad
            93 => {
                slots[0x628 / 8] = 30_765;
                94
            }
            // LAB_06d66d3b
            94 => {
                if ((u_var5 as i32) != 0i32) {
                    9
                } else {
                    95
                }
            }
            // LAB_06d66d44
            95 => {
                if (((u_var3 as i32) & 0x1fi32) != 2i32) {
                    9
                } else {
                    if ((u_var4 as i32) == 0i32) {
                        u_var15 = 0x2000000u64;
                        96
                    } else {
                        if ((u_var4 as i32) == 1i32) {
                            u_var15 = 0x70000400u64;
                            96
                        } else {
                            if ((u_var4 as i32) == 2i32) {
                                u_var15 = 6u64;
                                96
                            } else {
                                slots[0x630 / 8] = 31_162;
                                slots[0x638 / 8] = 31_149;
                                99
                            }
                        }
                    }
                }
            }
            // LAB_06d66d67
            96 => {
                pc_var13 = 31_163;
                b_var16 =
                    (((u_var15).wrapping_shr(((b_var6 as i32) & 0x1fi32) as u32) & 1u64) == 0u64);
                if b_var16 {
                    pc_var13 = 31_162;
                    97
                } else {
                    97
                }
            }
            97 => {
                slots[0x630 / 8] = pc_var13;
                pc_var13 = 31_150;
                if b_var16 {
                    pc_var13 = 31_149;
                    98
                } else {
                    98
                }
            }
            98 => {
                slots[0x638 / 8] = pc_var13;
                if b_var16 {
                    99
                } else {
                    10
                }
            }
            // LAB_06d66da6
            99 => {
                slots[0x640 / 8] = 30_272;
                if ((u_var4 as i32) == 1i32) {
                    11
                } else {
                    100
                }
            }
            // LAB_06d66f1b
            100 => {
                if (((u_var4 as i32) == 2i32)
                    && (((0xfe6u64).wrapping_shr((u_var14 & 0x1fu32) as u32) & 1u64) != 0u64))
                {
                    slots[0x648 / 8] = 31_124;
                    slots[0x650 / 8] = 31_276;
                    101
                } else {
                    slots[0x648 / 8] = 31_125;
                    slots[0x650 / 8] = 31_275;
                    101
                }
            }
            101 => {
                slots[0x658 / 8] = 30_178;
                slots[0x660 / 8] = 31_079;
                slots[0x668 / 8] = 30_603;
                slots[0x670 / 8] = 31_178;
                if ((u_var4 as i32) != 0i32) {
                    if ((u_var4 as i32) == 1i32) {
                        14
                    } else {
                        slots[0x678 / 8] = 31_018;
                        if ((u_var4 as i32) == 2i32) {
                            if (((0xfe6u64).wrapping_shr((u_var14 & 0x1fu32) as u32) & 1u64)
                                == 0u64)
                            {
                                15
                            } else {
                                16
                            }
                        } else {
                            slots[0x680 / 8] = 30_311;
                            slots[0x688 / 8] = 30_841;
                            18
                        }
                    }
                } else {
                    u_var9 = (u_var10 & 0x1fu32);
                    pc_var13 = 31_018;
                    if (((0xff000000u64).wrapping_shr(((u_var9 as i8) as i32) as u32) & 1u64)
                        != 0u64)
                    {
                        pc_var13 = 31_017;
                        102
                    } else {
                        102
                    }
                }
            }
            102 => {
                slots[0x678 / 8] = pc_var13;
                if (((0xe0000000u64).wrapping_shr((u_var9) as u32) & 1u64) == 0u64) {
                    slots[0x680 / 8] = 30_311;
                    103
                } else {
                    slots[0x680 / 8] = 30_312;
                    103
                }
            }
            103 => {
                if (((0x1f000000u64).wrapping_shr((u_var9) as u32) & 1u64) == 0u64) {
                    slots[0x688 / 8] = 30_841;
                    104
                } else {
                    slots[0x688 / 8] = 30_840;
                    slots[0x690 / 8] = 30_806;
                    105
                }
            }
            // LAB_06d67a8b
            104 => {
                slots[0x690 / 8] = 30_806;
                105
            }
            // LAB_06d66fdc
            105 => {
                slots[0x698 / 8] = 31_129;
                106
            }
            // LAB_06d66fe7
            106 => {
                if ((u_var4 as i32) != 1i32) {
                    26
                } else {
                    107
                }
            }
            // LAB_06d67919
            107 => {
                if (((0x60000000u64).wrapping_shr((u_var10 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    22
                } else {
                    108
                }
            }
            // LAB_06d6792e
            108 => {
                slots[0x6a0 / 8] = 30_240;
                109
            }
            // joined_r0x06d67943
            109 => {
                if (((0x3e0u64).wrapping_shr((u_var10 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    u_var15 = ((0x79f8fc00i64).wrapping_shr((u_var10 & 0x1fu32) as u32) as u64);
                    28
                } else {
                    slots[0x6a8 / 8] = 30_555;
                    110
                }
            }
            // LAB_06d672d1
            110 => {
                if (((0x3efu64).wrapping_shr((u_var10 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    slots[0x6b0 / 8] = 30_831;
                    slots[0x6b8 / 8] = 30_254;
                    111
                } else {
                    slots[0x6b0 / 8] = 30_832;
                    115
                }
            }
            // LAB_06d672f7
            111 => {
                slots[0x6c0 / 8] = 31_225;
                slots[0x6c8 / 8] = 31_073;
                slots[0x6d0 / 8] = 30_218;
                slots[0x6d8 / 8] = 30_201;
                112
            }
            // LAB_06d67323
            112 => {
                if (((7u64).wrapping_shr((u_var10 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    u_var15 = ((0x70000400i64).wrapping_shr((u_var10 & 0x1fu32) as u32) as u64);
                    113
                } else {
                    114
                }
            }
            // joined_r0x06d679d2
            113 => {
                if ((u_var15 & 1u64) != 0u64) {
                    118
                } else {
                    35
                }
            }
            // LAB_06d67850
            114 => {
                slots[0x6e0 / 8] = 31_099;
                36
            }
            // LAB_06d68fcb
            115 => {
                slots[0x6b8 / 8] = 30_253;
                if ((u_var4 as i32) != 0i32) {
                    if ((u_var4 as i32) != 1i32) {
                        34
                    } else {
                        if (((0x3efu64).wrapping_shr((u_var10 & 0x1fu32) as u32) & 1u64) != 0u64) {
                            111
                        } else {
                            slots[0x6c0 / 8] = 31_226;
                            slots[0x6c8 / 8] = 31_074;
                            slots[0x6d0 / 8] = 30_217;
                            slots[0x6d8 / 8] = 30_202;
                            112
                        }
                    }
                } else {
                    116
                }
            }
            // LAB_06d67ec3
            116 => {
                if (((0xff000000u64).wrapping_shr((u_var10 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    32
                } else {
                    slots[0x6c0 / 8] = 31_226;
                    slots[0x6c8 / 8] = 31_074;
                    slots[0x6d0 / 8] = 30_217;
                    slots[0x6d8 / 8] = 30_202;
                    117
                }
            }
            // LAB_06d67082
            117 => {
                if (((0xfd000000u64).wrapping_shr((u_var10 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    114
                } else {
                    if ((u_var10 & 0x1fu32) != 0x19u32) {
                        35
                    } else {
                        118
                    }
                }
            }
            // LAB_06d67343
            118 => {
                slots[0x6e0 / 8] = 31_098;
                if ((u_var4 as i32) == 1i32) {
                    37
                } else {
                    119
                }
            }
            // LAB_06d670b0
            119 => {
                if ((u_var4 as i32) == 2i32) {
                    if ((u_var10 & 0x1fu32) != 10u32) {
                        pc_var13 = 31_029;
                        if ((u_var10 & 0x1fu32) == 11u32) {
                            pc_var13 = 31_031;
                            122
                        } else {
                            122
                        }
                    } else {
                        slots[0x6e8 / 8] = 31_030;
                        slots[0x6f0 / 8] = 30_175;
                        123
                    }
                } else {
                    slots[0x6e8 / 8] = 31_029;
                    if (((u_var4 as i32) == 0i32)
                        && (((0xff000000u64).wrapping_shr((u_var10 & 0x1fu32) as u32) & 1u64)
                            != 0u64))
                    {
                        121
                    } else {
                        120
                    }
                }
            }
            // LAB_06d6778a
            120 => {
                slots[0x6f0 / 8] = 30_175;
                123
            }
            // LAB_06d670e3
            121 => {
                slots[0x6f0 / 8] = 30_173;
                123
            }
            122 => {
                slots[0x6e8 / 8] = pc_var13;
                120
            }
            // LAB_06d670ee
            123 => {
                if ((u_var5 as i32) != 0i32) {
                    40
                } else {
                    124
                }
            }
            // LAB_06d670f7
            124 => {
                if (((u_var3 as i32) & 0x1fi32) != 1i32) {
                    slots[0x6f8 / 8] = 31_025;
                    if ((u_var4 as i32) != 2i32) {
                        125
                    } else {
                        if (((0xc00u64).wrapping_shr((u_var12 & 0x1fu32) as u32) & 1u64) != 0u64) {
                            126
                        } else {
                            42
                        }
                    }
                } else {
                    slots[0x6f8 / 8] = 31_024;
                    if ((u_var4 as i32) == 2i32) {
                        if (((0xc00u64).wrapping_shr((u_var12 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            125
                        } else {
                            126
                        }
                    } else {
                        slots[0x700 / 8] = 31_122;
                        127
                    }
                }
            }
            // LAB_06d67bc5
            125 => {
                slots[0x700 / 8] = 31_122;
                127
            }
            // LAB_06d681dd
            126 => {
                slots[0x700 / 8] = 31_123;
                127
            }
            // LAB_06d67bd6
            127 => {
                if (((u_var3 as i32) & 0x1fi32) != 0i32) {
                    128
                } else {
                    slots[0x708 / 8] = 30_391;
                    134
                }
            }
            // LAB_06d673d0
            128 => {
                if ((u_var4 as i32) == 0i32) {
                    u_var15 = ((0xe0000000i64).wrapping_shr((u_var12 & 0x1fu32) as u32) as u64);
                    129
                } else {
                    if ((u_var4 as i32) != 1i32) {
                        43
                    } else {
                        u_var15 = ((7i64).wrapping_shr((u_var12 & 0x1fu32) as u32) as u64);
                        129
                    }
                }
            }
            129 => {
                if ((u_var15 & 1u64) == 0u64) {
                    slots[0x708 / 8] = 30_390;
                    if ((u_var5 as i32) == 0i32) {
                        44
                    } else {
                        41
                    }
                } else {
                    slots[0x708 / 8] = 30_392;
                    if ((u_var5 as i32) == 0i32) {
                        if (((u_var3 as i32) & 0x1fi32) != 0i32) {
                            130
                        } else {
                            134
                        }
                    } else {
                        slots[0x710 / 8] = 30_395;
                        131
                    }
                }
            }
            // LAB_06d67e9a
            130 => {
                slots[0x710 / 8] = 30_395;
                46
            }
            // LAB_06d6740d
            131 => {
                slots[0x718 / 8] = 30_383;
                132
            }
            // LAB_06d67418
            132 => {
                slots[0x720 / 8] = 30_386;
                133
            }
            // LAB_06d67423
            133 => {
                slots[0x728 / 8] = 30_389;
                61
            }
            // LAB_06d67bea
            134 => {
                slots[0x710 / 8] = 30_394;
                135
            }
            // LAB_06d67bf5
            135 => {
                slots[0x718 / 8] = 30_382;
                136
            }
            // LAB_06d67c00
            136 => {
                slots[0x720 / 8] = 30_385;
                137
            }
            // LAB_06d67c0b
            137 => {
                slots[0x728 / 8] = 30_388;
                138
            }
            // LAB_06d67c16
            138 => {
                slots[0x730 / 8] = 30_917;
                139
            }
            // LAB_06d67c21
            139 => {
                if ((u_var4 as i32) == 1i32) {
                    63
                } else {
                    140
                }
            }
            // LAB_06d67c2b
            140 => {
                if ((u_var4 as i32) == 2i32) {
                    if (((0xfe6u64).wrapping_shr((u_var12 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        slots[0x738 / 8] = 30_915;
                        153
                    } else {
                        slots[0x738 / 8] = 30_914;
                        153
                    }
                } else {
                    slots[0x738 / 8] = 30_915;
                    if ((u_var4 as i32) == 0i32) {
                        u_var9 = (u_var12 & 0x1fu32);
                        if (u_var9 == 0x18u32) {
                            slots[0x740 / 8] = 30_416;
                            slots[0x748 / 8] = 30_721;
                            149
                        } else {
                            if (u_var9 == 0x19u32) {
                                slots[0x740 / 8] = 30_417;
                                slots[0x748 / 8] = 30_722;
                                149
                            } else {
                                if (u_var9 == 0x1au32) {
                                    slots[0x740 / 8] = 30_418;
                                    147
                                } else {
                                    if (u_var9 != 0x1du32) {
                                        pc_var13 = 30_421;
                                        if (((0x18000000u64)
                                            .wrapping_shr(((u_var9 as i8) as i32) as u32)
                                            & 1u64)
                                            != 0u64)
                                        {
                                            pc_var13 = 30_419;
                                            146
                                        } else {
                                            146
                                        }
                                    } else {
                                        slots[0x740 / 8] = 30_420;
                                        148
                                    }
                                }
                            }
                        }
                    } else {
                        if ((u_var4 as i32) == 1i32) {
                            64
                        } else {
                            if ((u_var4 as i32) == 2i32) {
                                153
                            } else {
                                slots[0x740 / 8] = 30_421;
                                141
                            }
                        }
                    }
                }
            }
            // LAB_06d69260
            141 => {
                if ((u_var4 as i32) == 2i32) {
                    155
                } else {
                    if ((u_var4 as i32) == 0i32) {
                        142
                    } else {
                        143
                    }
                }
            }
            // LAB_06d67dca
            142 => {
                if (((0x18000000u64).wrapping_shr((u_var12 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    slots[0x748 / 8] = 30_724;
                    149
                } else {
                    143
                }
            }
            143 => {
                slots[0x748 / 8] = 30_726;
                if ((u_var4 as i32) == 0i32) {
                    149
                } else {
                    if ((u_var4 as i32) == 1i32) {
                        68
                    } else {
                        if ((u_var4 as i32) == 2i32) {
                            158
                        } else {
                            if ((u_var4 as i32) == 1i32) {
                                69
                            } else {
                                if ((u_var4 as i32) == 2i32) {
                                    159
                                } else {
                                    144
                                }
                            }
                        }
                    }
                }
            }
            // LAB_06d68f55
            144 => {
                slots[0x750 / 8] = 30_513;
                145
            }
            // LAB_06d67c9d
            145 => {
                if ((u_var4 as i32) != 0i32) {
                    if ((u_var4 as i32) == 1i32) {
                        73
                    } else {
                        160
                    }
                } else {
                    b_var7 = (((b_var6 as i32) & 0x1fi32) as u8);
                    151
                }
            }
            146 => {
                slots[0x740 / 8] = pc_var13;
                147
            }
            // LAB_06d67d90
            147 => {
                if (u_var9 == 0x1au32) {
                    slots[0x748 / 8] = 30_723;
                    149
                } else {
                    148
                }
            }
            148 => {
                if (u_var9 != 0x1du32) {
                    142
                } else {
                    slots[0x748 / 8] = 30_725;
                    149
                }
            }
            // LAB_06d67c6d
            149 => {
                u_var9 = (u_var12 & 0x1fu32);
                b_var7 = (u_var9 as u8);
                if (((0x1f000000u64).wrapping_shr((u_var9) as u32) & 1u64) == 0u64) {
                    if (((0xe0000000u64).wrapping_shr((u_var9) as u32) & 1u64) != 0u64) {
                        150
                    } else {
                        144
                    }
                } else {
                    slots[0x750 / 8] = 30_517;
                    151
                }
            }
            // LAB_06d67c92
            150 => {
                slots[0x750 / 8] = 30_518;
                145
            }
            151 => {
                pc_var13 = 30_890;
                if (((0xff000000u64).wrapping_shr((b_var7 as i32) as u32) & 1u64) == 0u64) {
                    pc_var13 = 30_891;
                    152
                } else {
                    152
                }
            }
            152 => {
                slots[0x758 / 8] = pc_var13;
                161
            }
            // LAB_06d67e48
            153 => {
                u_var9 = (u_var12 & 0x1fu32);
                if (u_var9 == 1u32) {
                    slots[0x740 / 8] = 30_411;
                    155
                } else {
                    if (u_var9 == 2u32) {
                        slots[0x740 / 8] = 30_412;
                        155
                    } else {
                        if (((0xc00u64).wrapping_shr((u_var9) as u32) & 1u64) == 0u64) {
                            if (((0x3e0u64).wrapping_shr((u_var9) as u32) & 1u64) == 0u64) {
                                154
                            } else {
                                slots[0x740 / 8] = 30_413;
                                155
                            }
                        } else {
                            slots[0x740 / 8] = 30_414;
                            155
                        }
                    }
                }
            }
            // LAB_06d69360
            154 => {
                slots[0x740 / 8] = 30_421;
                if ((u_var4 as i32) == 1i32) {
                    if ((u_var12 & 0x1fu32) == 3u32) {
                        72
                    } else {
                        65
                    }
                } else {
                    141
                }
            }
            // LAB_06d6926a
            155 => {
                u_var9 = (u_var12 & 0x1fu32);
                if (u_var9 == 1u32) {
                    slots[0x748 / 8] = 30_716;
                    157
                } else {
                    if (u_var9 == 2u32) {
                        slots[0x748 / 8] = 30_717;
                        157
                    } else {
                        if (((0xc00u64).wrapping_shr((u_var9) as u32) & 1u64) != 0u64) {
                            slots[0x748 / 8] = 30_719;
                            157
                        } else {
                            if (((0x3e0u64).wrapping_shr((u_var9) as u32) & 1u64) != 0u64) {
                                slots[0x748 / 8] = 30_718;
                                157
                            } else {
                                slots[0x748 / 8] = 30_726;
                                if (u_var9 != 11u32) {
                                    158
                                } else {
                                    156
                                }
                            }
                        }
                    }
                }
            }
            // LAB_06d6928c
            156 => {
                slots[0x750 / 8] = 30_515;
                160
            }
            // LAB_06d69283
            157 => {
                if (u_var9 == 11u32) {
                    156
                } else {
                    158
                }
            }
            // LAB_06d693d0
            158 => {
                if (((0x3e0u64).wrapping_shr((u_var12 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    159
                } else {
                    slots[0x750 / 8] = 30_514;
                    160
                }
            }
            // LAB_06d693e1
            159 => {
                u_var15 = ((6i64).wrapping_shr((u_var12 & 0x1fu32) as u32) as u64);
                70
            }
            // LAB_06d68ab5
            160 => {
                slots[0x758 / 8] = 30_891;
                161
            }
            161 => {
                slots[0x760 / 8] = 30_901;
                if ((u_var4 as i32) == 2i32) {
                    u_var12 = (u_var12 & 0x1fu32);
                    b_var16 =
                        (((0xfe6u64).wrapping_shr(((u_var12 as i8) as i32) as u32) & 1u64) == 0u64);
                    pc_var13 = 30_893;
                    if b_var16 {
                        pc_var13 = 30_894;
                        162
                    } else {
                        162
                    }
                } else {
                    slots[0x768 / 8] = 30_894;
                    slots[0x770 / 8] = 30_563;
                    167
                }
            }
            162 => {
                slots[0x768 / 8] = pc_var13;
                pc_var13 = 30_563;
                if !(b_var16) {
                    pc_var13 = 30_564;
                    163
                } else {
                    163
                }
            }
            163 => {
                slots[0x770 / 8] = pc_var13;
                if (((0x3e0u64).wrapping_shr((u_var12) as u32) & 1u64) == 0u64) {
                    if (((6u64).wrapping_shr((u_var12) as u32) & 1u64) == 0u64) {
                        167
                    } else {
                        164
                    }
                } else {
                    slots[0x778 / 8] = 31_086;
                    165
                }
            }
            // LAB_06d68df0
            164 => {
                slots[0x778 / 8] = 31_087;
                168
            }
            // LAB_06d685af
            165 => {
                if (((0xfe6u64).wrapping_shr((u_var14 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    82
                } else {
                    166
                }
            }
            // LAB_06d685c4
            166 => {
                slots[0x780 / 8] = 31_068;
                83
            }
            // LAB_06d67cfc
            167 => {
                slots[0x778 / 8] = 31_084;
                if ((u_var4 as i32) == 0i32) {
                    if (((0x3000000u64).wrapping_shr((u_var14 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        slots[0x780 / 8] = 31_068;
                        slots[0x788 / 8] = 31_065;
                        171
                    } else {
                        slots[0x780 / 8] = 31_069;
                        170
                    }
                } else {
                    168
                }
            }
            // LAB_06d68dfb
            168 => {
                if ((u_var4 as i32) == 1i32) {
                    u_var12 = (u_var14 & 0x1fu32);
                    81
                } else {
                    if ((u_var4 as i32) == 2i32) {
                        165
                    } else {
                        slots[0x780 / 8] = 31_068;
                        if ((u_var4 as i32) == 0i32) {
                            if (((0x3000000u64).wrapping_shr((u_var14 & 0x1fu32) as u32) & 1u64)
                                != 0u64)
                            {
                                170
                            } else {
                                169
                            }
                        } else {
                            if ((u_var4 as i32) == 1i32) {
                                85
                            } else {
                                169
                            }
                        }
                    }
                }
            }
            // LAB_06d68e40
            169 => {
                slots[0x788 / 8] = 31_065;
                if ((u_var4 as i32) != 0i32) {
                    173
                } else {
                    171
                }
            }
            // LAB_06d67d30
            170 => {
                slots[0x788 / 8] = 31_063;
                171
            }
            171 => {
                if (((0xff000000u64).wrapping_shr((u_var14 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    173
                } else {
                    172
                }
            }
            // LAB_06d67d50
            172 => {
                slots[0x790 / 8] = 30_957;
                174
            }
            // LAB_06d68611
            173 => {
                slots[0x790 / 8] = 30_956;
                174
            }
            174 => {
                if (((u_var5 as i32) == 0i32) && (((u_var3 as i32) & 0x1fi32) == 2i32)) {
                    if ((u_var4 as i32) != 1i32) {
                        if (((u_var4 as i32) != 2i32)
                            || (((0xfe6u64).wrapping_shr((u_var14 & 0x1fu32) as u32) & 1u64)
                                == 0u64))
                        {
                            175
                        } else {
                            222
                        }
                    } else {
                        u_var9 = (u_var14 & 0x1fu32);
                        if (u_var9 != 10u32) {
                            if (((0x9f8f800u64).wrapping_shr((u_var9) as u32) & 1u64) == 0u64) {
                                if (((0xf0000000u64).wrapping_shr(((u_var9 as i8) as i32) as u32)
                                    & 1u64)
                                    != 0u64)
                                {
                                    222
                                } else {
                                    175
                                }
                            } else {
                                slots[0x798 / 8] = 30_835;
                                177
                            }
                        } else {
                            slots[0x798 / 8] = 30_834;
                            223
                        }
                    }
                } else {
                    175
                }
            }
            // LAB_06d675d0
            175 => {
                slots[0x798 / 8] = 30_833;
                176
            }
            // LAB_06d675db
            176 => {
                if ((u_var4 as i32) == 1i32) {
                    if ((u_var14 & 0x1fu32) == 10u32) {
                        223
                    } else {
                        177
                    }
                } else {
                    if ((u_var4 as i32) == 2i32) {
                        u_var9 = (u_var14 & 0x1fu32);
                        pc_var13 = 30_837;
                        if (((0xfe6u64).wrapping_shr(((u_var9 as i8) as i32) as u32) & 1u64)
                            != 0u64)
                        {
                            pc_var13 = 30_839;
                            179
                        } else {
                            179
                        }
                    } else {
                        slots[0x7a0 / 8] = 30_837;
                        180
                    }
                }
            }
            // LAB_06d68e96
            177 => {
                pc_var13 = 30_839;
                if (((0xf0000000u64).wrapping_shr(((b_var6 as i32) & 0x1fi32) as u32) & 1u64)
                    == 0u64)
                {
                    pc_var13 = 30_837;
                    178
                } else {
                    178
                }
            }
            178 => {
                slots[0x7a0 / 8] = pc_var13;
                224
            }
            179 => {
                slots[0x7a0 / 8] = pc_var13;
                if (((0xc00u64).wrapping_shr((u_var9) as u32) & 1u64) == 0u64) {
                    u_var15 = ((0x3e6i64).wrapping_shr((u_var9) as u32) as u64);
                    225
                } else {
                    226
                }
            }
            // LAB_06d675fa
            180 => {
                slots[0x7a8 / 8] = 31_176;
                181
            }
            // LAB_06d67605
            181 => {
                if ((u_var4 as i32) == 0i32) {
                    pc_var13 = 31_077;
                    if (((0xff000000u64).wrapping_shr(((b_var6 as i32) & 0x1fi32) as u32) & 1u64)
                        != 0u64)
                    {
                        pc_var13 = 31_076;
                        183
                    } else {
                        183
                    }
                } else {
                    if ((u_var4 as i32) == 1i32) {
                        227
                    } else {
                        slots[0x7b0 / 8] = 31_077;
                        if ((u_var4 as i32) != 2i32) {
                            184
                        } else {
                            if (((0xc00u64).wrapping_shr((u_var14 & 0x1fu32) as u32) & 1u64)
                                == 0u64)
                            {
                                u_var15 =
                                    ((0x3e6i64).wrapping_shr((u_var14 & 0x1fu32) as u32) as u64);
                                229
                            } else {
                                182
                            }
                        }
                    }
                }
            }
            // LAB_06d68a58
            182 => {
                slots[0x7b8 / 8] = 30_754;
                185
            }
            183 => {
                slots[0x7b0 / 8] = pc_var13;
                184
            }
            // LAB_06d67639
            184 => {
                slots[0x7b8 / 8] = 30_752;
                185
            }
            // LAB_06d67644
            185 => {
                if ((u_var4 as i32) == 2i32) {
                    if (((0x3e0u64).wrapping_shr((u_var14 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((0xc06u64).wrapping_shr((u_var14 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            slots[0x7c0 / 8] = 30_971;
                            pc_var13 = 30_579;
                            186
                        } else {
                            slots[0x7c0 / 8] = 30_969;
                            pc_var13 = 30_577;
                            186
                        }
                    } else {
                        slots[0x7c0 / 8] = 30_970;
                        slots[0x7c8 / 8] = 30_578;
                        slots[0x7d0 / 8] = 30_744;
                        188
                    }
                } else {
                    if ((u_var4 as i32) == 1i32) {
                        230
                    } else {
                        slots[0x7c0 / 8] = 30_971;
                        slots[0x7c8 / 8] = 30_579;
                        if ((u_var4 as i32) != 0i32) {
                            187
                        } else {
                            slots[0x7d8 / 8] = 30_531;
                            pc_var13 = 30_744;
                            if (((0xff000000u64).wrapping_shr(((b_var6 as i32) & 0x1fi32) as u32)
                                & 1u64)
                                != 0u64)
                            {
                                pc_var13 = 30_745;
                                198
                            } else {
                                198
                            }
                        }
                    }
                }
            }
            186 => {
                slots[0x7c8 / 8] = pc_var13;
                187
            }
            // LAB_06d68429
            187 => {
                slots[0x7d0 / 8] = 30_744;
                if ((u_var4 as i32) != 2i32) {
                    slots[0x7d8 / 8] = 30_531;
                    if ((u_var4 as i32) != 1i32) {
                        199
                    } else {
                        239
                    }
                } else {
                    188
                }
            }
            188 => {
                if (((0x3e0u64).wrapping_shr((u_var14 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    if (((0xc06u64).wrapping_shr((u_var14 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        slots[0x7d8 / 8] = 30_531;
                        189
                    } else {
                        slots[0x7d8 / 8] = 30_529;
                        189
                    }
                } else {
                    slots[0x7d8 / 8] = 30_530;
                    slots[0x7e0 / 8] = 30_582;
                    190
                }
            }
            189 => {
                u_var9 = (u_var14 & 0x1fu32);
                if (((0xc06u64).wrapping_shr((u_var9) as u32) & 1u64) == 0u64) {
                    slots[0x7e0 / 8] = 30_583;
                    if (((0x3e0u64).wrapping_shr((u_var9) as u32) & 1u64) == 0u64) {
                        242
                    } else {
                        190
                    }
                } else {
                    slots[0x7e0 / 8] = 30_581;
                    if (((0x3e0u64).wrapping_shr((u_var9) as u32) & 1u64) == 0u64) {
                        241
                    } else {
                        190
                    }
                }
            }
            190 => {
                slots[0x7e8 / 8] = 30_534;
                191
            }
            // LAB_06d68294
            191 => {
                slots[0x7f0 / 8] = 30_746;
                if ((u_var4 as i32) != 2i32) {
                    slots[0x7f8 / 8] = 30_591;
                    if ((u_var4 as i32) != 1i32) {
                        201
                    } else {
                        192
                    }
                } else {
                    if (((0x3e0u64).wrapping_shr((u_var14 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        slots[0x7f8 / 8] = 30_590;
                        slots[0x800 / 8] = 30_586;
                        194
                    } else {
                        pc_var13 = 30_589;
                        b_var16 = (((0xc06u64)
                            .wrapping_shr((((u_var14 & 0x1fu32) as i8) as i32) as u32)
                            & 1u64)
                            != 0u64);
                        if !(b_var16) {
                            pc_var13 = 30_591;
                            195
                        } else {
                            195
                        }
                    }
                }
            }
            // LAB_06d682be
            192 => {
                if (((0x9f00000u64).wrapping_shr((u_var14 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    if (((0xf008fc00u64).wrapping_shr((u_var14 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        196
                    } else {
                        193
                    }
                } else {
                    247
                }
            }
            // LAB_06d682ea
            193 => {
                pc_var13 = 30_585;
                197
            }
            // LAB_06d68302
            194 => {
                slots[0x808 / 8] = 30_750;
                if ((u_var4 as i32) == 0i32) {
                    u_var9 =
                        ((0xff000000i64).wrapping_shr(((b_var6 as i32) & 0x1fi32) as u32) as u32);
                    203
                } else {
                    249
                }
            }
            195 => {
                slots[0x7f8 / 8] = pc_var13;
                if b_var16 {
                    193
                } else {
                    196
                }
            }
            // LAB_06d68c9c
            196 => {
                pc_var13 = 30_587;
                197
            }
            // LAB_06d682f1
            197 => {
                slots[0x800 / 8] = pc_var13;
                if ((u_var4 as i32) != 1i32) {
                    194
                } else {
                    248
                }
            }
            198 => {
                slots[0x7d0 / 8] = pc_var13;
                199
            }
            // LAB_06d676ad
            199 => {
                slots[0x7e0 / 8] = 30_583;
                slots[0x7e8 / 8] = 30_535;
                if ((u_var4 as i32) != 0i32) {
                    191
                } else {
                    slots[0x7f8 / 8] = 30_591;
                    pc_var13 = 30_746;
                    if (((0xff000000u64).wrapping_shr(((b_var6 as i32) & 0x1fi32) as u32) & 1u64)
                        != 0u64)
                    {
                        pc_var13 = 30_747;
                        200
                    } else {
                        200
                    }
                }
            }
            200 => {
                slots[0x7f0 / 8] = pc_var13;
                201
            }
            // LAB_06d67702
            201 => {
                slots[0x800 / 8] = 30_587;
                if ((u_var4 as i32) != 0i32) {
                    194
                } else {
                    u_var15 =
                        ((0xff000000i64).wrapping_shr(((b_var6 as i32) & 0x1fi32) as u32) as u64);
                    pc_var13 = 30_751;
                    u_var9 = (u_var15 as u32);
                    if ((u_var15 & 1u64) == 0u64) {
                        pc_var13 = 30_750;
                        202
                    } else {
                        202
                    }
                }
            }
            202 => {
                slots[0x808 / 8] = pc_var13;
                203
            }
            // LAB_06d67743
            203 => {
                if ((u_var9 & 1u32) == 0u32) {
                    249
                } else {
                    slots[0x810 / 8] = 30_749;
                    204
                }
            }
            // LAB_06d68bd0
            204 => {
                slots[0x818 / 8] = 30_543;
                if ((u_var4 as i32) == 2i32) {
                    208
                } else {
                    205
                }
            }
            // LAB_06d68340
            205 => {
                if ((u_var4 as i32) == 1i32) {
                    206
                } else {
                    slots[0x820 / 8] = 30_539;
                    if ((u_var4 as i32) != 0i32) {
                        213
                    } else {
                        pc_var13 = 30_854;
                        if (((0xff000000u64).wrapping_shr(((b_var6 as i32) & 0x1fi32) as u32)
                            & 1u64)
                            != 0u64)
                        {
                            pc_var13 = 30_855;
                            207
                        } else {
                            207
                        }
                    }
                }
            }
            // LAB_06d68d0b
            206 => {
                if (((0x9f00000u64).wrapping_shr((u_var14 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    u_var15 = ((0xf008fc00i64).wrapping_shr((u_var14 & 0x1fu32) as u32) as u64);
                    211
                } else {
                    251
                }
            }
            207 => {
                slots[0x828 / 8] = pc_var13;
                214
            }
            // LAB_06d6908b
            208 => {
                if (((0x3e0u64).wrapping_shr((u_var14 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    210
                } else {
                    209
                }
            }
            // LAB_06d688c0
            209 => {
                slots[0x820 / 8] = 30_538;
                213
            }
            // LAB_06d68d7b
            210 => {
                u_var15 = ((0xc06i64).wrapping_shr((u_var14 & 0x1fu32) as u32) as u64);
                211
            }
            // joined_r0x06d68d85
            211 => {
                if ((u_var15 & 1u64) == 0u64) {
                    pc_var13 = 30_539;
                    212
                } else {
                    pc_var13 = 30_537;
                    212
                }
            }
            212 => {
                slots[0x820 / 8] = pc_var13;
                if ((u_var4 as i32) == 1i32) {
                    252
                } else {
                    213
                }
            }
            // LAB_06d688cb
            213 => {
                slots[0x828 / 8] = 30_854;
                if (((u_var4 as i32) == 2i32)
                    && (((0xfe6u64).wrapping_shr((u_var14 & 0x1fu32) as u32) & 1u64) != 0u64))
                {
                    254
                } else {
                    214
                }
            }
            // LAB_06d68389
            214 => {
                slots[0x830 / 8] = 31_061;
                215
            }
            // LAB_06d68394
            215 => {
                if ((u_var5 as i32) == 0i32) {
                    217
                } else {
                    216
                }
            }
            // LAB_06d683a6
            216 => {
                pc_var13 = 30_734;
                218
            }
            // LAB_06d68399
            217 => {
                pc_var13 = 30_733;
                if (((u_var3 as i32) & 0x1fi32) != 0i32) {
                    216
                } else {
                    218
                }
            }
            218 => {
                slots[0x838 / 8] = pc_var13;
                if ((u_var4 as i32) == 0i32) {
                    if (((0xfc000000u64).wrapping_shr((u_var14 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        slots[0x840 / 8] = 31_183;
                        220
                    } else {
                        slots[0x840 / 8] = 31_184;
                        220
                    }
                } else {
                    if ((u_var4 as i32) == 1i32) {
                        if (((15u64).wrapping_shr((u_var14 & 0x1fu32) as u32) & 1u64) != 0u64) {
                            255
                        } else {
                            219
                        }
                    } else {
                        slots[0x840 / 8] = 31_183;
                        221
                    }
                }
            }
            // LAB_06d6881f
            219 => {
                slots[0x840 / 8] = 31_183;
                256
            }
            220 => {
                if (((0xff000000u64).wrapping_shr((u_var14 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    257
                } else {
                    221
                }
            }
            221 => {
                slots[0x848 / 8] = 31_185;
                return;
            }
            // LAB_06d69189
            222 => {
                slots[0x798 / 8] = 30_836;
                176
            }
            // LAB_06d68a06
            223 => {
                slots[0x7a0 / 8] = 30_838;
                224
            }
            // LAB_06d68a11
            224 => {
                u_var9 = (u_var14 & 0x1fu32);
                if (u_var9 != 0x1cu32) {
                    if (u_var9 == 0x1fu32) {
                        226
                    } else {
                        u_var15 = ((0x60000000i64).wrapping_shr((u_var9) as u32) as u64);
                        225
                    }
                } else {
                    slots[0x7a8 / 8] = 31_175;
                    227
                }
            }
            // joined_r0x06d68c35
            225 => {
                if ((u_var15 & 1u64) == 0u64) {
                    180
                } else {
                    slots[0x7a8 / 8] = 31_173;
                    181
                }
            }
            // LAB_06d68a70
            226 => {
                slots[0x7a8 / 8] = 31_174;
                181
            }
            // LAB_06d68632
            227 => {
                u_var9 = (u_var14 & 0x1fu32);
                pc_var13 = 31_077;
                if (((0x3efu64).wrapping_shr(((u_var9 as i8) as i32) as u32) & 1u64) != 0u64) {
                    pc_var13 = 31_076;
                    228
                } else {
                    228
                }
            }
            228 => {
                slots[0x7b0 / 8] = pc_var13;
                if (((0x9f8f800u64).wrapping_shr((u_var9) as u32) & 1u64) == 0u64) {
                    if (u_var9 == 0x1fu32) {
                        182
                    } else {
                        u_var15 = ((0x70000000i64).wrapping_shr((u_var9) as u32) as u64);
                        229
                    }
                } else {
                    slots[0x7b8 / 8] = 30_753;
                    230
                }
            }
            // joined_r0x06d68884
            229 => {
                if ((u_var15 & 1u64) == 0u64) {
                    184
                } else {
                    slots[0x7b8 / 8] = 30_755;
                    185
                }
            }
            // LAB_06d6867f
            230 => {
                if (((0x9f00000u64).wrapping_shr((u_var14 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    pc_var13 = 30_969;
                    if (((0xf008fc00u64).wrapping_shr((((u_var14 & 0x1fu32) as i8) as i32) as u32)
                        & 1u64)
                        == 0u64)
                    {
                        pc_var13 = 30_971;
                        235
                    } else {
                        235
                    }
                } else {
                    slots[0x7c0 / 8] = 30_968;
                    231
                }
            }
            // LAB_06d6869a
            231 => {
                slots[0x7c8 / 8] = 30_576;
                slots[0x7d8 / 8] = 30_528;
                pc_var13 = 30_745;
                if (((0x3efu64).wrapping_shr(((b_var6 as i32) & 0x1fi32) as u32) & 1u64) == 0u64) {
                    pc_var13 = 30_744;
                    232
                } else {
                    232
                }
            }
            232 => {
                slots[0x7d0 / 8] = pc_var13;
                233
            }
            // LAB_06d686d6
            233 => {
                slots[0x7e0 / 8] = 30_580;
                slots[0x7e8 / 8] = 30_532;
                pc_var13 = 30_747;
                if (((0x3efu64).wrapping_shr(((b_var6 as i32) & 0x1fi32) as u32) & 1u64) == 0u64) {
                    pc_var13 = 30_746;
                    234
                } else {
                    234
                }
            }
            234 => {
                slots[0x7f0 / 8] = pc_var13;
                246
            }
            235 => {
                slots[0x7c0 / 8] = pc_var13;
                if (((0x9f00000u64).wrapping_shr((u_var14 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    231
                } else {
                    s_var8 = ((u_var14 & 0x1fu32) as i8);
                    u_var15 = ((0xf008fc00i64).wrapping_shr((s_var8 as i32) as u32) as u64);
                    pc_var13 = 30_577;
                    if ((u_var15 & 1u64) == 0u64) {
                        pc_var13 = 30_579;
                        236
                    } else {
                        236
                    }
                }
            }
            236 => {
                slots[0x7c8 / 8] = pc_var13;
                pc_var13 = 30_744;
                if (((0x3efu64).wrapping_shr((s_var8 as i32) as u32) & 1u64) != 0u64) {
                    pc_var13 = 30_745;
                    237
                } else {
                    237
                }
            }
            237 => {
                slots[0x7d0 / 8] = pc_var13;
                pc_var13 = 30_529;
                if ((u_var15 & 1u64) == 0u64) {
                    pc_var13 = 30_531;
                    238
                } else {
                    238
                }
            }
            238 => {
                slots[0x7d8 / 8] = pc_var13;
                239
            }
            // LAB_06d68453
            239 => {
                if (((0x9f00000u64).wrapping_shr((u_var14 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    233
                } else {
                    pc_var13 = 30_581;
                    b_var16 = (((0xf008fc00u64)
                        .wrapping_shr((((u_var14 & 0x1fu32) as i8) as i32) as u32)
                        & 1u64)
                        == 0u64);
                    if b_var16 {
                        pc_var13 = 30_583;
                        240
                    } else {
                        240
                    }
                }
            }
            240 => {
                slots[0x7e0 / 8] = pc_var13;
                if b_var16 {
                    242
                } else {
                    241
                }
            }
            // LAB_06d6849d
            241 => {
                pc_var13 = 30_533;
                243
            }
            // LAB_06d68c5b
            242 => {
                pc_var13 = 30_535;
                243
            }
            243 => {
                slots[0x7e8 / 8] = pc_var13;
                if ((u_var4 as i32) != 1i32) {
                    191
                } else {
                    s_var8 = ((u_var14 & 0x1fu32) as i8);
                    pc_var13 = 30_746;
                    if (((0x3efu64).wrapping_shr((s_var8 as i32) as u32) & 1u64) != 0u64) {
                        pc_var13 = 30_747;
                        244
                    } else {
                        244
                    }
                }
            }
            244 => {
                slots[0x7f0 / 8] = pc_var13;
                if (((0x9f00000u64).wrapping_shr((u_var14 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    pc_var13 = 30_589;
                    if (((0xf008fc00u64).wrapping_shr((s_var8 as i32) as u32) & 1u64) == 0u64) {
                        pc_var13 = 30_591;
                        245
                    } else {
                        245
                    }
                } else {
                    246
                }
            }
            245 => {
                slots[0x7f8 / 8] = pc_var13;
                192
            }
            246 => {
                slots[0x7f8 / 8] = 30_588;
                247
            }
            // LAB_06d6871d
            247 => {
                slots[0x800 / 8] = 30_584;
                248
            }
            // LAB_06d68728
            248 => {
                if (((0x3efu64).wrapping_shr((u_var14 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x808 / 8] = 30_750;
                    249
                } else {
                    slots[0x808 / 8] = 30_751;
                    slots[0x810 / 8] = 30_749;
                    250
                }
            }
            // LAB_06d68316
            249 => {
                slots[0x810 / 8] = 30_748;
                if ((u_var4 as i32) == 2i32) {
                    if (((0x3e0u64).wrapping_shr((u_var14 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((0xc06u64).wrapping_shr((u_var14 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            slots[0x818 / 8] = 30_543;
                            208
                        } else {
                            slots[0x818 / 8] = 30_541;
                            210
                        }
                    } else {
                        slots[0x818 / 8] = 30_542;
                        209
                    }
                } else {
                    if ((u_var4 as i32) == 1i32) {
                        250
                    } else {
                        slots[0x818 / 8] = 30_543;
                        205
                    }
                }
            }
            // LAB_06d6874e
            250 => {
                if (((0x9f00000u64).wrapping_shr((u_var14 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    if (((0xf008fc00u64).wrapping_shr((u_var14 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        204
                    } else {
                        slots[0x818 / 8] = 30_541;
                        206
                    }
                } else {
                    slots[0x818 / 8] = 30_540;
                    251
                }
            }
            // LAB_06d68769
            251 => {
                slots[0x820 / 8] = 30_536;
                252
            }
            // LAB_06d68774
            252 => {
                u_var9 = (u_var14 & 0x1fu32);
                pc_var13 = 30_854;
                if (((0x3efu64).wrapping_shr(((u_var9 as i8) as i32) as u32) & 1u64) != 0u64) {
                    pc_var13 = 30_855;
                    253
                } else {
                    253
                }
            }
            253 => {
                slots[0x828 / 8] = pc_var13;
                if (((0x9f8fc00u64).wrapping_shr((u_var9) as u32) & 1u64) == 0u64) {
                    if (((0xf0000000u64).wrapping_shr((u_var9) as u32) & 1u64) == 0u64) {
                        214
                    } else {
                        254
                    }
                } else {
                    slots[0x830 / 8] = 31_060;
                    if ((u_var5 as i32) == 0i32) {
                        217
                    } else {
                        slots[0x838 / 8] = 30_734;
                        if (((15u64).wrapping_shr((u_var9) as u32) & 1u64) == 0u64) {
                            219
                        } else {
                            255
                        }
                    }
                }
            }
            // LAB_06d688f5
            254 => {
                slots[0x830 / 8] = 31_062;
                215
            }
            // LAB_06d687d4
            255 => {
                slots[0x840 / 8] = 31_184;
                256
            }
            // joined_r0x06d687e8
            256 => {
                if (((14u64).wrapping_shr(((u_var1 as i32) & 0x1fi32) as u32) & 1u64) != 0u64) {
                    slots[0x848 / 8] = 31_187;
                    return;
                } else {
                    if (((u_var1 as i32) & 0x1fi32) == 0i32) {
                        257
                    } else {
                        slots[0x848 / 8] = 31_185;
                        return;
                    }
                }
            }
            // LAB_06d683e9
            257 => {
                slots[0x848 / 8] = 31_186;
                return;
            }
            _ => unreachable!(),
        };
    }
}

pub(crate) fn _nv005984rm(slots: &mut Slots, input: Input) {
    let mut b_var4: u8 = 0;
    let mut b_var7: u8 = 0;
    let mut b_var14: bool = false;
    let mut pc_var13: u32 = 0;
    let mut s_var6: i8 = 0;
    let mut u_var1: u16 = 0;
    let mut u_var2: u16 = 0;
    let mut u_var3: u16 = 0;
    let mut u_var5: u64 = 0;
    let mut u_var8: u32 = 0;
    let mut u_var9: u32 = 0;
    let mut u_var10: u32 = 0;
    let mut u_var11: u32 = 0;
    let mut u_var12: u32 = 0;
    let mut block = 0;
    loop {
        block = match block {
            0 => {
                u_var1 = input.chip;
                u_var2 = input.rm;
                u_var3 = ((u_var1 as i32).wrapping_shr((5i32) as u32) as u16);
                u_var12 = (u_var1 as u32);
                u_var11 = (u_var1 as u32);
                u_var10 = (u_var1 as u32);
                b_var4 = (u_var1 as u8);
                if ((u_var3 as i32) == 1i32) {
                    u_var8 = (u_var12 & 0x1fu32);
                    pc_var13 = 30_683;
                    if (((0x8080000u64).wrapping_shr(((u_var8 as i8) as i32) as u32) & 1u64)
                        != 0u64)
                    {
                        pc_var13 = 30_682;
                        34
                    } else {
                        34
                    }
                } else {
                    slots[0x850 / 8] = 30_683;
                    if ((u_var3 as i32) == 2i32) {
                        u_var8 = (u_var12 & 0x1fu32);
                        if (((0xc00u64).wrapping_shr((u_var8) as u32) & 1u64) == 0u64) {
                            if (((0x3e0u64).wrapping_shr((u_var8) as u32) & 1u64) == 0u64) {
                                if (((2u32).wrapping_shr((u_var8) as u32) & 1u32) == 0u32) {
                                    if (u_var8 != 2u32) {
                                        1
                                    } else {
                                        5
                                    }
                                } else {
                                    4
                                }
                            } else {
                                slots[0x858 / 8] = 30_572;
                                6
                            }
                        } else {
                            slots[0x858 / 8] = 30_573;
                            6
                        }
                    } else {
                        1
                    }
                }
            }
            // LAB_06d697d9
            1 => {
                slots[0x858 / 8] = 30_565;
                2
            }
            // LAB_06d697e4
            2 => {
                if ((u_var3 as i32) == 1i32) {
                    35
                } else {
                    if ((u_var3 as i32) == 2i32) {
                        6
                    } else {
                        if ((u_var3 as i32) != 0i32) {
                            8
                        } else {
                            u_var5 =
                                ((0xc0000000i64).wrapping_shr((u_var11 & 0x1fu32) as u32) as u64);
                            3
                        }
                    }
                }
            }
            // joined_r0x06d6995f
            3 => {
                if ((u_var5 & 1u64) == 0u64) {
                    8
                } else {
                    slots[0x860 / 8] = 30_283;
                    9
                }
            }
            // LAB_06d6a495
            4 => {
                slots[0x858 / 8] = 30_569;
                2
            }
            // LAB_06d6a653
            5 => {
                slots[0x858 / 8] = 30_570;
                2
            }
            // LAB_06d69ff0
            6 => {
                if (((0x3e6u64).wrapping_shr((u_var12 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    8
                } else {
                    7
                }
            }
            // LAB_06d6a000
            7 => {
                slots[0x860 / 8] = 30_282;
                9
            }
            // LAB_06d69812
            8 => {
                slots[0x860 / 8] = 30_280;
                9
            }
            9 => {
                if ((u_var3 as i32) != 2i32) {
                    37
                } else {
                    if ((u_var11 & 0x1fu32) == 10u32) {
                        slots[0x868 / 8] = 30_963;
                        11
                    } else {
                        pc_var13 = 30_962;
                        if ((u_var11 & 0x1fu32) == 11u32) {
                            pc_var13 = 30_964;
                            10
                        } else {
                            10
                        }
                    }
                }
            }
            10 => {
                slots[0x868 / 8] = pc_var13;
                11
            }
            // LAB_06d699a4
            11 => {
                u_var9 = (u_var11 & 0x1fu32);
                u_var5 = ((0xc00i64).wrapping_shr(((u_var9 as i8) as i32) as u32) as u64);
                u_var8 = ((u_var5 as u32) & 1u32);
                if ((u_var5 & 1u64) == 0u64) {
                    if (((0x3e0u64).wrapping_shr((u_var9) as u32) & 1u64) == 0u64) {
                        if (u_var9 == 1u32) {
                            13
                        } else {
                            if (u_var9 != 2u32) {
                                38
                            } else {
                                12
                            }
                        }
                    } else {
                        slots[0x870 / 8] = 30_779;
                        15
                    }
                } else {
                    slots[0x870 / 8] = 30_780;
                    15
                }
            }
            // LAB_06d6a7d6
            12 => {
                slots[0x870 / 8] = 30_777;
                14
            }
            // LAB_06d6a7e6
            13 => {
                slots[0x870 / 8] = 30_776;
                14
            }
            // LAB_06d6a75b
            14 => {
                if ((u_var3 as i32) == 1i32) {
                    40
                } else {
                    if ((u_var3 as i32) != 2i32) {
                        50
                    } else {
                        u_var8 = (((0xc00i64).wrapping_shr(((b_var4 as i32) & 0x1fi32) as u32)
                            as u32)
                            & 1u32);
                        15
                    }
                }
            }
            15 => {
                pc_var13 = 30_768;
                if (((0xfe6u64).wrapping_shr(((b_var4 as i32) & 0x1fi32) as u32) & 1u64) != 0u64) {
                    pc_var13 = 30_767;
                    16
                } else {
                    16
                }
            }
            16 => {
                slots[0x878 / 8] = pc_var13;
                17
            }
            // LAB_06d69898
            17 => {
                u_var11 = (u_var11 & 0x1fu32);
                if (u_var8 == 0u32) {
                    if (((0x3e0u64).wrapping_shr((u_var11) as u32) & 1u64) == 0u64) {
                        if (((6u64).wrapping_shr((u_var11) as u32) & 1u64) == 0u64) {
                            25
                        } else {
                            slots[0x880 / 8] = 30_469;
                            53
                        }
                    } else {
                        slots[0x880 / 8] = 30_470;
                        26
                    }
                } else {
                    slots[0x880 / 8] = 30_471;
                    18
                }
            }
            // LAB_06d698ac
            18 => {
                slots[0x888 / 8] = 30_635;
                19
            }
            // LAB_06d6a3c3
            19 => {
                b_var7 = (u_var11 as u8);
                slots[0x890 / 8] = 30_912;
                20
            }
            // LAB_06d6a335
            20 => {
                b_var14 = (((0xfe6u64).wrapping_shr((b_var7 as i32) as u32) & 1u64) == 0u64);
                pc_var13 = 30_907;
                if b_var14 {
                    pc_var13 = 30_906;
                    21
                } else {
                    21
                }
            }
            21 => {
                slots[0x898 / 8] = pc_var13;
                if b_var14 {
                    22
                } else {
                    slots[0x8a0 / 8] = 30_316;
                    23
                }
            }
            // LAB_06d6a238
            22 => {
                slots[0x8a0 / 8] = 30_314;
                if ((u_var3 as i32) == 1i32) {
                    59
                } else {
                    if ((u_var3 as i32) != 2i32) {
                        29
                    } else {
                        b_var7 = (((b_var4 as i32) & 0x1fi32) as u8);
                        23
                    }
                }
            }
            23 => {
                pc_var13 = 30_909;
                if (((0x26u64).wrapping_shr((b_var7 as i32) as u32) & 1u64) != 0u64) {
                    pc_var13 = 30_910;
                    24
                } else {
                    24
                }
            }
            24 => {
                slots[0x8a8 / 8] = pc_var13;
                pc_var13 = 30_941;
                if (((6u64).wrapping_shr((b_var7 as i32) as u32) & 1u64) == 0u64) {
                    pc_var13 = 30_940;
                    30
                } else {
                    30
                }
            }
            // LAB_06d6a500
            25 => {
                slots[0x880 / 8] = 30_465;
                if ((u_var3 as i32) == 1i32) {
                    u_var11 = (u_var10 & 0x1fu32);
                    if (u_var11 != 3u32) {
                        44
                    } else {
                        slots[0x888 / 8] = 30_637;
                        48
                    }
                } else {
                    52
                }
            }
            // LAB_06d6a3a8
            26 => {
                if (((0x3e0u64).wrapping_shr((u_var11) as u32) & 1u64) != 0u64) {
                    slots[0x888 / 8] = 30_634;
                    19
                } else {
                    pc_var13 = 30_629;
                    if (((6u64).wrapping_shr(((u_var11 as i8) as i32) as u32) & 1u64) != 0u64) {
                        pc_var13 = 30_633;
                        27
                    } else {
                        27
                    }
                }
            }
            27 => {
                slots[0x888 / 8] = pc_var13;
                28
            }
            // LAB_06d69c4b
            28 => {
                slots[0x890 / 8] = 30_912;
                if ((u_var3 as i32) == 2i32) {
                    b_var7 = (((b_var4 as i32) & 0x1fi32) as u8);
                    20
                } else {
                    slots[0x898 / 8] = 30_906;
                    slots[0x8a0 / 8] = 30_314;
                    if ((u_var3 as i32) == 1i32) {
                        59
                    } else {
                        29
                    }
                }
            }
            // LAB_06d69c80
            29 => {
                slots[0x8a8 / 8] = 30_909;
                pc_var13 = 30_940;
                30
            }
            30 => {
                slots[0x8b0 / 8] = pc_var13;
                slots[0x8b8 / 8] = 30_207;
                if ((u_var3 as i32) == 2i32) {
                    if (((0xc06u64).wrapping_shr((u_var10 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((0x3e0u64).wrapping_shr((u_var10 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            31
                        } else {
                            33
                        }
                    } else {
                        32
                    }
                } else {
                    31
                }
            }
            // LAB_06d69cae
            31 => {
                slots[0x8c0 / 8] = 31_082;
                64
            }
            // LAB_06d69fb8
            32 => {
                slots[0x8c0 / 8] = 31_080;
                64
            }
            // LAB_06d69fa1
            33 => {
                slots[0x8c0 / 8] = 31_081;
                64
            }
            34 => {
                slots[0x850 / 8] = pc_var13;
                if (u_var8 == 10u32) {
                    slots[0x858 / 8] = 30_567;
                    35
                } else {
                    if (u_var8 != 0x1cu32) {
                        if (u_var8 == 0x1fu32) {
                            slots[0x858 / 8] = 30_571;
                            35
                        } else {
                            if (((0x3e0u64).wrapping_shr((u_var8) as u32) & 1u64) == 0u64) {
                                if (((0x9f00000u64).wrapping_shr((u_var8) as u32) & 1u64) == 0u64) {
                                    if (((0x8f800u64).wrapping_shr((u_var8) as u32) & 1u64) == 0u64)
                                    {
                                        if (u_var8 == 0x1du32) {
                                            4
                                        } else {
                                            if (u_var8 == 0x1eu32) {
                                                5
                                            } else {
                                                1
                                            }
                                        }
                                    } else {
                                        slots[0x858 / 8] = 30_568;
                                        35
                                    }
                                } else {
                                    slots[0x858 / 8] = 30_566;
                                    35
                                }
                            } else {
                                slots[0x858 / 8] = 30_575;
                                35
                            }
                        }
                    } else {
                        slots[0x858 / 8] = 30_574;
                        36
                    }
                }
            }
            // LAB_06d698fb
            35 => {
                if (((0x19f8f800u64).wrapping_shr((u_var12 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    if (((0x60000000u64).wrapping_shr((u_var12 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        7
                    } else {
                        u_var5 = ((0x7efi64).wrapping_shr((u_var11 & 0x1fu32) as u32) as u64);
                        3
                    }
                } else {
                    36
                }
            }
            36 => {
                slots[0x860 / 8] = 30_281;
                37
            }
            // LAB_06d69827
            37 => {
                slots[0x868 / 8] = 30_962;
                if ((u_var3 as i32) == 0i32) {
                    u_var8 = (u_var11 & 0x1fu32);
                    if (u_var8 == 0x1du32) {
                        slots[0x870 / 8] = 30_784;
                        50
                    } else {
                        if (((0x3000000u64).wrapping_shr((u_var8) as u32) & 1u64) == 0u64) {
                            if (((0x1c000000u64).wrapping_shr((u_var8) as u32) & 1u64) == 0u64) {
                                38
                            } else {
                                slots[0x870 / 8] = 30_783;
                                50
                            }
                        } else {
                            slots[0x870 / 8] = 30_782;
                            49
                        }
                    }
                } else {
                    if ((u_var3 as i32) != 1i32) {
                        if ((u_var3 as i32) == 2i32) {
                            11
                        } else {
                            38
                        }
                    } else {
                        u_var8 = (u_var11 & 0x1fu32);
                        if (u_var8 == 3u32) {
                            slots[0x870 / 8] = 30_787;
                            40
                        } else {
                            if (u_var8 == 10u32) {
                                slots[0x870 / 8] = 30_774;
                                42
                            } else {
                                if (u_var8 == 0x1cu32) {
                                    slots[0x870 / 8] = 30_781;
                                    40
                                } else {
                                    if (u_var8 == 0x1fu32) {
                                        slots[0x870 / 8] = 30_778;
                                        40
                                    } else {
                                        if (u_var8 == 0x14u32) {
                                            slots[0x870 / 8] = 30_769;
                                            40
                                        } else {
                                            if (u_var8 == 0x15u32) {
                                                slots[0x870 / 8] = 30_770;
                                                40
                                            } else {
                                                if (u_var8 == 0x16u32) {
                                                    slots[0x870 / 8] = 30_771;
                                                    40
                                                } else {
                                                    if (u_var8 == 0x17u32) {
                                                        slots[0x870 / 8] = 30_772;
                                                        40
                                                    } else {
                                                        if (u_var8 == 0x18u32) {
                                                            slots[0x870 / 8] = 30_773;
                                                            40
                                                        } else {
                                                            if (((6u64)
                                                                .wrapping_shr((u_var8) as u32)
                                                                & 1u64)
                                                                == 0u64)
                                                            {
                                                                if (((0x8080000u64)
                                                                    .wrapping_shr((u_var8) as u32)
                                                                    & 1u64)
                                                                    == 0u64)
                                                                {
                                                                    if (((0x3e0u64).wrapping_shr(
                                                                        (u_var8) as u32,
                                                                    ) & 1u64)
                                                                        == 0u64)
                                                                    {
                                                                        if (((0xf800u64)
                                                                            .wrapping_shr(
                                                                                (u_var8) as u32,
                                                                            )
                                                                            & 1u64)
                                                                            == 0u64)
                                                                        {
                                                                            if (u_var8 != 0x1du32) {
                                                                                if (u_var8
                                                                                    != 0x1eu32)
                                                                                {
                                                                                    38
                                                                                } else {
                                                                                    12
                                                                                }
                                                                            } else {
                                                                                13
                                                                            }
                                                                        } else {
                                                                            slots[0x870 / 8] =
                                                                                30_775;
                                                                            39
                                                                        }
                                                                    } else {
                                                                        slots[0x870 / 8] = 30_788;
                                                                        39
                                                                    }
                                                                } else {
                                                                    slots[0x870 / 8] = 30_789;
                                                                    39
                                                                }
                                                            } else {
                                                                slots[0x870 / 8] = 30_786;
                                                                39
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
            // LAB_06d6a750
            38 => {
                slots[0x870 / 8] = 30_785;
                14
            }
            39 => {
                if (((0xf0000000u64).wrapping_shr((u_var8) as u32) & 1u64) == 0u64) {
                    49
                } else {
                    41
                }
            }
            // LAB_06d69a53
            40 => {
                if (((0xf0000000u64).wrapping_shr((u_var11 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    42
                } else {
                    41
                }
            }
            41 => {
                slots[0x878 / 8] = 30_767;
                43
            }
            // LAB_06d6a0bb
            42 => {
                slots[0x878 / 8] = 30_768;
                43
            }
            // LAB_06d69a6e
            43 => {
                u_var11 = (u_var11 & 0x1fu32);
                if (u_var11 == 3u32) {
                    slots[0x880 / 8] = 30_473;
                    slots[0x888 / 8] = 30_637;
                    48
                } else {
                    if (((0x400u64).wrapping_shr(((u_var11 as i8) as i32) as u32) & 1u64) == 0u64) {
                        if (u_var11 == 0x1cu32) {
                            slots[0x880 / 8] = 30_472;
                            45
                        } else {
                            if (((0x3e0u64).wrapping_shr((u_var11) as u32) & 1u64) == 0u64) {
                                if (((0x8f800u64).wrapping_shr((u_var11) as u32) & 1u64) == 0u64) {
                                    if (((0x9f00000u64).wrapping_shr((u_var11) as u32) & 1u64)
                                        == 0u64)
                                    {
                                        if (((0x60000000u64).wrapping_shr((u_var11) as u32) & 1u64)
                                            == 0u64)
                                        {
                                            25
                                        } else {
                                            slots[0x880 / 8] = 30_469;
                                            44
                                        }
                                    } else {
                                        slots[0x880 / 8] = 30_466;
                                        44
                                    }
                                } else {
                                    slots[0x880 / 8] = 30_468;
                                    44
                                }
                            } else {
                                slots[0x880 / 8] = 30_474;
                                44
                            }
                        }
                    } else {
                        slots[0x880 / 8] = 30_467;
                        46
                    }
                }
            }
            // LAB_06d6a20b
            44 => {
                if (u_var11 == 10u32) {
                    u_var11 = 10u32;
                    46
                } else {
                    45
                }
            }
            45 => {
                if (u_var11 == 0x1cu32) {
                    slots[0x888 / 8] = 30_636;
                    48
                } else {
                    54
                }
            }
            // LAB_06d6a0e4
            46 => {
                slots[0x888 / 8] = 30_631;
                pc_var13 = 30_907;
                slots[0x890 / 8] = 30_913;
                if (((0xf9f8fc00u64).wrapping_shr((u_var11) as u32) & 1u64) == 0u64) {
                    pc_var13 = 30_906;
                    47
                } else {
                    47
                }
            }
            47 => {
                slots[0x898 / 8] = pc_var13;
                57
            }
            // LAB_06d69b70
            48 => {
                slots[0x890 / 8] = 30_912;
                if (((0xf9f8fc00u64).wrapping_shr((u_var10 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x898 / 8] = 30_906;
                    57
                } else {
                    slots[0x898 / 8] = 30_907;
                    57
                }
            }
            // LAB_06d69864
            49 => {
                slots[0x878 / 8] = 30_768;
                if ((u_var3 as i32) == 1i32) {
                    43
                } else {
                    if ((u_var3 as i32) == 2i32) {
                        u_var8 = (((0xc00i64).wrapping_shr(((b_var4 as i32) & 0x1fi32) as u32)
                            as u32)
                            & 1u32);
                        17
                    } else {
                        51
                    }
                }
            }
            // LAB_06d69b13
            50 => {
                slots[0x878 / 8] = 30_768;
                51
            }
            51 => {
                slots[0x880 / 8] = 30_465;
                52
            }
            // LAB_06d69b29
            52 => {
                if ((u_var3 as i32) == 2i32) {
                    53
                } else {
                    if ((u_var3 as i32) != 1i32) {
                        slots[0x888 / 8] = 30_629;
                        28
                    } else {
                        54
                    }
                }
            }
            // LAB_06d6a393
            53 => {
                u_var11 = (u_var10 & 0x1fu32);
                if (((0xc00u64).wrapping_shr((u_var11) as u32) & 1u64) == 0u64) {
                    26
                } else {
                    18
                }
            }
            // LAB_06d69b3d
            54 => {
                u_var11 = (u_var10 & 0x1fu32);
                if (((0x3e0u64).wrapping_shr((u_var11) as u32) & 1u64) == 0u64) {
                    if (((0x8f800u64).wrapping_shr((u_var11) as u32) & 1u64) == 0u64) {
                        if (((0x9f00000u64).wrapping_shr((u_var11) as u32) & 1u64) == 0u64) {
                            pc_var13 = 30_629;
                            if (((0x60000000u64).wrapping_shr(((u_var11 as i8) as i32) as u32)
                                & 1u64)
                                != 0u64)
                            {
                                pc_var13 = 30_633;
                                55
                            } else {
                                55
                            }
                        } else {
                            slots[0x888 / 8] = 30_630;
                            56
                        }
                    } else {
                        slots[0x888 / 8] = 30_632;
                        56
                    }
                } else {
                    slots[0x888 / 8] = 30_638;
                    56
                }
            }
            55 => {
                slots[0x888 / 8] = pc_var13;
                56
            }
            56 => {
                if (u_var11 != 10u32) {
                    48
                } else {
                    slots[0x890 / 8] = 30_913;
                    slots[0x898 / 8] = 30_907;
                    57
                }
            }
            57 => {
                u_var11 = (u_var10 & 0x1fu32);
                if (u_var11 == 3u32) {
                    slots[0x8a0 / 8] = 30_318;
                    59
                } else {
                    if (((0x10000000u64).wrapping_shr(((u_var11 as i8) as i32) as u32) & 1u64)
                        != 0u64)
                    {
                        slots[0x8a0 / 8] = 30_317;
                        60
                    } else {
                        if (((0x3e0u64).wrapping_shr((u_var11) as u32) & 1u64) == 0u64) {
                            if (((0x9f8fc00u64).wrapping_shr((u_var11) as u32) & 1u64) != 0u64) {
                                slots[0x8a0 / 8] = 30_315;
                                58
                            } else {
                                if (((0xe0000000u64).wrapping_shr((u_var11) as u32) & 1u64) != 0u64)
                                {
                                    slots[0x8a0 / 8] = 30_316;
                                    58
                                } else {
                                    22
                                }
                            }
                        } else {
                            slots[0x8a0 / 8] = 30_319;
                            58
                        }
                    }
                }
            }
            // LAB_06d6a12b
            58 => {
                if (((0x60000000u64).wrapping_shr((u_var10 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x8a8 / 8] = 30_909;
                    slots[0x8b0 / 8] = 30_940;
                    62
                } else {
                    slots[0x8a8 / 8] = 30_910;
                    slots[0x8b0 / 8] = 30_941;
                    62
                }
            }
            // LAB_06d69bbc
            59 => {
                if ((u_var10 & 0x1fu32) != 0x1cu32) {
                    58
                } else {
                    60
                }
            }
            // LAB_06d69bc8
            60 => {
                slots[0x8a8 / 8] = 30_911;
                pc_var13 = 30_940;
                if (((0x60000000u64).wrapping_shr(((b_var4 as i32) & 0x1fi32) as u32) & 1u64)
                    != 0u64)
                {
                    pc_var13 = 30_941;
                    61
                } else {
                    61
                }
            }
            61 => {
                slots[0x8b0 / 8] = pc_var13;
                62
            }
            62 => {
                u_var11 = (u_var10 & 0x1fu32);
                pc_var13 = 30_207;
                if (u_var11 == 0x1fu32) {
                    pc_var13 = 30_206;
                    63
                } else {
                    63
                }
            }
            63 => {
                slots[0x8b8 / 8] = pc_var13;
                if (((0x9f8ffe0u64).wrapping_shr((u_var11) as u32) & 1u64) == 0u64) {
                    if (((0x60000000u64).wrapping_shr((u_var11) as u32) & 1u64) != 0u64) {
                        32
                    } else {
                        if (((0x90000000u64).wrapping_shr((u_var11) as u32) & 1u64) != 0u64) {
                            33
                        } else {
                            31
                        }
                    }
                } else {
                    slots[0x8c0 / 8] = 31_083;
                    64
                }
            }
            64 => {
                pc_var13 = 30_735;
                if (((u_var2 as i32).wrapping_shr((5i32) as u32) == 0i32)
                    && (((u_var2 as i32) & 0x1fi32) == 2i32))
                {
                    pc_var13 = 30_736;
                    65
                } else {
                    65
                }
            }
            65 => {
                slots[0x8c8 / 8] = pc_var13;
                if ((u_var3 as i32) == 1i32) {
                    u_var11 = (u_var10 & 0x1fu32);
                    pc_var13 = 30_627;
                    if (((0xf9f8fc00u64).wrapping_shr(((u_var11 as i8) as i32) as u32) & 1u64)
                        == 0u64)
                    {
                        pc_var13 = 30_628;
                        70
                    } else {
                        70
                    }
                } else {
                    if ((u_var3 as i32) == 2i32) {
                        u_var11 = (u_var10 & 0x1fu32);
                        pc_var13 = 30_627;
                        if (((0xfe6u64).wrapping_shr(((u_var11 as i8) as i32) as u32) & 1u64)
                            == 0u64)
                        {
                            pc_var13 = 30_628;
                            67
                        } else {
                            67
                        }
                    } else {
                        slots[0x8d0 / 8] = 30_628;
                        slots[0x8d8 / 8] = 30_858;
                        66
                    }
                }
            }
            // LAB_06d69d08
            66 => {
                slots[0x8e0 / 8] = 30_250;
                73
            }
            67 => {
                slots[0x8d0 / 8] = pc_var13;
                if (((0xfe0u64).wrapping_shr((u_var11) as u32) & 1u64) == 0u64) {
                    pc_var13 = 30_860;
                    b_var14 =
                        (((6u64).wrapping_shr(((u_var11 as i8) as i32) as u32) & 1u64) == 0u64);
                    if b_var14 {
                        pc_var13 = 30_858;
                        68
                    } else {
                        68
                    }
                } else {
                    slots[0x8d8 / 8] = 30_862;
                    if (((6u64).wrapping_shr((u_var11) as u32) & 1u64) == 0u64) {
                        72
                    } else {
                        69
                    }
                }
            }
            68 => {
                slots[0x8d8 / 8] = pc_var13;
                if b_var14 {
                    66
                } else {
                    69
                }
            }
            // LAB_06d69e5d
            69 => {
                slots[0x8e0 / 8] = 30_249;
                73
            }
            70 => {
                slots[0x8d0 / 8] = pc_var13;
                u_var5 = ((0x60000000i64).wrapping_shr(((u_var11 as i8) as i32) as u32) as u64);
                if (u_var11 == 0x1fu32) {
                    slots[0x8d8 / 8] = 30_861;
                    71
                } else {
                    if (((0x19f8fc00u64).wrapping_shr((u_var11) as u32) & 1u64) == 0u64) {
                        if ((u_var5 & 1u64) != 0u64) {
                            slots[0x8d8 / 8] = 30_860;
                            69
                        } else {
                            slots[0x8d8 / 8] = 30_858;
                            71
                        }
                    } else {
                        slots[0x8d8 / 8] = 30_859;
                        71
                    }
                }
            }
            71 => {
                if ((u_var5 & 1u64) != 0u64) {
                    69
                } else {
                    if (((0x99f8fc00u64).wrapping_shr((u_var11) as u32) & 1u64) == 0u64) {
                        66
                    } else {
                        72
                    }
                }
            }
            // LAB_06d69f6a
            72 => {
                slots[0x8e0 / 8] = 30_248;
                73
            }
            73 => {
                if ((u_var3 as i32) == 1i32) {
                    pc_var13 = 30_679;
                    u_var10 = (u_var10 & 0x1fu32);
                    u_var5 = ((0x60000000i64).wrapping_shr(((u_var10 as i8) as i32) as u32) as u64);
                    if ((u_var5 & 1u64) == 0u64) {
                        pc_var13 = 30_678;
                        77
                    } else {
                        77
                    }
                } else {
                    if ((u_var3 as i32) == 2i32) {
                        s_var6 = ((u_var10 & 0x1fu32) as i8);
                        pc_var13 = 30_679;
                        if (((6u64).wrapping_shr((s_var6 as i32) as u32) & 1u64) == 0u64) {
                            pc_var13 = 30_678;
                            74
                        } else {
                            74
                        }
                    } else {
                        slots[0x8e8 / 8] = 30_678;
                        slots[0x8f0 / 8] = 30_903;
                        slots[0x8f8 / 8] = 31_227;
                        if ((u_var3 as i32) != 0i32) {
                            83
                        } else {
                            u_var5 =
                                ((0xff000000i64).wrapping_shr((u_var12 & 0x1fu32) as u32) as u64);
                            82
                        }
                    }
                }
            }
            74 => {
                slots[0x8e8 / 8] = pc_var13;
                if (((0xfe6u64).wrapping_shr((u_var10 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x8f0 / 8] = 30_903;
                    75
                } else {
                    slots[0x8f0 / 8] = 30_905;
                    75
                }
            }
            75 => {
                pc_var13 = 31_227;
                if (((0xbe6u64).wrapping_shr((s_var6 as i32) as u32) & 1u64) != 0u64) {
                    pc_var13 = 31_228;
                    76
                } else {
                    76
                }
            }
            76 => {
                slots[0x8f8 / 8] = pc_var13;
                slots[0x900 / 8] = 31_019;
                return;
            }
            77 => {
                slots[0x8e8 / 8] = pc_var13;
                if (((0x19f8fc00u64).wrapping_shr((u_var10) as u32) & 1u64) == 0u64) {
                    if (((0xe0000000u64).wrapping_shr((u_var10) as u32) & 1u64) != 0u64) {
                        slots[0x8f0 / 8] = 30_905;
                        78
                    } else {
                        slots[0x8f0 / 8] = 30_903;
                        if ((u_var5 & 1u64) == 0u64) {
                            79
                        } else {
                            80
                        }
                    }
                } else {
                    slots[0x8f0 / 8] = 30_904;
                    78
                }
            }
            // LAB_06d69daf
            78 => {
                if (((0x60000000u64).wrapping_shr((u_var10) as u32) & 1u64) != 0u64) {
                    80
                } else {
                    79
                }
            }
            // LAB_06d69dba
            79 => {
                slots[0x8f8 / 8] = 31_227;
                81
            }
            // LAB_06d69dff
            80 => {
                slots[0x8f8 / 8] = 31_228;
                81
            }
            81 => {
                u_var5 = ((0x3efi64).wrapping_shr((u_var10) as u32) as u64);
                82
            }
            82 => {
                if ((u_var5 & 1u64) != 0u64) {
                    slots[0x900 / 8] = 31_020;
                    return;
                } else {
                    83
                }
            }
            // LAB_06d69dd0
            83 => {
                slots[0x900 / 8] = 31_019;
                return;
            }
            _ => unreachable!(),
        };
    }
}
