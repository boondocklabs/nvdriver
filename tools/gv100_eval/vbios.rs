// SPDX-License-Identifier: MIT
//! Original GV100 vbios selector branches, with symbolic RM function IDs.
//! The match states preserve joins in the source-derived C control flow.

#![allow(unused_assignments, unused_parens, unused_variables)]

use super::{Input, Slots};

pub(crate) fn _nv006018rm(slots: &mut Slots, input: Input) {
    let mut b_var3: u8 = 0;
    let mut b_var4: u8 = 0;
    let mut b_var12: bool = false;
    let mut pc_var9: u32 = 0;
    let mut pc_var11: u32 = 0;
    let mut s_var5: i8 = 0;
    let mut u_var1: u16 = 0;
    let mut u_var2: u16 = 0;
    let mut u_var6: u32 = 0;
    let mut u_var7: u32 = 0;
    let mut u_var8: u32 = 0;
    let mut u_var10: u64 = 0;
    let mut block = 0;
    loop {
        block = match block {
            0 => {
                u_var1 = input.chip;
                u_var2 = ((u_var1 as i32).wrapping_shr((5i32) as u32) as u16);
                u_var7 = (u_var1 as u32);
                b_var3 = (u_var1 as u8);
                if ((u_var2 as i32) == 0i32) {
                    if (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        slots[0x100 / 8] = 59_996;
                        slots[0x108 / 8] = 60_123;
                        80
                    } else {
                        slots[0x100 / 8] = 59_997;
                        slots[0x108 / 8] = 60_124;
                        80
                    }
                } else {
                    if ((u_var2 as i32) != 1i32) {
                        slots[0x100 / 8] = 59_996;
                        slots[0x108 / 8] = 60_123;
                        slots[0x110 / 8] = 59_925;
                        if ((u_var2 as i32) == 2i32) {
                            if (((0xc00u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64)
                            {
                                3
                            } else {
                                if (((0x3e6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                                    != 0u64)
                                {
                                    2
                                } else {
                                    81
                                }
                            }
                        } else {
                            81
                        }
                    } else {
                        u_var6 = (((u_var1 as i32) & 0x1fi32) as u32);
                        if (((15u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            slots[0x100 / 8] = 59_996;
                            slots[0x108 / 8] = 60_123;
                            1
                        } else {
                            slots[0x100 / 8] = 59_997;
                            slots[0x108 / 8] = 60_124;
                            1
                        }
                    }
                }
            }
            1 => {
                if (u_var6 != 0x1fu32) {
                    slots[0x110 / 8] = 59_925;
                    if (((0x70000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        81
                    } else {
                        2
                    }
                } else {
                    slots[0x110 / 8] = 59_924;
                    3
                }
            }
            // LAB_06cb5196
            2 => {
                slots[0x118 / 8] = 59_938;
                82
            }
            // LAB_06cb4c70
            3 => {
                slots[0x118 / 8] = 59_937;
                if ((u_var2 as i32) != 1i32) {
                    83
                } else {
                    4
                }
            }
            // LAB_06cb4c85
            4 => {
                if ((u_var7 & 0x1fu32) == 0x1fu32) {
                    84
                } else {
                    if (((0x70000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        6
                    } else {
                        5
                    }
                }
            }
            // LAB_06cb567f
            5 => {
                slots[0x120 / 8] = 60_203;
                7
            }
            // LAB_06cb4a85
            6 => {
                slots[0x120 / 8] = 60_201;
                7
            }
            7 => {
                if ((u_var2 as i32) == 0i32) {
                    85
                } else {
                    8
                }
            }
            // LAB_06cb4ca7
            8 => {
                if ((u_var2 as i32) == 1i32) {
                    u_var6 = (u_var7 & 0x1fu32);
                    pc_var9 = 60_171;
                    if (((15u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) == 0u64) {
                        pc_var9 = 60_170;
                        17
                    } else {
                        17
                    }
                } else {
                    slots[0x128 / 8] = 60_170;
                    slots[0x130 / 8] = 60_113;
                    if ((u_var2 as i32) == 2i32) {
                        if (((0xc00u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                            20
                        } else {
                            9
                        }
                    } else {
                        if ((u_var2 as i32) == 0i32) {
                            86
                        } else {
                            9
                        }
                    }
                }
            }
            // LAB_06cb51e9
            9 => {
                slots[0x138 / 8] = 60_148;
                10
            }
            // joined_r0x06cb55db
            10 => {
                if ((u_var2 as i32) != 1i32) {
                    if ((u_var2 as i32) != 2i32) {
                        89
                    } else {
                        pc_var9 = 60_183;
                        if (((0x3e6u64).wrapping_shr((((u_var7 & 0x1fu32) as i8) as i32) as u32)
                            & 1u64)
                            != 0u64)
                        {
                            pc_var9 = 60_182;
                            11
                        } else {
                            11
                        }
                    }
                } else {
                    if (((0x60000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        21
                    } else {
                        12
                    }
                }
            }
            11 => {
                slots[0x140 / 8] = pc_var9;
                if (((0xc00u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x148 / 8] = 59_915;
                    92
                } else {
                    slots[0x148 / 8] = 59_917;
                    93
                }
            }
            // LAB_06cb4d3f
            12 => {
                slots[0x140 / 8] = 60_183;
                if ((u_var7 & 0x1fu32) == 0x1fu32) {
                    22
                } else {
                    13
                }
            }
            // LAB_06cb5609
            13 => {
                slots[0x148 / 8] = 59_915;
                if ((u_var7 & 0x1fu32) == 0x1fu32) {
                    23
                } else {
                    slots[0x150 / 8] = 60_153;
                    if ((u_var7 & 0x1fu32) == 0x1cu32) {
                        24
                    } else {
                        14
                    }
                }
            }
            // LAB_06cb5636
            14 => {
                if (((0x9f8ffe8u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    15
                } else {
                    slots[0x158 / 8] = 59_975;
                    25
                }
            }
            // LAB_06cb5839
            15 => {
                pc_var9 = 59_972;
                if (((7u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) & 1u64) != 0u64) {
                    pc_var9 = 59_974;
                    16
                } else {
                    16
                }
            }
            16 => {
                slots[0x158 / 8] = pc_var9;
                25
            }
            17 => {
                slots[0x128 / 8] = pc_var9;
                if (((0x9f8ffe8u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    pc_var9 = 60_112;
                    if (((7u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) == 0u64) {
                        pc_var9 = 60_113;
                        18
                    } else {
                        18
                    }
                } else {
                    slots[0x130 / 8] = 60_114;
                    19
                }
            }
            18 => {
                slots[0x130 / 8] = pc_var9;
                19
            }
            19 => {
                if (u_var6 == 0x1fu32) {
                    20
                } else {
                    if (((0x19f8ffe8u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        u_var10 = ((7i64).wrapping_shr((u_var6) as u32) as u64);
                        87
                    } else {
                        slots[0x138 / 8] = 60_152;
                        if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            12
                        } else {
                            21
                        }
                    }
                }
            }
            // LAB_06cb55cc
            20 => {
                slots[0x138 / 8] = 60_147;
                10
            }
            // LAB_06cb55f5
            21 => {
                slots[0x140 / 8] = 60_182;
                if ((u_var7 & 0x1fu32) != 0x1fu32) {
                    13
                } else {
                    22
                }
            }
            // LAB_06cb4d53
            22 => {
                slots[0x148 / 8] = 59_917;
                23
            }
            // LAB_06cb4d5e
            23 => {
                slots[0x150 / 8] = 60_155;
                if ((u_var7 & 0x1fu32) != 0x1cu32) {
                    14
                } else {
                    24
                }
            }
            // LAB_06cb4d72
            24 => {
                slots[0x158 / 8] = 59_973;
                25
            }
            25 => {
                if ((u_var7 & 0x1fu32) == 0x1fu32) {
                    slots[0x160 / 8] = 60_175;
                    27
                } else {
                    u_var10 = ((7i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                    26
                }
            }
            // joined_r0x06cb4b57
            26 => {
                if ((u_var10 & 1u64) == 0u64) {
                    96
                } else {
                    slots[0x160 / 8] = 60_177;
                    27
                }
            }
            // LAB_06cb4da5
            27 => {
                if ((u_var2 as i32) != 0i32) {
                    97
                } else {
                    28
                }
            }
            // LAB_06cb4b71
            28 => {
                u_var6 = (((u_var1 as i32) & 0x1fi32) as u32);
                if (((0x1f000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x168 / 8] = 60_195;
                    if (u_var6 == 0x1du32) {
                        slots[0x170 / 8] = 60_045;
                        slots[0x178 / 8] = 60_168;
                        31
                    } else {
                        36
                    }
                } else {
                    slots[0x168 / 8] = 60_194;
                    if (u_var6 != 0x1du32) {
                        36
                    } else {
                        29
                    }
                }
            }
            // LAB_06cb52b1
            29 => {
                slots[0x170 / 8] = 60_045;
                if (((0x1f000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    37
                } else {
                    30
                }
            }
            // LAB_06cb5c7f
            30 => {
                slots[0x178 / 8] = 60_168;
                31
            }
            // LAB_06cb4baf
            31 => {
                s_var5 = (u_var6 as i8);
                if (((0x3000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    38
                } else {
                    32
                }
            }
            // LAB_06cb52e5
            32 => {
                slots[0x180 / 8] = 60_144;
                slots[0x188 / 8] = 59_892;
                pc_var9 = 60_140;
                b_var12 = (((0xff000000u64).wrapping_shr((s_var5 as i32) as u32) & 1u64) == 0u64);
                if !(b_var12) {
                    pc_var9 = 60_139;
                    33
                } else {
                    33
                }
            }
            33 => {
                slots[0x190 / 8] = pc_var9;
                if b_var12 {
                    107
                } else {
                    slots[0x198 / 8] = 59_889;
                    34
                }
            }
            // LAB_06cb5330
            34 => {
                pc_var9 = 60_111;
                35
            }
            // LAB_06cb5337
            35 => {
                slots[0x1a0 / 8] = pc_var9;
                40
            }
            // LAB_06cb5c60
            36 => {
                slots[0x170 / 8] = 60_043;
                u_var6 = (u_var7 & 0x1fu32);
                if (((0x1f000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    30
                } else {
                    37
                }
            }
            // LAB_06cb52cb
            37 => {
                s_var5 = (u_var6 as i8);
                slots[0x178 / 8] = 60_169;
                if (((0x3000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    32
                } else {
                    38
                }
            }
            // LAB_06cb4bbe
            38 => {
                slots[0x180 / 8] = 60_146;
                pc_var9 = 59_895;
                if (((0xfc000000u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) != 0u64) {
                    pc_var9 = 59_893;
                    39
                } else {
                    39
                }
            }
            39 => {
                slots[0x188 / 8] = pc_var9;
                if (((0xff000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x190 / 8] = 60_140;
                    107
                } else {
                    slots[0x190 / 8] = 60_139;
                    slots[0x198 / 8] = 59_889;
                    slots[0x1a0 / 8] = 60_110;
                    40
                }
            }
            // LAB_06cb533e
            40 => {
                slots[0x1a8 / 8] = 60_197;
                slots[0x1b0 / 8] = 60_186;
                slots[0x1b8 / 8] = 59_913;
                slots[0x1c0 / 8] = 59_964;
                slots[0x1c8 / 8] = 59_966;
                if ((u_var2 as i32) == 0i32) {
                    u_var10 = ((0xff000000i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                    41
                } else {
                    slots[0x1d0 / 8] = 59_942;
                    if ((u_var2 as i32) != 2i32) {
                        if ((u_var2 as i32) == 1i32) {
                            110
                        } else {
                            50
                        }
                    } else {
                        b_var4 = ((u_var7 & 0x1fu32) as u8);
                        if (((0xc00u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            43
                        } else {
                            slots[0x1d8 / 8] = 59_960;
                            pc_var9 = 59_957;
                            u_var6 = ((0xfe6u64).wrapping_shr((b_var4 as i32) as u32) as u32);
                            if (((0xfe6u64).wrapping_shr((b_var4 as i32) as u32) & 1u64) == 0u64) {
                                pc_var9 = 59_956;
                                52
                            } else {
                                52
                            }
                        }
                    }
                }
            }
            // joined_r0x06cb4edf
            41 => {
                if ((u_var10 & 1u64) == 0u64) {
                    slots[0x1d0 / 8] = 59_942;
                    42
                } else {
                    slots[0x1d0 / 8] = 59_941;
                    42
                }
            }
            42 => {
                if ((u_var2 as i32) == 1i32) {
                    110
                } else {
                    b_var4 = (((b_var3 as i32) & 0x1fi32) as u8);
                    if ((u_var2 as i32) != 2i32) {
                        50
                    } else {
                        43
                    }
                }
            }
            // LAB_06cb5d18
            43 => {
                pc_var11 = 59_956;
                pc_var9 = 59_958;
                if (((0x3e6u64).wrapping_shr((b_var4 as i32) as u32) & 1u64) != 0u64) {
                    pc_var9 = 59_959;
                    44
                } else {
                    44
                }
            }
            44 => {
                slots[0x1d8 / 8] = pc_var9;
                s_var5 = ((u_var7 & 0x1fu32) as i8);
                u_var10 = ((0xfe6i64).wrapping_shr((s_var5 as i32) as u32) as u64);
                u_var6 = (u_var10 as u32);
                if ((u_var10 & 1u64) != 0u64) {
                    pc_var11 = 59_957;
                    45
                } else {
                    45
                }
            }
            45 => {
                slots[0x1e0 / 8] = pc_var11;
                if (((0xc00u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    53
                } else {
                    pc_var9 = 59_950;
                    if (((0x3e6u64).wrapping_shr((s_var5 as i32) as u32) & 1u64) == 0u64) {
                        pc_var9 = 59_948;
                        46
                    } else {
                        46
                    }
                }
            }
            46 => {
                slots[0x1e8 / 8] = pc_var9;
                47
            }
            // LAB_06cb5d9e
            47 => {
                if (((0xfe6u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) & 1u64) == 0u64) {
                    54
                } else {
                    48
                }
            }
            // LAB_06cb58dc
            48 => {
                slots[0x1f0 / 8] = 59_955;
                slots[0x1f8 / 8] = 59_961;
                49
            }
            // LAB_06cb58f2
            49 => {
                slots[0x200 / 8] = 59_947;
                slots[0x208 / 8] = 59_944;
                slots[0x210 / 8] = 59_952;
                118
            }
            // LAB_06cb53b9
            50 => {
                slots[0x1d8 / 8] = 59_958;
                slots[0x1e0 / 8] = 59_956;
                if ((u_var2 as i32) == 1i32) {
                    u_var6 =
                        ((0x60000000i64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) as u32);
                    112
                } else {
                    slots[0x1e8 / 8] = 59_948;
                    if ((u_var2 as i32) == 2i32) {
                        47
                    } else {
                        slots[0x1f0 / 8] = 59_954;
                        slots[0x1f8 / 8] = 59_962;
                        slots[0x200 / 8] = 59_946;
                        slots[0x208 / 8] = 59_945;
                        slots[0x210 / 8] = 59_953;
                        if ((u_var2 as i32) != 0i32) {
                            if ((u_var2 as i32) != 1i32) {
                                55
                            } else {
                                115
                            }
                        } else {
                            if (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                                == 0u64)
                            {
                                slots[0x218 / 8] = 59_930;
                                119
                            } else {
                                slots[0x218 / 8] = 59_929;
                                51
                            }
                        }
                    }
                }
            }
            // LAB_06cb544d
            51 => {
                slots[0x220 / 8] = 59_928;
                120
            }
            52 => {
                slots[0x1e0 / 8] = pc_var9;
                53
            }
            // LAB_06cb58c8
            53 => {
                slots[0x1e8 / 8] = 59_949;
                if ((u_var6 & 1u32) != 0u32) {
                    48
                } else {
                    54
                }
            }
            // LAB_06cb5db7
            54 => {
                slots[0x1f0 / 8] = 59_954;
                slots[0x1f8 / 8] = 59_962;
                if (((0xfe6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    49
                } else {
                    slots[0x200 / 8] = 59_946;
                    slots[0x208 / 8] = 59_945;
                    slots[0x210 / 8] = 59_953;
                    55
                }
            }
            // LAB_06cb5e02
            55 => {
                slots[0x218 / 8] = 59_930;
                if ((u_var2 as i32) != 1i32) {
                    128
                } else {
                    56
                }
            }
            // LAB_06cb5e17
            56 => {
                if (((15u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x220 / 8] = 59_927;
                    57
                } else {
                    slots[0x220 / 8] = 59_928;
                    57
                }
            }
            57 => {
                if (((7u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    117
                } else {
                    slots[0x228 / 8] = 60_000;
                    58
                }
            }
            // LAB_06cb5b9e
            58 => {
                pc_var9 = 59_979;
                if (((7u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) & 1u64) != 0u64) {
                    pc_var9 = 59_978;
                    59
                } else {
                    59
                }
            }
            // LAB_06cb4fc4
            59 => {
                slots[0x230 / 8] = pc_var9;
                if (((15u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x238 / 8] = 60_174;
                    if (((15u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        slots[0x240 / 8] = 60_211;
                        63
                    } else {
                        slots[0x240 / 8] = 60_210;
                        63
                    }
                } else {
                    slots[0x238 / 8] = 60_173;
                    slots[0x240 / 8] = 60_210;
                    if (((u_var1 as i32) & 0x1fi32) == 0i32) {
                        64
                    } else {
                        60
                    }
                }
            }
            // LAB_06cb54ab
            60 => {
                slots[0x248 / 8] = 60_108;
                if ((u_var2 as i32) == 0i32) {
                    61
                } else {
                    if ((u_var2 as i32) != 1i32) {
                        130
                    } else {
                        62
                    }
                }
            }
            // LAB_06cb54bf
            61 => {
                if ((u_var7 & 0x1fu32) == 0x1fu32) {
                    124
                } else {
                    slots[0x250 / 8] = 60_188;
                    slots[0x258 / 8] = 59_971;
                    if (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        126
                    } else {
                        125
                    }
                }
            }
            // LAB_06cb6070
            62 => {
                if (((u_var1 as i32) & 0x1fi32) == 0i32) {
                    65
                } else {
                    u_var6 = (((u_var1 as i32) & 0x1fi32) as u32);
                    slots[0x250 / 8] = 60_188;
                    slots[0x258 / 8] = 59_971;
                    if (((7u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                        66
                    } else {
                        slots[0x260 / 8] = 59_886;
                        67
                    }
                }
            }
            63 => {
                if (((u_var1 as i32) & 0x1fi32) != 0i32) {
                    slots[0x248 / 8] = 60_108;
                    62
                } else {
                    64
                }
            }
            // LAB_06cb4ffa
            64 => {
                slots[0x248 / 8] = 60_109;
                65
            }
            // LAB_06cb5005
            65 => {
                slots[0x250 / 8] = 60_189;
                u_var6 = 0u32;
                slots[0x258 / 8] = 59_970;
                66
            }
            // LAB_06cb501d
            66 => {
                slots[0x260 / 8] = 59_885;
                67
            }
            67 => {
                if (((0xf0000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    slots[0x268 / 8] = 59_922;
                    68
                } else {
                    73
                }
            }
            // LAB_06cb5042
            68 => {
                s_var5 = (u_var6 as i8);
                if (((0xf800u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    if (((0x9f00000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        pc_var9 = 59_896;
                        if (((0x70000000u64).wrapping_shr((s_var5 as i32) as u32) & 1u64) != 0u64) {
                            pc_var9 = 59_899;
                            70
                        } else {
                            70
                        }
                    } else {
                        slots[0x270 / 8] = 59_897;
                        u_var8 = ((0xf9f00000i64).wrapping_shr((s_var5 as i32) as u32) as u32);
                        71
                    }
                } else {
                    slots[0x270 / 8] = 59_898;
                    69
                }
            }
            // LAB_06cb505c
            69 => {
                u_var8 = ((0xf9f00000i64).wrapping_shr((s_var5 as i32) as u32) as u32);
                71
            }
            70 => {
                slots[0x270 / 8] = pc_var9;
                69
            }
            71 => {
                if (((0xf9f00000u64).wrapping_shr((s_var5 as i32) as u32) & 1u64) != 0u64) {
                    131
                } else {
                    72
                }
            }
            // LAB_06cb5ae3
            72 => {
                u_var8 = (u_var8 & 1u32);
                slots[0x278 / 8] = 59_900;
                132
            }
            // LAB_06cb5750
            73 => {
                slots[0x268 / 8] = 59_923;
                if ((u_var2 as i32) == 1i32) {
                    u_var6 = (u_var7 & 0x1fu32);
                    68
                } else {
                    if ((u_var2 as i32) == 2i32) {
                        75
                    } else {
                        slots[0x270 / 8] = 59_896;
                        74
                    }
                }
            }
            // LAB_06cb5522
            74 => {
                pc_var9 = 59_900;
                77
            }
            // LAB_06cb576f
            75 => {
                pc_var9 = 59_896;
                if (((0x3e6u64).wrapping_shr((((u_var7 & 0x1fu32) as i8) as i32) as u32) & 1u64)
                    != 0u64)
                {
                    pc_var9 = 59_899;
                    76
                } else {
                    76
                }
            }
            76 => {
                slots[0x270 / 8] = pc_var9;
                pc_var9 = 59_901;
                if (((0xfe6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    74
                } else {
                    77
                }
            }
            77 => {
                slots[0x278 / 8] = pc_var9;
                slots[0x280 / 8] = 60_190;
                if ((u_var2 as i32) == 2i32) {
                    u_var6 = (u_var7 & 0x1fu32);
                    b_var12 =
                        (((0xfe6u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) == 0u64);
                    pc_var9 = 59_909;
                    if b_var12 {
                        pc_var9 = 59_908;
                        78
                    } else {
                        78
                    }
                } else {
                    slots[0x288 / 8] = 59_908;
                    slots[0x290 / 8] = 59_918;
                    if ((u_var2 as i32) == 1i32) {
                        137
                    } else {
                        slots[0x298 / 8] = 60_118;
                        slots[0x2a0 / 8] = 60_006;
                        145
                    }
                }
            }
            78 => {
                slots[0x288 / 8] = pc_var9;
                if b_var12 {
                    slots[0x290 / 8] = 59_918;
                    pc_var9 = 60_118;
                    79
                } else {
                    slots[0x290 / 8] = 59_919;
                    pc_var9 = 60_119;
                    79
                }
            }
            79 => {
                slots[0x298 / 8] = pc_var9;
                if (((6u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    140
                } else {
                    slots[0x2a0 / 8] = 60_007;
                    if (((0x3e0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        142
                    } else {
                        141
                    }
                }
            }
            80 => {
                slots[0x110 / 8] = 59_925;
                81
            }
            // LAB_06cb4a66
            81 => {
                slots[0x118 / 8] = 59_939;
                82
            }
            // LAB_06cb4a71
            82 => {
                if ((u_var2 as i32) == 1i32) {
                    4
                } else {
                    83
                }
            }
            // LAB_06cb4a7b
            83 => {
                if ((u_var2 as i32) != 2i32) {
                    6
                } else {
                    if (((0xc00u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((0x3e6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            6
                        } else {
                            5
                        }
                    } else {
                        84
                    }
                }
            }
            // LAB_06cb4c93
            84 => {
                slots[0x120 / 8] = 60_202;
                if ((u_var2 as i32) != 0i32) {
                    8
                } else {
                    85
                }
            }
            // LAB_06cb4a99
            85 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (((0xff000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x128 / 8] = 60_170;
                    slots[0x130 / 8] = 60_113;
                    if (((0x3000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                        88
                    } else {
                        86
                    }
                } else {
                    slots[0x128 / 8] = 60_171;
                    slots[0x130 / 8] = 60_112;
                    if (((0x3000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        86
                    } else {
                        88
                    }
                }
            }
            // LAB_06cb51d5
            86 => {
                u_var10 = ((0xfc000000i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                87
            }
            // joined_r0x06cb51e3
            87 => {
                if ((u_var10 & 1u64) == 0u64) {
                    9
                } else {
                    slots[0x138 / 8] = 60_150;
                    10
                }
            }
            // LAB_06cb4ad2
            88 => {
                slots[0x138 / 8] = 60_149;
                89
            }
            // LAB_06cb4add
            89 => {
                slots[0x140 / 8] = 60_183;
                slots[0x148 / 8] = 59_915;
                if ((u_var2 as i32) != 2i32) {
                    slots[0x150 / 8] = 60_153;
                    if ((u_var2 as i32) != 0i32) {
                        if ((u_var2 as i32) != 1i32) {
                            94
                        } else {
                            15
                        }
                    } else {
                        u_var6 = (((u_var1 as i32) & 0x1fi32) as u32);
                        pc_var9 = 59_972;
                        if (((0xff000000u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64)
                            != 0u64)
                        {
                            pc_var9 = 59_974;
                            90
                        } else {
                            90
                        }
                    }
                } else {
                    92
                }
            }
            90 => {
                slots[0x158 / 8] = pc_var9;
                if (((0x1f000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    95
                } else {
                    91
                }
            }
            // LAB_06cb5292
            91 => {
                slots[0x160 / 8] = 60_176;
                slots[0x168 / 8] = 60_194;
                if (u_var6 == 0x1du32) {
                    29
                } else {
                    36
                }
            }
            // LAB_06cb524b
            92 => {
                if (((0xc00u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x150 / 8] = 60_153;
                    94
                } else {
                    93
                }
            }
            // LAB_06cb56c3
            93 => {
                slots[0x150 / 8] = 60_154;
                94
            }
            // LAB_06cb526a
            94 => {
                slots[0x158 / 8] = 59_972;
                u_var6 = (u_var7 & 0x1fu32);
                if ((u_var2 as i32) == 0i32) {
                    if (((0x1f000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                        91
                    } else {
                        95
                    }
                } else {
                    if (((u_var2 as i32) == 2i32)
                        && (((0xc00u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64))
                    {
                        slots[0x160 / 8] = 60_175;
                        27
                    } else {
                        96
                    }
                }
            }
            // LAB_06cb4b49
            95 => {
                u_var10 = ((0xe0000000i64).wrapping_shr(((u_var1 as i32) & 0x1fi32) as u32) as u64);
                26
            }
            // LAB_06cb4b5d
            96 => {
                slots[0x160 / 8] = 60_178;
                if ((u_var2 as i32) == 0i32) {
                    28
                } else {
                    97
                }
            }
            // LAB_06cb4dae
            97 => {
                slots[0x168 / 8] = 60_195;
                if ((u_var2 as i32) == 2i32) {
                    if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            98
                        } else {
                            99
                        }
                    } else {
                        slots[0x170 / 8] = 60_044;
                        101
                    }
                } else {
                    if ((u_var2 as i32) == 1i32) {
                        if (((0x79f8ffe8u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                            != 0u64)
                        {
                            99
                        } else {
                            98
                        }
                    } else {
                        slots[0x170 / 8] = 60_043;
                        101
                    }
                }
            }
            // LAB_06cb5f1f
            98 => {
                pc_var9 = 60_043;
                100
            }
            // LAB_06cb5cce
            99 => {
                pc_var9 = 60_046;
                100
            }
            // LAB_06cb5cd5
            100 => {
                slots[0x170 / 8] = pc_var9;
                101
            }
            101 => {
                slots[0x178 / 8] = 60_168;
                slots[0x180 / 8] = 60_146;
                if ((u_var2 as i32) != 1i32) {
                    slots[0x188 / 8] = 59_895;
                    slots[0x190 / 8] = 60_140;
                    slots[0x198 / 8] = 59_890;
                    if ((u_var2 as i32) == 0i32) {
                        103
                    } else {
                        102
                    }
                } else {
                    pc_var9 = 59_895;
                    s_var5 = ((u_var7 & 0x1fu32) as i8);
                    u_var10 = ((7i64).wrapping_shr((s_var5 as i32) as u32) as u64);
                    if ((u_var10 & 1u64) != 0u64) {
                        pc_var9 = 59_893;
                        105
                    } else {
                        105
                    }
                }
            }
            // LAB_06cb5f5a
            102 => {
                if ((u_var2 as i32) == 2i32) {
                    if (((0xfe6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        34
                    } else {
                        pc_var9 = 60_110;
                        35
                    }
                } else {
                    104
                }
            }
            // LAB_06cb59e7
            103 => {
                if (((0x3000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    34
                } else {
                    104
                }
            }
            104 => {
                slots[0x1a0 / 8] = 60_110;
                40
            }
            105 => {
                slots[0x188 / 8] = pc_var9;
                pc_var9 = 60_140;
                if (((0x7efu64).wrapping_shr((s_var5 as i32) as u32) & 1u64) != 0u64) {
                    pc_var9 = 60_139;
                    106
                } else {
                    106
                }
            }
            106 => {
                slots[0x190 / 8] = pc_var9;
                if (((0x7e8u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    if ((u_var10 & 1u64) == 0u64) {
                        107
                    } else {
                        slots[0x198 / 8] = 59_889;
                        108
                    }
                } else {
                    slots[0x198 / 8] = 59_891;
                    108
                }
            }
            // LAB_06cb59d3
            107 => {
                slots[0x198 / 8] = 59_890;
                if ((u_var2 as i32) == 0i32) {
                    103
                } else {
                    if ((u_var2 as i32) != 1i32) {
                        102
                    } else {
                        108
                    }
                }
            }
            108 => {
                u_var6 = (u_var7 & 0x1fu32);
                pc_var9 = 60_110;
                if (((0xf0000000u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) != 0u64) {
                    pc_var9 = 60_111;
                    109
                } else {
                    109
                }
            }
            109 => {
                slots[0x1a0 / 8] = pc_var9;
                if (((0x9f8ffe8u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x1a8 / 8] = 60_197;
                    slots[0x1b0 / 8] = 60_186;
                    u_var10 = ((7i64).wrapping_shr((u_var6) as u32) as u64);
                    slots[0x1b8 / 8] = 59_913;
                    slots[0x1c0 / 8] = 59_964;
                    slots[0x1c8 / 8] = 59_966;
                    41
                } else {
                    slots[0x1a8 / 8] = 60_196;
                    slots[0x1b0 / 8] = 60_185;
                    slots[0x1b8 / 8] = 59_912;
                    slots[0x1c0 / 8] = 59_963;
                    slots[0x1c8 / 8] = 59_965;
                    slots[0x1d0 / 8] = 59_943;
                    110
                }
            }
            // LAB_06cb4efd
            110 => {
                u_var10 = ((0x60000000i64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) as u64);
                u_var6 = (u_var10 as u32);
                if ((u_var10 & 1u64) == 0u64) {
                    slots[0x1d8 / 8] = 59_958;
                    pc_var9 = 59_956;
                    111
                } else {
                    slots[0x1d8 / 8] = 59_959;
                    pc_var9 = 59_957;
                    111
                }
            }
            111 => {
                slots[0x1e0 / 8] = pc_var9;
                112
            }
            // LAB_06cb4f33
            112 => {
                if ((u_var6 & 1u32) == 0u32) {
                    slots[0x1e8 / 8] = 59_948;
                    b_var12 = (((0x60000000u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32)
                        & 1u64)
                        != 0u64);
                    pc_var9 = 59_955;
                    if !(b_var12) {
                        pc_var9 = 59_954;
                        114
                    } else {
                        114
                    }
                } else {
                    slots[0x1e8 / 8] = 59_950;
                    slots[0x1f0 / 8] = 59_955;
                    113
                }
            }
            // LAB_06cb4f52
            113 => {
                slots[0x1f8 / 8] = 59_961;
                slots[0x200 / 8] = 59_947;
                slots[0x208 / 8] = 59_944;
                slots[0x210 / 8] = 59_952;
                115
            }
            114 => {
                slots[0x1f0 / 8] = pc_var9;
                if b_var12 {
                    113
                } else {
                    slots[0x1f8 / 8] = 59_962;
                    slots[0x200 / 8] = 59_946;
                    slots[0x208 / 8] = 59_945;
                    slots[0x210 / 8] = 59_953;
                    115
                }
            }
            // LAB_06cb4f7e
            115 => {
                if (((15u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    slots[0x218 / 8] = 59_929;
                    slots[0x220 / 8] = 59_928;
                    if (((7u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        116
                    } else {
                        117
                    }
                } else {
                    118
                }
            }
            // LAB_06cb5b80
            116 => {
                slots[0x228 / 8] = 60_000;
                if ((u_var2 as i32) == 0i32) {
                    121
                } else {
                    if ((u_var2 as i32) != 1i32) {
                        129
                    } else {
                        58
                    }
                }
            }
            // LAB_06cb4fb2
            117 => {
                slots[0x228 / 8] = 60_002;
                pc_var9 = 59_978;
                59
            }
            // LAB_06cb5913
            118 => {
                slots[0x218 / 8] = 59_930;
                if ((u_var2 as i32) == 0i32) {
                    119
                } else {
                    if ((u_var2 as i32) == 1i32) {
                        56
                    } else {
                        128
                    }
                }
            }
            // LAB_06cb5c23
            119 => {
                if (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    51
                } else {
                    slots[0x220 / 8] = 59_927;
                    120
                }
            }
            // LAB_06cb5458
            120 => {
                if (((0x3000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    if (((0xfc000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        116
                    } else {
                        slots[0x228 / 8] = 60_002;
                        121
                    }
                } else {
                    slots[0x228 / 8] = 60_001;
                    121
                }
            }
            // joined_r0x06cb615e
            121 => {
                if (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x230 / 8] = 59_979;
                    slots[0x238 / 8] = 60_174;
                    if (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        122
                    } else {
                        slots[0x240 / 8] = 60_211;
                        if ((u_var7 & 0x1fu32) == 0x1fu32) {
                            123
                        } else {
                            slots[0x248 / 8] = 60_108;
                            61
                        }
                    }
                } else {
                    slots[0x230 / 8] = 59_978;
                    slots[0x238 / 8] = 60_173;
                    122
                }
            }
            // LAB_06cb5497
            122 => {
                slots[0x240 / 8] = 60_210;
                if ((u_var7 & 0x1fu32) != 0x1fu32) {
                    60
                } else {
                    123
                }
            }
            // LAB_06cb5bd0
            123 => {
                slots[0x248 / 8] = 60_109;
                124
            }
            // LAB_06cb5bdb
            124 => {
                slots[0x250 / 8] = 60_189;
                slots[0x258 / 8] = 59_970;
                if (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    126
                } else {
                    125
                }
            }
            // LAB_06cb54f2
            125 => {
                slots[0x260 / 8] = 59_885;
                127
            }
            // LAB_06cb5c00
            126 => {
                slots[0x260 / 8] = 59_886;
                127
            }
            127 => {
                if (((0x1f000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    73
                } else {
                    slots[0x268 / 8] = 59_921;
                    slots[0x270 / 8] = 59_896;
                    74
                }
            }
            // LAB_06cb5931
            128 => {
                slots[0x220 / 8] = 59_927;
                slots[0x228 / 8] = 60_000;
                129
            }
            // LAB_06cb5947
            129 => {
                slots[0x230 / 8] = 59_979;
                slots[0x238 / 8] = 60_174;
                slots[0x240 / 8] = 60_211;
                slots[0x248 / 8] = 60_108;
                130
            }
            // LAB_06cb5973
            130 => {
                slots[0x250 / 8] = 60_188;
                slots[0x258 / 8] = 59_971;
                slots[0x260 / 8] = 59_886;
                if ((u_var2 as i32) == 2i32) {
                    if (((0xfe6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        73
                    } else {
                        slots[0x268 / 8] = 59_922;
                        75
                    }
                } else {
                    slots[0x268 / 8] = 59_923;
                    slots[0x270 / 8] = 59_896;
                    if ((u_var2 as i32) != 1i32) {
                        74
                    } else {
                        u_var6 = (u_var7 & 0x1fu32);
                        u_var10 =
                            ((0xf9f00000i64).wrapping_shr(((u_var6 as i8) as i32) as u32) as u64);
                        u_var8 = (u_var10 as u32);
                        if ((u_var10 & 1u64) == 0u64) {
                            72
                        } else {
                            131
                        }
                    }
                }
            }
            // LAB_06cb506d
            131 => {
                slots[0x278 / 8] = 59_901;
                u_var8 = 1u32;
                132
            }
            // LAB_06cb507d
            132 => {
                pc_var9 = 60_190;
                if (u_var6 == 15u32) {
                    pc_var9 = 60_191;
                    133
                } else {
                    133
                }
            }
            133 => {
                slots[0x280 / 8] = pc_var9;
                if (((0xf0000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x288 / 8] = 59_908;
                    if (((0x9f8ffe8u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        slots[0x290 / 8] = 59_918;
                        137
                    } else {
                        slots[0x290 / 8] = 59_920;
                        if (u_var8 != 0u32) {
                            135
                        } else {
                            slots[0x298 / 8] = 60_118;
                            138
                        }
                    }
                } else {
                    slots[0x288 / 8] = 59_909;
                    if (((0x9f8ffe8u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        slots[0x290 / 8] = 59_919;
                        if (u_var8 != 0u32) {
                            pc_var9 = 60_119;
                            134
                        } else {
                            136
                        }
                    } else {
                        slots[0x290 / 8] = 59_920;
                        if (u_var8 == 0u32) {
                            pc_var9 = 60_118;
                            134
                        } else {
                            135
                        }
                    }
                }
            }
            // LAB_06cb50df
            134 => {
                slots[0x298 / 8] = pc_var9;
                138
            }
            // LAB_06cb6100
            135 => {
                slots[0x298 / 8] = 60_119;
                139
            }
            // LAB_06cb6110
            136 => {
                slots[0x298 / 8] = 60_118;
                139
            }
            // LAB_06cb5a8e
            137 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (((0xf9f00000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    136
                } else {
                    slots[0x298 / 8] = 60_119;
                    138
                }
            }
            // LAB_06cb50e6
            138 => {
                u_var6 = (u_var7 & 0x1fu32);
                139
            }
            139 => {
                if (((0xe0000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    140
                } else {
                    slots[0x2a0 / 8] = 60_007;
                    144
                }
            }
            // LAB_06cb5a10
            140 => {
                slots[0x2a0 / 8] = 60_006;
                if ((u_var2 as i32) == 2i32) {
                    if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            slots[0x2a8 / 8] = 60_075;
                            143
                        } else {
                            142
                        }
                    } else {
                        141
                    }
                } else {
                    if ((u_var2 as i32) != 1i32) {
                        145
                    } else {
                        u_var6 = (u_var7 & 0x1fu32);
                        144
                    }
                }
            }
            // LAB_06cb5a39
            141 => {
                slots[0x2a8 / 8] = 60_077;
                143
            }
            // LAB_06cb5b69
            142 => {
                slots[0x2a8 / 8] = 60_076;
                143
            }
            143 => {
                if (((0xc00u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    slots[0x2b0 / 8] = 60_088;
                    return;
                } else {
                    146
                }
            }
            144 => {
                if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    slots[0x2a8 / 8] = 60_076;
                    146
                } else {
                    145
                }
            }
            // LAB_06cb557b
            145 => {
                slots[0x2a8 / 8] = 60_075;
                146
            }
            // LAB_06cb5586
            146 => {
                slots[0x2b0 / 8] = 60_087;
                return;
            }
            _ => unreachable!(),
        };
    }
}
