// SPDX-License-Identifier: MIT
//! Original GV100 clockmanager selector branches, with symbolic RM function IDs.
//! The match states preserve joins in the source-derived C control flow.

#![allow(unused_assignments, unused_parens, unused_variables)]

use super::{Input, Slots};

pub(crate) fn _nv005865rm(slots: &mut Slots, input: Input) {
    let mut b_var3: u8 = 0;
    let mut b_var5: u8 = 0;
    let mut b_var12: bool = false;
    let mut pc_var11: u32 = 0;
    let mut s_var4: i8 = 0;
    let mut u_var1: u16 = 0;
    let mut u_var2: u16 = 0;
    let mut u_var6: u32 = 0;
    let mut u_var7: u32 = 0;
    let mut u_var8: u32 = 0;
    let mut u_var9: u32 = 0;
    let mut u_var10: u64 = 0;
    let mut block = 0;
    loop {
        block = match block {
            0 => {
                u_var1 = input.chip;
                u_var2 = ((u_var1 as i32).wrapping_shr((5i32) as u32) as u16);
                u_var7 = (u_var1 as u32);
                b_var3 = (u_var1 as u8);
                if ((u_var2 as i32) == 2i32) {
                    pc_var11 = 20_015;
                    slots[0x128 / 8] = 20_584;
                    u_var6 = (((u_var1 as i32) & 0x1fi32) as u32);
                    slots[0x130 / 8] = 20_666;
                    u_var10 = ((0x3e0i64).wrapping_shr(((u_var6 as i8) as i32) as u32) as u64);
                    slots[0x138 / 8] = 20_155;
                    if ((u_var10 & 1u64) != 0u64) {
                        pc_var11 = 20_016;
                        135
                    } else {
                        135
                    }
                } else {
                    slots[0x120 / 8] = 20_015;
                    if ((u_var2 as i32) == 0i32) {
                        u_var6 = (u_var7 & 0x1fu32);
                        u_var10 =
                            ((0x3000000i64).wrapping_shr(((u_var6 as i8) as i32) as u32) as u64);
                        if ((u_var10 & 1u64) == 0u64) {
                            pc_var11 = 20_667;
                            slots[0x128 / 8] = 20_584;
                            if (u_var6 != 0x1bu32) {
                                pc_var11 = 20_666;
                                10
                            } else {
                                10
                            }
                        } else {
                            slots[0x128 / 8] = 20_583;
                            if (u_var6 == 0x1bu32) {
                                slots[0x130 / 8] = 20_667;
                                pc_var11 = 20_156;
                                11
                            } else {
                                slots[0x130 / 8] = 20_666;
                                slots[0x138 / 8] = 20_156;
                                if (u_var6 == 0x1au32) {
                                    12
                                } else {
                                    8
                                }
                            }
                        }
                    } else {
                        slots[0x128 / 8] = 20_584;
                        slots[0x130 / 8] = 20_666;
                        if ((u_var2 as i32) == 1i32) {
                            pc_var11 = 20_156;
                            u_var6 = (u_var7 & 0x1fu32);
                            u_var10 = ((0x80000000i64).wrapping_shr(((u_var6 as i8) as i32) as u32)
                                as u64);
                            if ((u_var10 & 1u64) == 0u64) {
                                pc_var11 = 20_155;
                                4
                            } else {
                                4
                            }
                        } else {
                            slots[0x138 / 8] = 20_155;
                            1
                        }
                    }
                }
            }
            // LAB_06cb04a0
            1 => {
                slots[0x140 / 8] = 20_152;
                2
            }
            // LAB_06cb04ab
            2 => {
                if ((u_var2 as i32) != 1i32) {
                    if ((u_var2 as i32) == 2i32) {
                        u_var6 = (u_var7 & 0x1fu32);
                        if (((0xc00u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                            136
                        } else {
                            138
                        }
                    } else {
                        13
                    }
                } else {
                    if ((u_var7 & 0x1fu32) == 10u32) {
                        6
                    } else {
                        3
                    }
                }
            }
            // LAB_06cb0d80
            3 => {
                if ((u_var7 & 0x1fu32) == 0x1cu32) {
                    5
                } else {
                    u_var6 = (u_var7 & 0x1fu32);
                    if (((0x3e0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        if (((0x9f8f800u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            if (u_var6 == 0x1du32) {
                                140
                            } else {
                                if (((0xc0000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64)
                                {
                                    139
                                } else {
                                    13
                                }
                            }
                        } else {
                            slots[0x148 / 8] = 20_401;
                            7
                        }
                    } else {
                        slots[0x148 / 8] = 20_407;
                        7
                    }
                }
            }
            4 => {
                slots[0x138 / 8] = pc_var11;
                if (u_var6 == 10u32) {
                    slots[0x140 / 8] = 20_144;
                    6
                } else {
                    if (u_var6 != 0x1cu32) {
                        if (((0x3e8u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            if (((0x8f800u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                                slots[0x140 / 8] = 20_145;
                                3
                            } else {
                                if (((0x9f00000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                                    slots[0x140 / 8] = 20_143;
                                    3
                                } else {
                                    if ((u_var10 & 1u64) == 0u64) {
                                        if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64)
                                            != 0u64)
                                        {
                                            137
                                        } else {
                                            1
                                        }
                                    } else {
                                        9
                                    }
                                }
                            }
                        } else {
                            slots[0x140 / 8] = 20_153;
                            3
                        }
                    } else {
                        slots[0x140 / 8] = 20_149;
                        5
                    }
                }
            }
            // LAB_06cb107b
            5 => {
                slots[0x148 / 8] = 20_406;
                7
            }
            // LAB_06cb056d
            6 => {
                slots[0x148 / 8] = 20_400;
                7
            }
            // LAB_06cb0578
            7 => {
                if ((u_var7 & 0x1fu32) != 11u32) {
                    15
                } else {
                    slots[0x150 / 8] = 19_775;
                    17
                }
            }
            // LAB_06cae6f0
            8 => {
                if (((0x18000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    if ((u_var10 & 1u64) != 0u64) {
                        9
                    } else {
                        1
                    }
                } else {
                    slots[0x140 / 8] = 20_151;
                    13
                }
            }
            // LAB_06cb06b9
            9 => {
                slots[0x140 / 8] = 20_154;
                2
            }
            10 => {
                slots[0x130 / 8] = pc_var11;
                pc_var11 = 20_155;
                11
            }
            // LAB_06cae81e
            11 => {
                slots[0x138 / 8] = pc_var11;
                if (u_var6 != 0x1au32) {
                    8
                } else {
                    12
                }
            }
            // LAB_06cae82e
            12 => {
                slots[0x140 / 8] = 20_150;
                13
            }
            // LAB_06cae839
            13 => {
                slots[0x148 / 8] = 20_399;
                14
            }
            // LAB_06cae844
            14 => {
                if ((u_var2 as i32) == 1i32) {
                    7
                } else {
                    15
                }
            }
            // LAB_06cae84e
            15 => {
                slots[0x150 / 8] = 19_776;
                if ((u_var2 as i32) == 0i32) {
                    pc_var11 = 20_076;
                    if (((0xfd000000u64).wrapping_shr((((u_var7 & 0x1fu32) as i8) as i32) as u32)
                        & 1u64)
                        != 0u64)
                    {
                        pc_var11 = 20_077;
                        16
                    } else {
                        16
                    }
                } else {
                    if ((u_var2 as i32) != 1i32) {
                        slots[0x158 / 8] = 20_076;
                        142
                    } else {
                        17
                    }
                }
            }
            16 => {
                slots[0x158 / 8] = pc_var11;
                if (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    slots[0x160 / 8] = 19_865;
                    28
                } else {
                    slots[0x160 / 8] = 19_864;
                    143
                }
            }
            17 => {
                if (((0x3efu64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x158 / 8] = 20_076;
                    slots[0x160 / 8] = 19_864;
                    18
                } else {
                    slots[0x158 / 8] = 20_077;
                    slots[0x160 / 8] = 19_865;
                    18
                }
            }
            18 => {
                if (((0x89f8f800u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    slots[0x168 / 8] = 19_874;
                    19
                } else {
                    28
                }
            }
            // LAB_06cb05d0
            19 => {
                if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    pc_var11 = 19_862;
                    if (((15u64).wrapping_shr((((u_var7 & 0x1fu32) as i8) as i32) as u32) & 1u64)
                        == 0u64)
                    {
                        pc_var11 = 19_861;
                        20
                    } else {
                        20
                    }
                } else {
                    slots[0x170 / 8] = 19_863;
                    21
                }
            }
            20 => {
                slots[0x170 / 8] = pc_var11;
                21
            }
            // LAB_06cb05ea
            21 => {
                if (((0x3efu64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x178 / 8] = 19_858;
                    slots[0x180 / 8] = 19_855;
                    22
                } else {
                    slots[0x178 / 8] = 19_860;
                    slots[0x180 / 8] = 19_857;
                    22
                }
            }
            22 => {
                slots[0x188 / 8] = 20_081;
                u_var6 = (u_var7 & 0x1fu32);
                pc_var11 = 20_086;
                if (((7u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) != 0u64) {
                    pc_var11 = 20_087;
                    23
                } else {
                    23
                }
            }
            23 => {
                slots[0x190 / 8] = pc_var11;
                if (((0x8080000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    if (((15u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        33
                    } else {
                        slots[0x198 / 8] = 21_004;
                        24
                    }
                } else {
                    slots[0x198 / 8] = 21_006;
                    24
                }
            }
            24 => {
                if (u_var6 != 3u32) {
                    146
                } else {
                    25
                }
            }
            // LAB_06cb0666
            25 => {
                slots[0x1a0 / 8] = 20_598;
                26
            }
            // LAB_06caf102
            26 => {
                pc_var11 = 21_019;
                if (((0x3efu64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) & 1u64) != 0u64) {
                    pc_var11 = 21_022;
                    27
                } else {
                    27
                }
            }
            27 => {
                slots[0x1a8 / 8] = pc_var11;
                147
            }
            // LAB_06cae8a5
            28 => {
                slots[0x168 / 8] = 19_875;
                if ((u_var2 as i32) == 1i32) {
                    19
                } else {
                    if ((u_var2 as i32) != 0i32) {
                        144
                    } else {
                        29
                    }
                }
            }
            // LAB_06cae8c3
            29 => {
                u_var6 = (((u_var1 as i32) & 0x1fi32) as u32);
                if (((0xff000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x170 / 8] = 19_861;
                    slots[0x178 / 8] = 19_858;
                    u_var6 = (u_var7 & 0x1fu32);
                    slots[0x180 / 8] = 19_855;
                    u_var9 = (((0xff000000i64).wrapping_shr(((u_var6 as i8) as i32) as u32)
                        as u32)
                        & 1u32);
                    30
                } else {
                    slots[0x170 / 8] = 19_862;
                    u_var9 = 1u32;
                    slots[0x178 / 8] = 19_860;
                    slots[0x180 / 8] = 19_857;
                    30
                }
            }
            30 => {
                pc_var11 = 20_081;
                u_var10 = ((0x3000000i64).wrapping_shr(((u_var6 as i8) as i32) as u32) as u64);
                u_var8 = (u_var10 as u32);
                if ((u_var10 & 1u64) != 0u64) {
                    pc_var11 = 20_082;
                    31
                } else {
                    31
                }
            }
            31 => {
                slots[0x188 / 8] = pc_var11;
                pc_var11 = 20_087;
                if (u_var9 == 0u32) {
                    pc_var11 = 20_086;
                    32
                } else {
                    32
                }
            }
            32 => {
                slots[0x190 / 8] = pc_var11;
                if ((u_var10 & 1u64) == 0u64) {
                    if (((0xfc000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                        slots[0x198 / 8] = 21_004;
                        146
                    } else {
                        33
                    }
                } else {
                    slots[0x198 / 8] = 21_003;
                    slots[0x1a0 / 8] = 20_597;
                    34
                }
            }
            // LAB_06caf097
            33 => {
                slots[0x198 / 8] = 21_005;
                if (((u_var2 as i32) == 1i32) && ((u_var7 & 0x1fu32) == 3u32)) {
                    25
                } else {
                    146
                }
            }
            // LAB_06cae95d
            34 => {
                pc_var11 = 21_019;
                if (u_var9 != 0u32) {
                    pc_var11 = 21_022;
                    35
                } else {
                    35
                }
            }
            35 => {
                slots[0x1a8 / 8] = pc_var11;
                pc_var11 = 21_001;
                if (u_var6 == 0x18u32) {
                    pc_var11 = 21_002;
                    36
                } else {
                    36
                }
            }
            36 => {
                slots[0x1b0 / 8] = pc_var11;
                if ((u_var8 & 1u32) == 0u32) {
                    slots[0x1b8 / 8] = 21_007;
                    if (((0x1f000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        38
                    } else {
                        slots[0x1c0 / 8] = 20_162;
                        pc_var11 = 20_159;
                        if (((0xff000000u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64)
                            == 0u64)
                        {
                            pc_var11 = 20_160;
                            43
                        } else {
                            43
                        }
                    }
                } else {
                    slots[0x1b8 / 8] = 21_008;
                    if (((0x1f000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        38
                    } else {
                        pc_var11 = 20_159;
                        slots[0x1c0 / 8] = 20_162;
                        if (((0xff000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            41
                        } else {
                            37
                        }
                    }
                }
            }
            // LAB_06cae9f2
            37 => {
                slots[0x1c8 / 8] = pc_var11;
                u_var6 = (((u_var1 as i32) & 0x1fi32) as u32);
                if (((0xe0000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    44
                } else {
                    42
                }
            }
            // LAB_06cae9b8
            38 => {
                pc_var11 = 20_164;
                if (((0xe0000000u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) != 0u64) {
                    pc_var11 = 20_163;
                    39
                } else {
                    39
                }
            }
            39 => {
                slots[0x1c0 / 8] = pc_var11;
                40
            }
            // LAB_06cae9dc
            40 => {
                if (((0xff000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    41
                } else {
                    slots[0x1c8 / 8] = 20_159;
                    if (((0xe0000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        151
                    } else {
                        42
                    }
                }
            }
            // LAB_06cae9eb
            41 => {
                pc_var11 = 20_160;
                37
            }
            // LAB_06caea0d
            42 => {
                slots[0x1d0 / 8] = 21_142;
                46
            }
            43 => {
                slots[0x1c8 / 8] = pc_var11;
                u_var6 = (u_var7 & 0x1fu32);
                if (((0xe0000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    42
                } else {
                    44
                }
            }
            // LAB_06caf305
            44 => {
                slots[0x1d0 / 8] = 21_143;
                45
            }
            // LAB_06caf310
            45 => {
                u_var6 = (u_var7 & 0x1fu32);
                46
            }
            46 => {
                s_var4 = (u_var6 as i8);
                if (u_var6 == 0x1du32) {
                    slots[0x1d8 / 8] = 19_815;
                    slots[0x1e0 / 8] = 21_387;
                    48
                } else {
                    slots[0x1d8 / 8] = 19_814;
                    pc_var11 = 21_386;
                    if (((0xc0000000u64).wrapping_shr((s_var4 as i32) as u32) & 1u64) != 0u64) {
                        pc_var11 = 21_388;
                        47
                    } else {
                        47
                    }
                }
            }
            47 => {
                slots[0x1e0 / 8] = pc_var11;
                48
            }
            48 => {
                if (((0x1f000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    pc_var11 = 21_132;
                    if (((0xe0000000u64).wrapping_shr((s_var4 as i32) as u32) & 1u64) != 0u64) {
                        pc_var11 = 21_131;
                        55
                    } else {
                        55
                    }
                } else {
                    slots[0x1e8 / 8] = 21_130;
                    pc_var11 = 20_468;
                    if (((0xff000000u64).wrapping_shr((s_var4 as i32) as u32) & 1u64) != 0u64) {
                        pc_var11 = 20_467;
                        49
                    } else {
                        49
                    }
                }
            }
            49 => {
                slots[0x1f0 / 8] = pc_var11;
                if (((0x3000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    57
                } else {
                    50
                }
            }
            // LAB_06caea84
            50 => {
                if (((0xfc000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    153
                } else {
                    slots[0x1f8 / 8] = 20_470;
                    51
                }
            }
            // LAB_06caf3a3
            51 => {
                slots[0x200 / 8] = 20_084;
                if (((0x3000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    59
                } else {
                    slots[0x208 / 8] = 21_141;
                    52
                }
            }
            // LAB_06caf3cd
            52 => {
                u_var10 = ((0xff000000i64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) as u64);
                u_var6 = ((u_var10 as u32) & 1u32);
                if ((u_var10 & 1u64) == 0u64) {
                    60
                } else {
                    slots[0x210 / 8] = 21_135;
                    u_var10 =
                        ((0x3000000i64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) as u64);
                    u_var9 = ((u_var10 as u32) & 1u32);
                    if ((u_var10 & 1u64) != 0u64) {
                        slots[0x218 / 8] = 21_075;
                        pc_var11 = 20_791;
                        slots[0x220 / 8] = 21_106;
                        62
                    } else {
                        53
                    }
                }
            }
            // LAB_06caf420
            53 => {
                slots[0x218 / 8] = 21_074;
                slots[0x220 / 8] = 21_105;
                if (u_var6 == 0u32) {
                    54
                } else {
                    slots[0x228 / 8] = 20_791;
                    63
                }
            }
            // LAB_06caedd7
            54 => {
                pc_var11 = 20_790;
                62
            }
            55 => {
                slots[0x1e8 / 8] = pc_var11;
                pc_var11 = 20_467;
                if (((0xff000000u64).wrapping_shr((s_var4 as i32) as u32) & 1u64) == 0u64) {
                    pc_var11 = 20_468;
                    56
                } else {
                    56
                }
            }
            56 => {
                slots[0x1f0 / 8] = pc_var11;
                if (((0x3000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    50
                } else {
                    57
                }
            }
            // LAB_06caed57
            57 => {
                slots[0x1f8 / 8] = 20_469;
                58
            }
            // LAB_06caed62
            58 => {
                slots[0x200 / 8] = 20_083;
                59
            }
            // LAB_06caed72
            59 => {
                pc_var11 = 21_135;
                slots[0x208 / 8] = 21_140;
                u_var10 = ((0xff000000i64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) as u64);
                u_var6 = ((u_var10 as u32) & 1u32);
                if ((u_var10 & 1u64) == 0u64) {
                    60
                } else {
                    61
                }
            }
            // LAB_06caed93
            60 => {
                u_var6 = 0u32;
                pc_var11 = 21_136;
                61
            }
            61 => {
                slots[0x210 / 8] = pc_var11;
                u_var10 = ((0x3000000i64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) as u64);
                u_var9 = ((u_var10 as u32) & 1u32);
                if ((u_var10 & 1u64) == 0u64) {
                    53
                } else {
                    slots[0x218 / 8] = 21_075;
                    pc_var11 = 20_791;
                    slots[0x220 / 8] = 21_106;
                    if (u_var6 == 0u32) {
                        54
                    } else {
                        62
                    }
                }
            }
            // LAB_06caedde
            62 => {
                slots[0x228 / 8] = pc_var11;
                63
            }
            63 => {
                if (((0x3f000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x230 / 8] = 21_171;
                    65
                } else {
                    slots[0x230 / 8] = 21_170;
                    if (u_var9 != 0u32) {
                        66
                    } else {
                        64
                    }
                }
            }
            // LAB_06caf47e
            64 => {
                slots[0x238 / 8] = 20_809;
                67
            }
            // LAB_06caf465
            65 => {
                if (((0x3000000u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) & 1u64)
                    == 0u64)
                {
                    64
                } else {
                    66
                }
            }
            // LAB_06caee09
            66 => {
                slots[0x238 / 8] = 20_810;
                67
            }
            67 => {
                if (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x240 / 8] = 20_818;
                    slots[0x248 / 8] = 20_824;
                    70
                } else {
                    slots[0x240 / 8] = 20_819;
                    slots[0x248 / 8] = 20_825;
                    68
                }
            }
            // LAB_06caf4ae
            68 => {
                slots[0x250 / 8] = 20_817;
                slots[0x258 / 8] = 20_814;
                slots[0x260 / 8] = 20_848;
                slots[0x268 / 8] = 20_846;
                slots[0x270 / 8] = 20_827;
                slots[0x278 / 8] = 20_539;
                slots[0x280 / 8] = 20_823;
                slots[0x288 / 8] = 20_821;
                slots[0x290 / 8] = 20_536;
                slots[0x298 / 8] = 20_670;
                slots[0x2a0 / 8] = 20_830;
                slots[0x2a8 / 8] = 21_030;
                slots[0x2b0 / 8] = 20_519;
                if (((0x3000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    71
                } else {
                    69
                }
            }
            // LAB_06caeeeb
            69 => {
                slots[0x2b8 / 8] = 20_533;
                72
            }
            // LAB_06caee39
            70 => {
                if (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    68
                } else {
                    slots[0x250 / 8] = 20_815;
                    slots[0x258 / 8] = 20_812;
                    slots[0x260 / 8] = 20_849;
                    slots[0x268 / 8] = 20_847;
                    slots[0x270 / 8] = 20_826;
                    slots[0x278 / 8] = 20_540;
                    slots[0x280 / 8] = 20_822;
                    slots[0x288 / 8] = 20_820;
                    slots[0x290 / 8] = 20_535;
                    slots[0x298 / 8] = 20_669;
                    slots[0x2a0 / 8] = 20_829;
                    slots[0x2a8 / 8] = 21_031;
                    slots[0x2b0 / 8] = 20_520;
                    if (((0x3000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        69
                    } else {
                        71
                    }
                }
            }
            // LAB_06caf54c
            71 => {
                slots[0x2b8 / 8] = 20_532;
                72
            }
            // LAB_06caeef6
            72 => {
                pc_var11 = 20_179;
                if (((0xff000000u64).wrapping_shr((((u_var7 & 0x1fu32) as i8) as i32) as u32)
                    & 1u64)
                    != 0u64)
                {
                    pc_var11 = 20_177;
                    73
                } else {
                    73
                }
            }
            73 => {
                slots[0x2c0 / 8] = pc_var11;
                if (((0x1f000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    slots[0x2c8 / 8] = 20_172;
                    slots[0x2d0 / 8] = 20_725;
                    189
                } else {
                    if (((0xe0000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        74
                    } else {
                        78
                    }
                }
            }
            // LAB_06cb0354
            74 => {
                slots[0x2c8 / 8] = 20_173;
                if ((u_var2 as i32) != 1i32) {
                    80
                } else {
                    75
                }
            }
            // LAB_06cb036e
            75 => {
                if (((0xe0000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    188
                } else {
                    slots[0x2d0 / 8] = 20_724;
                    if (((7u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        190
                    } else {
                        76
                    }
                }
            }
            // LAB_06caff55
            76 => {
                slots[0x2d8 / 8] = 20_176;
                77
            }
            // LAB_06caff60
            77 => {
                slots[0x2e0 / 8] = 20_572;
                191
            }
            // LAB_06cafff0
            78 => {
                slots[0x2c8 / 8] = 20_170;
                79
            }
            // LAB_06cafffb
            79 => {
                if ((u_var2 as i32) == 1i32) {
                    75
                } else {
                    80
                }
            }
            // LAB_06cb0005
            80 => {
                if ((u_var2 as i32) != 2i32) {
                    188
                } else {
                    slots[0x2d8 / 8] = 20_175;
                    pc_var11 = 20_725;
                    if (((0xfe6u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) & 1u64)
                        != 0u64)
                    {
                        pc_var11 = 20_724;
                        81
                    } else {
                        81
                    }
                }
            }
            81 => {
                slots[0x2d0 / 8] = pc_var11;
                82
            }
            // LAB_06cb0043
            82 => {
                slots[0x2e0 / 8] = 20_571;
                if ((u_var2 as i32) == 2i32) {
                    if (((0x3e6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        slots[0x2e8 / 8] = 20_480;
                        85
                    } else {
                        slots[0x2e8 / 8] = 20_481;
                        slots[0x2f0 / 8] = 20_477;
                        slots[0x2f8 / 8] = 20_852;
                        86
                    }
                } else {
                    83
                }
            }
            // LAB_06caf660
            83 => {
                slots[0x2e8 / 8] = 20_480;
                if ((u_var2 as i32) == 1i32) {
                    if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        192
                    } else {
                        84
                    }
                } else {
                    if ((u_var2 as i32) == 0i32) {
                        197
                    } else {
                        85
                    }
                }
            }
            // LAB_06caf689
            84 => {
                slots[0x2f0 / 8] = 20_478;
                193
            }
            // LAB_06cafdc5
            85 => {
                slots[0x2f0 / 8] = 20_477;
                if ((u_var2 as i32) == 0i32) {
                    pc_var11 = 20_852;
                    if (((0xff000000u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) & 1u64)
                        != 0u64)
                    {
                        pc_var11 = 20_853;
                        199
                    } else {
                        199
                    }
                } else {
                    if ((u_var2 as i32) == 1i32) {
                        193
                    } else {
                        slots[0x2f8 / 8] = 20_852;
                        86
                    }
                }
            }
            86 => {
                slots[0x300 / 8] = 21_104;
                87
            }
            // LAB_06cb00b0
            87 => {
                if (((u_var2 as i32) != 2i32)
                    || (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64))
                {
                    201
                } else {
                    88
                }
            }
            // LAB_06caf6d7
            88 => {
                slots[0x308 / 8] = 21_032;
                if ((u_var2 as i32) == 0i32) {
                    203
                } else {
                    89
                }
            }
            // LAB_06caefdf
            89 => {
                if ((u_var2 as i32) == 1i32) {
                    b_var12 = (((7u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64);
                    if b_var12 {
                        slots[0x310 / 8] = 21_078;
                        pc_var11 = 20_522;
                        slots[0x318 / 8] = 20_323;
                        slots[0x320 / 8] = 20_995;
                        92
                    } else {
                        slots[0x310 / 8] = 21_077;
                        pc_var11 = 20_523;
                        slots[0x318 / 8] = 20_322;
                        slots[0x320 / 8] = 20_994;
                        92
                    }
                } else {
                    slots[0x310 / 8] = 21_078;
                    slots[0x318 / 8] = 20_323;
                    slots[0x320 / 8] = 20_995;
                    slots[0x328 / 8] = 20_522;
                    90
                }
            }
            // LAB_06caf594
            90 => {
                slots[0x330 / 8] = 19_939;
                if ((u_var2 as i32) == 0i32) {
                    91
                } else {
                    93
                }
            }
            // LAB_06cafb3a
            91 => {
                b_var5 = (((b_var3 as i32) & 0x1fi32) as u8);
                u_var6 = ((0xff000000i64).wrapping_shr((b_var5 as i32) as u32) as u32);
                208
            }
            92 => {
                slots[0x328 / 8] = pc_var11;
                if b_var12 {
                    90
                } else {
                    slots[0x330 / 8] = 19_938;
                    93
                }
            }
            93 => {
                slots[0x338 / 8] = 20_069;
                if ((u_var2 as i32) != 1i32) {
                    94
                } else {
                    pc_var11 = 20_606;
                    u_var10 = ((7i64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) as u64);
                    u_var6 = (u_var10 as u32);
                    if ((u_var10 & 1u64) == 0u64) {
                        pc_var11 = 20_607;
                        95
                    } else {
                        95
                    }
                }
            }
            // LAB_06caf779
            94 => {
                pc_var11 = 20_607;
                210
            }
            95 => {
                slots[0x340 / 8] = pc_var11;
                96
            }
            // LAB_06caf5ed
            96 => {
                u_var6 = (u_var6 & 1u32);
                u_var9 = (u_var7 & 0x1fu32);
                if (((0x3e8u64).wrapping_shr((u_var9) as u32) & 1u64) == 0u64) {
                    if (((0x8f800u64).wrapping_shr((u_var9) as u32) & 1u64) == 0u64) {
                        if (((0x9f00000u64).wrapping_shr((u_var9) as u32) & 1u64) == 0u64) {
                            if (u_var6 == 0u32) {
                                212
                            } else {
                                slots[0x348 / 8] = 20_603;
                                97
                            }
                        } else {
                            slots[0x348 / 8] = 20_600;
                            98
                        }
                    } else {
                        slots[0x348 / 8] = 20_601;
                        98
                    }
                } else {
                    slots[0x348 / 8] = 20_604;
                    98
                }
            }
            // LAB_06cb1024
            97 => {
                u_var6 = (((7i64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) as u32) & 1u32);
                98
            }
            98 => {
                if (u_var6 == 0u32) {
                    slots[0x350 / 8] = 20_428;
                    pc_var11 = 20_466;
                    99
                } else {
                    slots[0x350 / 8] = 20_427;
                    pc_var11 = 20_465;
                    99
                }
            }
            99 => {
                slots[0x358 / 8] = pc_var11;
                pc_var11 = 20_524;
                if (u_var6 == 0u32) {
                    pc_var11 = 20_525;
                    100
                } else {
                    100
                }
            }
            100 => {
                slots[0x360 / 8] = pc_var11;
                if (u_var6 != 0u32) {
                    slots[0x368 / 8] = 20_066;
                    101
                } else {
                    107
                }
            }
            // LAB_06caf864
            101 => {
                u_var6 = (u_var7 & 0x1fu32);
                if (u_var6 == 3u32) {
                    slots[0x370 / 8] = 20_556;
                    103
                } else {
                    pc_var11 = 20_555;
                    if (((7u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) == 0u64) {
                        pc_var11 = 20_557;
                        102
                    } else {
                        102
                    }
                }
            }
            102 => {
                slots[0x370 / 8] = pc_var11;
                103
            }
            103 => {
                if (((u_var1 as i32) & 0x1fi32) != 0i32) {
                    if (u_var6 != 0x1fu32) {
                        220
                    } else {
                        108
                    }
                } else {
                    104
                }
            }
            // LAB_06cb0149
            104 => {
                slots[0x378 / 8] = 20_721;
                if ((u_var2 as i32) == 1i32) {
                    110
                } else {
                    105
                }
            }
            // LAB_06caf8a0
            105 => {
                if ((u_var2 as i32) == 0i32) {
                    226
                } else {
                    slots[0x380 / 8] = 20_719;
                    slots[0x388 / 8] = 20_988;
                    if ((u_var2 as i32) != 2i32) {
                        if ((u_var2 as i32) == 0i32) {
                            229
                        } else {
                            231
                        }
                    } else {
                        if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                            if (((6u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                                231
                            } else {
                                106
                            }
                        } else {
                            slots[0x390 / 8] = 20_433;
                            slots[0x398 / 8] = 20_472;
                            254
                        }
                    }
                }
            }
            // LAB_06cb0fff
            106 => {
                slots[0x390 / 8] = 20_432;
                232
            }
            // LAB_06caf843
            107 => {
                slots[0x368 / 8] = 20_067;
                if ((u_var2 as i32) == 1i32) {
                    101
                } else {
                    if ((u_var2 as i32) == 0i32) {
                        219
                    } else {
                        slots[0x370 / 8] = 20_557;
                        if (((u_var2 as i32) != 2i32)
                            || (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                                == 0u64))
                        {
                            220
                        } else {
                            108
                        }
                    }
                }
            }
            // LAB_06caf88b
            108 => {
                slots[0x378 / 8] = 20_723;
                109
            }
            // LAB_06caf896
            109 => {
                if ((u_var2 as i32) != 1i32) {
                    105
                } else {
                    110
                }
            }
            // LAB_06cb015e
            110 => {
                u_var10 =
                    ((0x3e8i64).wrapping_shr((((u_var7 & 0x1fu32) as i8) as i32) as u32) as u64);
                u_var6 = (u_var10 as u32);
                if ((u_var10 & 1u64) == 0u64) {
                    if (((7u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        slots[0x380 / 8] = 20_719;
                        slots[0x388 / 8] = 20_988;
                        111
                    } else {
                        slots[0x380 / 8] = 20_717;
                        slots[0x388 / 8] = 20_988;
                        111
                    }
                } else {
                    slots[0x380 / 8] = 20_718;
                    slots[0x388 / 8] = 20_988;
                    112
                }
            }
            111 => {
                u_var6 = ((0x3e8i64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) as u32);
                112
            }
            112 => {
                u_var6 = (u_var6 & 1u32);
                u_var9 = (u_var7 & 0x1fu32);
                if (u_var9 == 10u32) {
                    slots[0x390 / 8] = 20_430;
                    251
                } else {
                    if (u_var9 == 0x1cu32) {
                        slots[0x390 / 8] = 20_434;
                        251
                    } else {
                        if (u_var6 == 0u32) {
                            if (((0x9f8f800u64).wrapping_shr((u_var9) as u32) & 1u64) == 0u64) {
                                if (((0xe0000000u64).wrapping_shr((u_var9) as u32) & 1u64) != 0u64)
                                {
                                    106
                                } else {
                                    if (((7u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                                        == 0u64)
                                    {
                                        231
                                    } else {
                                        230
                                    }
                                }
                            } else {
                                slots[0x390 / 8] = 20_431;
                                252
                            }
                        } else {
                            slots[0x390 / 8] = 20_436;
                            113
                        }
                    }
                }
            }
            // LAB_06cb0a24
            113 => {
                slots[0x398 / 8] = 20_475;
                114
            }
            // LAB_06cb01cb
            114 => {
                if ((u_var7 & 0x1fu32) != 0x1fu32) {
                    255
                } else {
                    slots[0x3a0 / 8] = 20_514;
                    115
                }
            }
            // LAB_06cb01df
            115 => {
                b_var5 = (((b_var3 as i32) & 0x1fi32) as u8);
                if (((0x3e8u64).wrapping_shr((b_var5 as i32) as u32) & 1u64) == 0u64) {
                    pc_var11 = 20_462;
                    if (((7u64).wrapping_shr((b_var5 as i32) as u32) & 1u64) == 0u64) {
                        pc_var11 = 20_460;
                        116
                    } else {
                        116
                    }
                } else {
                    slots[0x3a8 / 8] = 20_463;
                    117
                }
            }
            116 => {
                slots[0x3a8 / 8] = pc_var11;
                117
            }
            117 => {
                pc_var11 = 20_490;
                if (((7u64).wrapping_shr((b_var5 as i32) as u32) & 1u64) != 0u64) {
                    pc_var11 = 20_491;
                    118
                } else {
                    118
                }
            }
            118 => {
                slots[0x3b0 / 8] = pc_var11;
                if (((0x3e8u64).wrapping_shr((b_var5 as i32) as u32) & 1u64) == 0u64) {
                    if (((7u64).wrapping_shr((b_var5 as i32) as u32) & 1u64) == 0u64) {
                        242
                    } else {
                        slots[0x3b8 / 8] = 20_091;
                        121
                    }
                } else {
                    slots[0x3b8 / 8] = 20_092;
                    119
                }
            }
            // LAB_06cb023b
            119 => {
                slots[0x3c0 / 8] = 20_080;
                if (((15u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    123
                } else {
                    120
                }
            }
            // LAB_06cb025a
            120 => {
                slots[0x3c8 / 8] = 20_851;
                slots[0x3d0 / 8] = 20_577;
                124
            }
            // LAB_06cb0d0c
            121 => {
                pc_var11 = 20_078;
                if (((7u64).wrapping_shr((b_var5 as i32) as u32) & 1u64) != 0u64) {
                    pc_var11 = 20_079;
                    122
                } else {
                    122
                }
            }
            122 => {
                slots[0x3c0 / 8] = pc_var11;
                if (((15u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    120
                } else {
                    123
                }
            }
            // LAB_06cb0d44
            123 => {
                slots[0x3c8 / 8] = 20_850;
                slots[0x3d0 / 8] = 20_576;
                124
            }
            124 => {
                if (((7u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x3d8 / 8] = 20_495;
                    u_var10 =
                        ((7i64).wrapping_shr((((u_var7 & 0x1fu32) as i8) as i32) as u32) as u64);
                    u_var6 = (u_var10 as u32);
                    if (((0x3e8u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if ((u_var10 & 1u64) != 0u64) {
                            125
                        } else {
                            slots[0x3e0 / 8] = 19_878;
                            126
                        }
                    } else {
                        slots[0x3e0 / 8] = 19_877;
                        129
                    }
                } else {
                    slots[0x3d8 / 8] = 20_496;
                    if (((0x3e8u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        125
                    } else {
                        slots[0x3e0 / 8] = 19_877;
                        127
                    }
                }
            }
            // LAB_06cb1040
            125 => {
                slots[0x3e0 / 8] = 19_876;
                126
            }
            // LAB_06cb0f24
            126 => {
                u_var6 = ((7i64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) as u32);
                129
            }
            // LAB_06cb02a4
            127 => {
                slots[0x3e8 / 8] = 19_771;
                slots[0x3f0 / 8] = 21_010;
                128
            }
            // LAB_06cb02ba
            128 => {
                slots[0x3f8 / 8] = 21_027;
                131
            }
            // LAB_06cb0c21
            129 => {
                if ((u_var6 & 1u32) != 0u32) {
                    127
                } else {
                    slots[0x3e8 / 8] = 19_772;
                    130
                }
            }
            // LAB_06cb0c35
            130 => {
                slots[0x3f0 / 8] = 21_009;
                if ((u_var2 as i32) == 0i32) {
                    245
                } else {
                    if ((u_var2 as i32) != 1i32) {
                        260
                    } else {
                        if (((7u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                            128
                        } else {
                            slots[0x3f8 / 8] = 21_026;
                            131
                        }
                    }
                }
            }
            131 => {
                if (((0x3e8u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x400 / 8] = 20_855;
                    if (((7u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        134
                    } else {
                        132
                    }
                } else {
                    slots[0x400 / 8] = 20_854;
                    if (((7u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        132
                    } else {
                        134
                    }
                }
            }
            // LAB_06cb0ca0
            132 => {
                slots[0x408 / 8] = 20_547;
                slots[0x410 / 8] = 21_115;
                u_var10 = ((7i64).wrapping_shr((((u_var7 & 0x1fu32) as i8) as i32) as u32) as u64);
                u_var6 = (u_var10 as u32);
                if (((0x3e8u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    pc_var11 = 20_508;
                    if ((u_var10 & 1u64) == 0u64) {
                        pc_var11 = 20_506;
                        133
                    } else {
                        133
                    }
                } else {
                    slots[0x418 / 8] = 20_509;
                    262
                }
            }
            133 => {
                slots[0x418 / 8] = pc_var11;
                261
            }
            // LAB_06cb02ee
            134 => {
                slots[0x408 / 8] = 20_546;
                slots[0x410 / 8] = 21_116;
                if (((0x3e8u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x418 / 8] = 20_508;
                    261
                } else {
                    slots[0x418 / 8] = 20_509;
                    pc_var11 = 20_483;
                    263
                }
            }
            135 => {
                slots[0x120 / 8] = pc_var11;
                if (((0xc00u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    if ((u_var10 & 1u64) == 0u64) {
                        if (((6u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            1
                        } else {
                            137
                        }
                    } else {
                        slots[0x140 / 8] = 20_147;
                        138
                    }
                } else {
                    slots[0x140 / 8] = 20_148;
                    136
                }
            }
            // LAB_06cae778
            136 => {
                slots[0x148 / 8] = 20_405;
                141
            }
            // LAB_06cb0df8
            137 => {
                slots[0x140 / 8] = 20_146;
                2
            }
            // LAB_06cb04d5
            138 => {
                if (((0x3e0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    if (u_var6 == 1u32) {
                        140
                    } else {
                        if (u_var6 != 2u32) {
                            13
                        } else {
                            139
                        }
                    }
                } else {
                    slots[0x148 / 8] = 20_404;
                    141
                }
            }
            // LAB_06cb118a
            139 => {
                slots[0x148 / 8] = 20_403;
                14
            }
            // LAB_06cb116e
            140 => {
                slots[0x148 / 8] = 20_402;
                14
            }
            141 => {
                slots[0x150 / 8] = 19_776;
                slots[0x158 / 8] = 20_076;
                142
            }
            // LAB_06cae799
            142 => {
                slots[0x160 / 8] = 19_864;
                if ((u_var2 as i32) != 2i32) {
                    143
                } else {
                    if (((0xfe0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        28
                    } else {
                        slots[0x168 / 8] = 19_874;
                        slots[0x170 / 8] = 19_861;
                        slots[0x178 / 8] = 19_858;
                        145
                    }
                }
            }
            // LAB_06caf32b
            143 => {
                slots[0x168 / 8] = 19_875;
                if ((u_var2 as i32) == 0i32) {
                    29
                } else {
                    144
                }
            }
            // LAB_06caf340
            144 => {
                slots[0x170 / 8] = 19_861;
                if ((u_var2 as i32) != 1i32) {
                    slots[0x178 / 8] = 19_858;
                    145
                } else {
                    21
                }
            }
            // LAB_06caf360
            145 => {
                slots[0x180 / 8] = 19_855;
                slots[0x188 / 8] = 20_081;
                slots[0x190 / 8] = 20_086;
                slots[0x198 / 8] = 21_005;
                146
            }
            // LAB_06caf0c0
            146 => {
                slots[0x1a0 / 8] = 20_597;
                if ((u_var2 as i32) == 0i32) {
                    u_var6 = (u_var7 & 0x1fu32);
                    u_var8 = ((0x3000000i64).wrapping_shr(((u_var6 as i8) as i32) as u32) as u32);
                    u_var9 = (((0xff000000i64).wrapping_shr(((u_var6 as i8) as i32) as u32)
                        as u32)
                        & 1u32);
                    34
                } else {
                    if ((u_var2 as i32) == 1i32) {
                        26
                    } else {
                        slots[0x1a8 / 8] = 21_019;
                        147
                    }
                }
            }
            // LAB_06caf12b
            147 => {
                slots[0x1b0 / 8] = 21_001;
                slots[0x1b8 / 8] = 21_007;
                if ((u_var2 as i32) == 1i32) {
                    u_var6 = (u_var7 & 0x1fu32);
                    if (((0x9f8fc00u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        pc_var11 = 20_163;
                        if (((0x3efu64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64)
                            == 0u64)
                        {
                            pc_var11 = 20_164;
                            148
                        } else {
                            148
                        }
                    } else {
                        slots[0x1c0 / 8] = 20_161;
                        149
                    }
                } else {
                    slots[0x1c0 / 8] = 20_164;
                    if ((u_var2 as i32) == 0i32) {
                        u_var6 = (u_var7 & 0x1fu32);
                        40
                    } else {
                        slots[0x1c8 / 8] = 20_160;
                        if (((u_var2 as i32) == 1i32)
                            && (((0x3efu64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                                != 0u64))
                        {
                            150
                        } else {
                            slots[0x1d0 / 8] = 21_143;
                            152
                        }
                    }
                }
            }
            148 => {
                slots[0x1c0 / 8] = pc_var11;
                149
            }
            149 => {
                if (((0x3efu64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    slots[0x1c8 / 8] = 20_159;
                    150
                } else {
                    slots[0x1c8 / 8] = 20_160;
                    151
                }
            }
            // LAB_06caf291
            150 => {
                slots[0x1d0 / 8] = 21_142;
                152
            }
            // LAB_06cb089a
            151 => {
                slots[0x1d0 / 8] = 21_143;
                if ((u_var2 as i32) == 0i32) {
                    45
                } else {
                    152
                }
            }
            // LAB_06caf17f
            152 => {
                slots[0x1d8 / 8] = 19_814;
                if ((u_var2 as i32) != 1i32) {
                    slots[0x1e0 / 8] = 21_386;
                    slots[0x1e8 / 8] = 21_132;
                    slots[0x1f0 / 8] = 20_468;
                    153
                } else {
                    b_var5 = (((b_var3 as i32) & 0x1fi32) as u8);
                    pc_var11 = 21_386;
                    if (((0x3efu64).wrapping_shr((b_var5 as i32) as u32) & 1u64) != 0u64) {
                        pc_var11 = 21_388;
                        155
                    } else {
                        155
                    }
                }
            }
            // LAB_06caea93
            153 => {
                slots[0x1f8 / 8] = 20_471;
                if ((u_var2 as i32) != 0i32) {
                    if ((u_var2 as i32) == 1i32) {
                        158
                    } else {
                        if ((u_var2 as i32) != 2i32) {
                            slots[0x200 / 8] = 20_084;
                            if ((u_var2 as i32) != 1i32) {
                                161
                            } else {
                                u_var6 = ((0xe0000000i64)
                                    .wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32)
                                    as u32);
                                160
                            }
                        } else {
                            pc_var11 = 20_083;
                            b_var12 = (((0xfe6u64)
                                .wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32)
                                & 1u64)
                                == 0u64);
                            if b_var12 {
                                pc_var11 = 20_084;
                                154
                            } else {
                                154
                            }
                        }
                    }
                } else {
                    if (((0x3000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        51
                    } else {
                        58
                    }
                }
            }
            154 => {
                slots[0x200 / 8] = pc_var11;
                if b_var12 {
                    161
                } else {
                    slots[0x208 / 8] = 21_139;
                    163
                }
            }
            155 => {
                slots[0x1e0 / 8] = pc_var11;
                pc_var11 = 21_132;
                if (((7u64).wrapping_shr((b_var5 as i32) as u32) & 1u64) != 0u64) {
                    pc_var11 = 21_131;
                    156
                } else {
                    156
                }
            }
            156 => {
                slots[0x1e8 / 8] = pc_var11;
                b_var12 = (((15u64).wrapping_shr((b_var5 as i32) as u32) & 1u64) == 0u64);
                pc_var11 = 20_467;
                if b_var12 {
                    pc_var11 = 20_468;
                    157
                } else {
                    157
                }
            }
            157 => {
                slots[0x1f0 / 8] = pc_var11;
                if b_var12 {
                    153
                } else {
                    slots[0x1f8 / 8] = 20_470;
                    158
                }
            }
            // LAB_06caf216
            158 => {
                pc_var11 = 20_083;
                u_var10 = ((0xe0000000i64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) as u64);
                u_var6 = (u_var10 as u32);
                if ((u_var10 & 1u64) == 0u64) {
                    pc_var11 = 20_084;
                    159
                } else {
                    159
                }
            }
            159 => {
                slots[0x200 / 8] = pc_var11;
                160
            }
            // LAB_06caf23a
            160 => {
                if ((u_var6 & 1u32) == 0u32) {
                    161
                } else {
                    slots[0x208 / 8] = 21_139;
                    162
                }
            }
            // LAB_06caeaea
            161 => {
                slots[0x208 / 8] = 21_141;
                if ((u_var2 as i32) == 0i32) {
                    52
                } else {
                    if ((u_var2 as i32) != 1i32) {
                        163
                    } else {
                        162
                    }
                }
            }
            162 => {
                pc_var11 = 21_135;
                if (((15u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    163
                } else {
                    164
                }
            }
            // LAB_06caeb08
            163 => {
                pc_var11 = 21_136;
                164
            }
            164 => {
                slots[0x210 / 8] = pc_var11;
                slots[0x218 / 8] = 21_074;
                slots[0x220 / 8] = 21_105;
                if ((u_var2 as i32) != 1i32) {
                    slots[0x228 / 8] = 20_790;
                    if ((u_var2 as i32) == 2i32) {
                        u_var10 = ((0xfe6i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                        166
                    } else {
                        slots[0x230 / 8] = 21_171;
                        if ((u_var2 as i32) != 0i32) {
                            167
                        } else {
                            65
                        }
                    }
                } else {
                    pc_var11 = 20_790;
                    if (((7u64).wrapping_shr((((u_var7 & 0x1fu32) as i8) as i32) as u32) & 1u64)
                        != 0u64)
                    {
                        pc_var11 = 20_791;
                        165
                    } else {
                        165
                    }
                }
            }
            165 => {
                slots[0x228 / 8] = pc_var11;
                u_var10 = ((0xe0000000i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                166
            }
            // joined_r0x06caece3
            166 => {
                if ((u_var10 & 1u64) == 0u64) {
                    slots[0x230 / 8] = 21_171;
                    167
                } else {
                    slots[0x230 / 8] = 21_169;
                    167
                }
            }
            // LAB_06caeb79
            167 => {
                slots[0x238 / 8] = 20_809;
                if ((u_var2 as i32) != 1i32) {
                    slots[0x240 / 8] = 20_818;
                    slots[0x248 / 8] = 20_824;
                    if ((u_var2 as i32) != 0i32) {
                        slots[0x250 / 8] = 20_815;
                        slots[0x258 / 8] = 20_812;
                        slots[0x260 / 8] = 20_849;
                        slots[0x268 / 8] = 20_847;
                        slots[0x270 / 8] = 20_826;
                        slots[0x278 / 8] = 20_540;
                        slots[0x280 / 8] = 20_822;
                        slots[0x288 / 8] = 20_820;
                        slots[0x290 / 8] = 20_535;
                        slots[0x298 / 8] = 20_669;
                        slots[0x2a0 / 8] = 20_829;
                        slots[0x2a8 / 8] = 21_031;
                        slots[0x2b0 / 8] = 20_520;
                        183
                    } else {
                        70
                    }
                } else {
                    u_var6 = (u_var7 & 0x1fu32);
                    b_var12 =
                        (((7u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) != 0u64);
                    pc_var11 = 20_819;
                    if !(b_var12) {
                        pc_var11 = 20_818;
                        168
                    } else {
                        168
                    }
                }
            }
            168 => {
                slots[0x240 / 8] = pc_var11;
                if b_var12 {
                    slots[0x248 / 8] = 20_825;
                    slots[0x250 / 8] = 20_817;
                    slots[0x258 / 8] = 20_814;
                    if (((15u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                        169
                    } else {
                        175
                    }
                } else {
                    slots[0x248 / 8] = 20_824;
                    slots[0x250 / 8] = 20_815;
                    slots[0x258 / 8] = 20_812;
                    if (((15u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        175
                    } else {
                        169
                    }
                }
            }
            // LAB_06caebed
            169 => {
                slots[0x260 / 8] = 20_848;
                170
            }
            // LAB_06caebf8
            170 => {
                slots[0x268 / 8] = 20_846;
                if (((7u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    176
                } else {
                    171
                }
            }
            // LAB_06cb0739
            171 => {
                slots[0x270 / 8] = 20_826;
                if (((7u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    177
                } else {
                    slots[0x278 / 8] = 20_540;
                    slots[0x280 / 8] = 20_822;
                    slots[0x288 / 8] = 20_820;
                    slots[0x290 / 8] = 20_535;
                    if (((0x3efu64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        178
                    } else {
                        172
                    }
                }
            }
            // LAB_06cb0793
            172 => {
                slots[0x298 / 8] = 20_669;
                if (((7u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    179
                } else {
                    173
                }
            }
            // LAB_06cb07b2
            173 => {
                slots[0x2a0 / 8] = 20_829;
                if (((0x3efu64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    180
                } else {
                    174
                }
            }
            // LAB_06cb07d1
            174 => {
                slots[0x2a8 / 8] = 21_031;
                181
            }
            // LAB_06cb0700
            175 => {
                slots[0x260 / 8] = 20_849;
                if (((15u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    170
                } else {
                    slots[0x268 / 8] = 20_847;
                    if (((7u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        171
                    } else {
                        176
                    }
                }
            }
            // LAB_06caec12
            176 => {
                slots[0x270 / 8] = 20_827;
                177
            }
            // LAB_06caec1d
            177 => {
                slots[0x278 / 8] = 20_539;
                slots[0x280 / 8] = 20_823;
                slots[0x288 / 8] = 20_821;
                slots[0x290 / 8] = 20_536;
                if (((0x3efu64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    172
                } else {
                    178
                }
            }
            // LAB_06caec58
            178 => {
                slots[0x298 / 8] = 20_670;
                if (((7u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    173
                } else {
                    179
                }
            }
            // LAB_06caec72
            179 => {
                slots[0x2a0 / 8] = 20_830;
                if (((0x3efu64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    174
                } else {
                    180
                }
            }
            // LAB_06caec8c
            180 => {
                slots[0x2a8 / 8] = 21_030;
                181
            }
            181 => {
                pc_var11 = 20_519;
                if (((7u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) & 1u64) == 0u64) {
                    pc_var11 = 20_520;
                    182
                } else {
                    182
                }
            }
            182 => {
                slots[0x2b0 / 8] = pc_var11;
                183
            }
            // LAB_06cafeae
            183 => {
                slots[0x2b8 / 8] = 20_532;
                if ((u_var2 as i32) != 1i32) {
                    if ((u_var2 as i32) == 0i32) {
                        72
                    } else {
                        slots[0x2c0 / 8] = 20_179;
                        if ((u_var2 as i32) == 2i32) {
                            if (((2u32).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u32) != 0u32) {
                                187
                            } else {
                                78
                            }
                        } else {
                            if ((u_var2 as i32) == 1i32) {
                                186
                            } else {
                                78
                            }
                        }
                    }
                } else {
                    u_var6 = (u_var7 & 0x1fu32);
                    if (u_var6 == 3u32) {
                        slots[0x2c0 / 8] = 20_178;
                        185
                    } else {
                        pc_var11 = 20_179;
                        if (((7u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) != 0u64) {
                            pc_var11 = 20_177;
                            184
                        } else {
                            184
                        }
                    }
                }
            }
            184 => {
                slots[0x2c0 / 8] = pc_var11;
                185
            }
            185 => {
                if (u_var6 != 0x1cu32) {
                    if (u_var6 != 0x1du32) {
                        186
                    } else {
                        187
                    }
                } else {
                    slots[0x2c8 / 8] = 20_171;
                    188
                }
            }
            // LAB_06caffc9
            186 => {
                if (((7u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    74
                } else {
                    if (((0x9f8ffe8u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        78
                    } else {
                        slots[0x2c8 / 8] = 20_174;
                        75
                    }
                }
            }
            // LAB_06cb092d
            187 => {
                slots[0x2c8 / 8] = 20_169;
                79
            }
            // LAB_06caff20
            188 => {
                slots[0x2d0 / 8] = 20_725;
                189
            }
            // joined_r0x06caff31
            189 => {
                if ((u_var2 as i32) == 0i32) {
                    if (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        slots[0x2d8 / 8] = 20_175;
                        slots[0x2e0 / 8] = 20_571;
                        slots[0x2e8 / 8] = 20_480;
                        197
                    } else {
                        slots[0x2d8 / 8] = 20_176;
                        slots[0x2e0 / 8] = 20_572;
                        slots[0x2e8 / 8] = 20_481;
                        198
                    }
                } else {
                    if ((u_var2 as i32) != 1i32) {
                        slots[0x2d8 / 8] = 20_175;
                        82
                    } else {
                        if (((7u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                            76
                        } else {
                            190
                        }
                    }
                }
            }
            // LAB_06cb0397
            190 => {
                slots[0x2d8 / 8] = 20_175;
                if (((7u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    77
                } else {
                    slots[0x2e0 / 8] = 20_571;
                    191
                }
            }
            // LAB_06caff6b
            191 => {
                if (((0x79f8ffefu64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    83
                } else {
                    slots[0x2e8 / 8] = 20_481;
                    if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        84
                    } else {
                        192
                    }
                }
            }
            // LAB_06caff94
            192 => {
                if (((15u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    85
                } else {
                    slots[0x2f0 / 8] = 20_479;
                    193
                }
            }
            // LAB_06caf694
            193 => {
                if (((7u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x2f8 / 8] = 20_852;
                    194
                } else {
                    slots[0x2f8 / 8] = 20_853;
                    slots[0x300 / 8] = 21_103;
                    195
                }
            }
            // LAB_06cafa9f
            194 => {
                slots[0x300 / 8] = 21_104;
                if ((u_var2 as i32) == 0i32) {
                    200
                } else {
                    if ((u_var2 as i32) != 1i32) {
                        87
                    } else {
                        195
                    }
                }
            }
            195 => {
                if (((0x3efu64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    if (((0x70000400u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        88
                    } else {
                        201
                    }
                } else {
                    196
                }
            }
            // LAB_06cafa80
            196 => {
                slots[0x308 / 8] = 21_034;
                202
            }
            // LAB_06cafdb1
            197 => {
                if (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    85
                } else {
                    198
                }
            }
            198 => {
                slots[0x2f0 / 8] = 20_479;
                pc_var11 = 20_853;
                199
            }
            // LAB_06caef92
            199 => {
                slots[0x2f8 / 8] = pc_var11;
                if (((0x3f000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    if (((0xc0000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        194
                    } else {
                        slots[0x300 / 8] = 21_103;
                        200
                    }
                } else {
                    slots[0x300 / 8] = 21_102;
                    200
                }
            }
            // LAB_06caefb3
            200 => {
                if (((0xfd000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    196
                } else {
                    if ((u_var7 & 0x1fu32) == 0x19u32) {
                        88
                    } else {
                        201
                    }
                }
            }
            // LAB_06caefcb
            201 => {
                slots[0x308 / 8] = 21_033;
                202
            }
            202 => {
                if ((u_var2 as i32) != 0i32) {
                    89
                } else {
                    203
                }
            }
            // LAB_06caf6eb
            203 => {
                b_var5 = ((u_var7 & 0x1fu32) as u8);
                if (((0x1f000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    b_var12 =
                        (((0xe0000000u64).wrapping_shr((b_var5 as i32) as u32) & 1u64) != 0u64);
                    pc_var11 = 21_077;
                    if !(b_var12) {
                        pc_var11 = 21_078;
                        204
                    } else {
                        204
                    }
                } else {
                    slots[0x310 / 8] = 21_076;
                    slots[0x318 / 8] = 20_321;
                    slots[0x320 / 8] = 20_993;
                    u_var6 = ((0xff000000u64).wrapping_shr((b_var5 as i32) as u32) as u32);
                    if (((0xff000000u64).wrapping_shr((b_var5 as i32) as u32) & 1u64) == 0u64) {
                        206
                    } else {
                        207
                    }
                }
            }
            204 => {
                slots[0x310 / 8] = pc_var11;
                if b_var12 {
                    slots[0x318 / 8] = 20_322;
                    pc_var11 = 20_994;
                    205
                } else {
                    slots[0x318 / 8] = 20_323;
                    pc_var11 = 20_995;
                    205
                }
            }
            205 => {
                slots[0x320 / 8] = pc_var11;
                u_var6 = ((0xff000000u64).wrapping_shr((b_var5 as i32) as u32) as u32);
                if (((0xff000000u64).wrapping_shr((b_var5 as i32) as u32) & 1u64) != 0u64) {
                    207
                } else {
                    206
                }
            }
            // LAB_06cafb24
            206 => {
                slots[0x328 / 8] = 20_522;
                slots[0x330 / 8] = 19_939;
                91
            }
            // LAB_06caf731
            207 => {
                slots[0x328 / 8] = 20_523;
                slots[0x330 / 8] = 19_938;
                208
            }
            // LAB_06caf747
            208 => {
                pc_var11 = 20_069;
                if (((0x1f000000u64).wrapping_shr((b_var5 as i32) as u32) & 1u64) != 0u64) {
                    pc_var11 = 20_068;
                    209
                } else {
                    209
                }
            }
            209 => {
                slots[0x338 / 8] = pc_var11;
                pc_var11 = 20_606;
                if ((u_var6 & 1u32) == 0u32) {
                    94
                } else {
                    210
                }
            }
            // LAB_06caf780
            210 => {
                slots[0x340 / 8] = pc_var11;
                if ((u_var2 as i32) == 2i32) {
                    if (((0x3e0u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        slots[0x348 / 8] = 20_602;
                        slots[0x350 / 8] = 20_428;
                        221
                    } else {
                        slots[0x348 / 8] = 20_605;
                        222
                    }
                } else {
                    if ((u_var2 as i32) == 1i32) {
                        u_var6 = ((7i64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) as u32);
                        96
                    } else {
                        if ((u_var2 as i32) == 0i32) {
                            u_var6 = (u_var7 & 0x1fu32);
                            s_var4 = (u_var6 as i8);
                            if (((0xfd000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                                slots[0x348 / 8] = 20_605;
                                213
                            } else {
                                slots[0x348 / 8] = 20_603;
                                if (((0x1f000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64)
                                {
                                    214
                                } else {
                                    211
                                }
                            }
                        } else {
                            212
                        }
                    }
                }
            }
            // LAB_06cafbc0
            211 => {
                slots[0x350 / 8] = 20_426;
                223
            }
            // LAB_06cafb98
            212 => {
                slots[0x348 / 8] = 20_605;
                if ((u_var2 as i32) != 0i32) {
                    if ((u_var2 as i32) == 1i32) {
                        97
                    } else {
                        222
                    }
                } else {
                    213
                }
            }
            // LAB_06cafbac
            213 => {
                s_var4 = ((u_var7 & 0x1fu32) as i8);
                if (((0x1f000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    211
                } else {
                    214
                }
            }
            // LAB_06caf7d2
            214 => {
                pc_var11 = 20_428;
                if (((0xe0000000u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) & 1u64)
                    != 0u64)
                {
                    pc_var11 = 20_427;
                    215
                } else {
                    215
                }
            }
            215 => {
                slots[0x350 / 8] = pc_var11;
                216
            }
            // LAB_06caf7f6
            216 => {
                pc_var11 = 20_466;
                if (((0xe0000000u64).wrapping_shr((((u_var7 & 0x1fu32) as i8) as i32) as u32)
                    & 1u64)
                    != 0u64)
                {
                    pc_var11 = 20_465;
                    217
                } else {
                    217
                }
            }
            217 => {
                slots[0x358 / 8] = pc_var11;
                if (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x360 / 8] = 20_525;
                    225
                } else {
                    slots[0x360 / 8] = 20_524;
                    218
                }
            }
            // LAB_06caf834
            218 => {
                if (((0xe0000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    107
                } else {
                    slots[0x368 / 8] = 20_066;
                    219
                }
            }
            // LAB_06cb011b
            219 => {
                if (((0x1f000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    if (((0xe0000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        slots[0x370 / 8] = 20_555;
                        104
                    } else {
                        slots[0x370 / 8] = 20_557;
                        220
                    }
                } else {
                    slots[0x370 / 8] = 20_554;
                    slots[0x378 / 8] = 20_720;
                    226
                }
            }
            // LAB_06cb069b
            220 => {
                slots[0x378 / 8] = 20_722;
                109
            }
            // LAB_06cafb7a
            221 => {
                slots[0x358 / 8] = 20_466;
                slots[0x360 / 8] = 20_525;
                107
            }
            // LAB_06cb11a4
            222 => {
                slots[0x350 / 8] = 20_428;
                if ((u_var2 as i32) != 0i32) {
                    221
                } else {
                    s_var4 = ((u_var7 & 0x1fu32) as i8);
                    if (((0x1f000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        216
                    } else {
                        223
                    }
                }
            }
            // LAB_06cafbcb
            223 => {
                slots[0x358 / 8] = 20_464;
                pc_var11 = 20_525;
                if (((0xff000000u64).wrapping_shr((s_var4 as i32) as u32) & 1u64) != 0u64) {
                    pc_var11 = 20_524;
                    224
                } else {
                    224
                }
            }
            224 => {
                slots[0x360 / 8] = pc_var11;
                225
            }
            // LAB_06cafbfa
            225 => {
                if (((0x1f000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    218
                } else {
                    slots[0x368 / 8] = 20_065;
                    slots[0x370 / 8] = 20_554;
                    slots[0x378 / 8] = 20_720;
                    226
                }
            }
            // LAB_06cafc2f
            226 => {
                pc_var11 = 20_717;
                if (((0xff000000u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) & 1u64)
                    == 0u64)
                {
                    pc_var11 = 20_719;
                    227
                } else {
                    227
                }
            }
            227 => {
                slots[0x380 / 8] = pc_var11;
                pc_var11 = 20_989;
                if (((0x3000000u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) & 1u64)
                    == 0u64)
                {
                    pc_var11 = 20_988;
                    228
                } else {
                    228
                }
            }
            228 => {
                slots[0x388 / 8] = pc_var11;
                229
            }
            // LAB_06cafc7c
            229 => {
                if (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    231
                } else {
                    230
                }
            }
            // LAB_06cb0983
            230 => {
                slots[0x390 / 8] = 20_435;
                232
            }
            // LAB_06cafc90
            231 => {
                slots[0x390 / 8] = 20_429;
                232
            }
            // LAB_06cafc9b
            232 => {
                if ((u_var2 as i32) == 0i32) {
                    if (((0x3000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        if (((0xfc000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                            == 0u64)
                        {
                            slots[0x398 / 8] = 20_472;
                            233
                        } else {
                            slots[0x398 / 8] = 20_474;
                            slots[0x3a0 / 8] = 20_516;
                            234
                        }
                    } else {
                        slots[0x398 / 8] = 20_473;
                        slots[0x3a0 / 8] = 20_516;
                        234
                    }
                } else {
                    if ((u_var2 as i32) == 1i32) {
                        u_var6 = (((0x3e8i64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32)
                            as u32)
                            & 1u32);
                        251
                    } else {
                        slots[0x398 / 8] = 20_472;
                        if ((u_var2 as i32) != 2i32) {
                            233
                        } else {
                            254
                        }
                    }
                }
            }
            // LAB_06cb0b8a
            233 => {
                slots[0x3a0 / 8] = 20_516;
                if ((u_var2 as i32) != 0i32) {
                    256
                } else {
                    234
                }
            }
            234 => {
                if (((0x3000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    235
                } else {
                    slots[0x3a8 / 8] = 20_461;
                    if (((0xfc000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        236
                    } else {
                        237
                    }
                }
            }
            // LAB_06cb0b53
            235 => {
                if (((0xfc000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x3a8 / 8] = 20_460;
                    236
                } else {
                    slots[0x3a8 / 8] = 20_462;
                    237
                }
            }
            // LAB_06cb0bdb
            236 => {
                slots[0x3b0 / 8] = 20_490;
                238
            }
            237 => {
                slots[0x3b0 / 8] = 20_491;
                238
            }
            // LAB_06cafd07
            238 => {
                if (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    242
                } else {
                    slots[0x3b8 / 8] = 20_091;
                    slots[0x3c0 / 8] = 20_079;
                    slots[0x3c8 / 8] = 20_851;
                    239
                }
            }
            // LAB_06cafd37
            239 => {
                slots[0x3d0 / 8] = 20_577;
                240
            }
            // LAB_06cafd42
            240 => {
                slots[0x3d8 / 8] = 20_496;
                slots[0x3e0 / 8] = 19_876;
                slots[0x3e8 / 8] = 19_771;
                241
            }
            // LAB_06cafd63
            241 => {
                slots[0x3f0 / 8] = 21_010;
                slots[0x3f8 / 8] = 21_027;
                slots[0x400 / 8] = 20_855;
                246
            }
            // LAB_06cb0a38
            242 => {
                slots[0x3b8 / 8] = 20_089;
                if ((u_var2 as i32) == 1i32) {
                    258
                } else {
                    if ((u_var2 as i32) != 0i32) {
                        259
                    } else {
                        u_var10 = ((0xff000000i64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32)
                            as u64);
                        if ((u_var10 & 1u64) == 0u64) {
                            slots[0x3c0 / 8] = 20_078;
                            pc_var11 = 20_850;
                            243
                        } else {
                            slots[0x3c0 / 8] = 20_079;
                            pc_var11 = 20_851;
                            243
                        }
                    }
                }
            }
            243 => {
                slots[0x3c8 / 8] = pc_var11;
                244
            }
            // joined_r0x06cb0a88
            244 => {
                if ((u_var10 & 1u64) != 0u64) {
                    239
                } else {
                    slots[0x3d0 / 8] = 20_576;
                    if (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        240
                    } else {
                        slots[0x3d8 / 8] = 20_495;
                        slots[0x3e0 / 8] = 19_878;
                        slots[0x3e8 / 8] = 19_772;
                        slots[0x3f0 / 8] = 21_009;
                        245
                    }
                }
            }
            // LAB_06cb0ad9
            245 => {
                if (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x3f8 / 8] = 21_026;
                    slots[0x400 / 8] = 20_855;
                    246
                } else {
                    slots[0x3f8 / 8] = 21_027;
                    slots[0x400 / 8] = 20_855;
                    246
                }
            }
            // LAB_06caf9ce
            246 => {
                u_var6 = (u_var7 & 0x1fu32);
                b_var12 =
                    (((0xff000000u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) == 0u64);
                pc_var11 = 20_546;
                if b_var12 {
                    pc_var11 = 20_547;
                    247
                } else {
                    247
                }
            }
            247 => {
                slots[0x408 / 8] = pc_var11;
                if b_var12 {
                    slots[0x410 / 8] = 21_115;
                    248
                } else {
                    slots[0x410 / 8] = 21_116;
                    248
                }
            }
            248 => {
                if (((0x1f000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    if (((0xe0000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        slots[0x418 / 8] = 20_506;
                        249
                    } else {
                        slots[0x418 / 8] = 20_508;
                        249
                    }
                } else {
                    slots[0x418 / 8] = 20_507;
                    249
                }
            }
            249 => {
                if (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    slots[0x420 / 8] = 20_483;
                    264
                } else {
                    250
                }
            }
            // LAB_06cb09ee
            250 => {
                slots[0x420 / 8] = 20_482;
                265
            }
            // LAB_06cb019e
            251 => {
                if (u_var6 != 0u32) {
                    113
                } else {
                    252
                }
            }
            // LAB_06cb01a7
            252 => {
                pc_var11 = 20_472;
                if (((7u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) & 1u64) != 0u64) {
                    pc_var11 = 20_474;
                    253
                } else {
                    253
                }
            }
            253 => {
                slots[0x398 / 8] = pc_var11;
                114
            }
            // LAB_06caf8f3
            254 => {
                if (((0xc00u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    255
                } else {
                    slots[0x3a0 / 8] = 20_515;
                    257
                }
            }
            // LAB_06cb0b30
            255 => {
                slots[0x3a0 / 8] = 20_516;
                256
            }
            // LAB_06cb0b3b
            256 => {
                if ((u_var2 as i32) == 1i32) {
                    115
                } else {
                    if ((u_var2 as i32) == 0i32) {
                        235
                    } else {
                        257
                    }
                }
            }
            257 => {
                slots[0x3a8 / 8] = 20_460;
                slots[0x3b0 / 8] = 20_490;
                if ((u_var2 as i32) == 0i32) {
                    238
                } else {
                    slots[0x3b8 / 8] = 20_089;
                    if ((u_var2 as i32) == 1i32) {
                        258
                    } else {
                        259
                    }
                }
            }
            // LAB_06cb11f0
            258 => {
                b_var5 = ((u_var7 & 0x1fu32) as u8);
                if (((0x3e8u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    119
                } else {
                    121
                }
            }
            // LAB_06caf946
            259 => {
                slots[0x3c0 / 8] = 20_078;
                slots[0x3c8 / 8] = 20_850;
                if ((u_var2 as i32) == 0i32) {
                    u_var10 = ((0xff000000i64).wrapping_shr((u_var7 & 0x1fu32) as u32) as u64);
                    244
                } else {
                    slots[0x3d0 / 8] = 20_576;
                    slots[0x3d8 / 8] = 20_495;
                    slots[0x3e0 / 8] = 19_878;
                    if ((u_var2 as i32) == 1i32) {
                        126
                    } else {
                        slots[0x3e8 / 8] = 19_772;
                        if ((u_var2 as i32) == 0i32) {
                            if (((0xff000000u64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64)
                                != 0u64)
                            {
                                241
                            } else {
                                130
                            }
                        } else {
                            slots[0x3f0 / 8] = 21_009;
                            260
                        }
                    }
                }
            }
            // LAB_06caf9af
            260 => {
                slots[0x3f8 / 8] = 21_026;
                slots[0x400 / 8] = 20_855;
                if ((u_var2 as i32) == 0i32) {
                    246
                } else {
                    slots[0x408 / 8] = 20_547;
                    slots[0x410 / 8] = 21_115;
                    slots[0x418 / 8] = 20_506;
                    if ((u_var2 as i32) != 1i32) {
                        250
                    } else {
                        261
                    }
                }
            }
            // LAB_06cb10c0
            261 => {
                u_var6 = ((7i64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) as u32);
                262
            }
            // LAB_06cb0cdb
            262 => {
                pc_var11 = 20_482;
                if ((u_var6 & 1u32) != 0u32) {
                    pc_var11 = 20_483;
                    263
                } else {
                    263
                }
            }
            263 => {
                slots[0x420 / 8] = pc_var11;
                if (((0x3efu64).wrapping_shr((u_var7 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    264
                } else {
                    265
                }
            }
            // LAB_06cafa3b
            264 => {
                slots[0x428 / 8] = 20_845;
                return;
            }
            // LAB_06cb09f9
            265 => {
                slots[0x428 / 8] = 20_844;
                return;
            }
            _ => unreachable!(),
        };
    }
}

pub(crate) fn _nv005866rm(slots: &mut Slots, input: Input) {
    let mut b_var3: u8 = 0;
    let mut b_var11: bool = false;
    let mut pc_var8: u32 = 0;
    let mut pc_var10: u32 = 0;
    let mut s_var4: i8 = 0;
    let mut u_var1: u16 = 0;
    let mut u_var2: u16 = 0;
    let mut u_var5: u32 = 0;
    let mut u_var6: u32 = 0;
    let mut u_var7: u64 = 0;
    let mut u_var9: u64 = 0;
    let mut block = 0;
    loop {
        block = match block {
            0 => {
                u_var1 = input.chip;
                u_var2 = ((u_var1 as i32).wrapping_shr((5i32) as u32) as u16);
                u_var5 = (u_var1 as u32);
                b_var3 = (u_var1 as u8);
                if ((u_var2 as i32) != 0i32) {
                    if (((u_var2 as i32) == 1i32)
                        && (((0x3efu64).wrapping_shr(((u_var1 as i32) & 0x1fi32) as u32) & 1u64)
                            != 0u64))
                    {
                        slots[0x430 / 8] = 20_840;
                        1
                    } else {
                        slots[0x430 / 8] = 20_837;
                        1
                    }
                } else {
                    u_var7 =
                        ((0xff000000i64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) as u64);
                    u_var6 = ((u_var7 as u32) & 1u32);
                    pc_var8 = 20_840;
                    if ((u_var7 & 1u64) == 0u64) {
                        pc_var8 = 20_837;
                        71
                    } else {
                        71
                    }
                }
            }
            1 => {
                slots[0x438 / 8] = 20_831;
                pc_var8 = 21_129;
                slots[0x440 / 8] = 20_833;
                if (((u_var2 as i32) == 1i32) && {
                    pc_var8 = 21_128;
                    (((0x3efu64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) & 1u64) == 0u64)
                }) {
                    pc_var8 = 21_129;
                    2
                } else {
                    2
                }
            }
            2 => {
                slots[0x448 / 8] = pc_var8;
                slots[0x450 / 8] = 20_486;
                slots[0x458 / 8] = 20_372;
                if ((u_var2 as i32) != 1i32) {
                    78
                } else {
                    u_var6 = (u_var5 & 0x1fu32);
                    if (((0x3efu64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        slots[0x460 / 8] = 20_842;
                        slots[0x468 / 8] = 21_379;
                        3
                    } else {
                        slots[0x460 / 8] = 20_843;
                        slots[0x468 / 8] = 21_380;
                        3
                    }
                }
            }
            3 => {
                if (((0x3e0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    if (((15u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                        slots[0x470 / 8] = 20_801;
                        6
                    } else {
                        4
                    }
                } else {
                    slots[0x470 / 8] = 20_802;
                    6
                }
            }
            // LAB_06cacabf
            4 => {
                slots[0x470 / 8] = 20_800;
                if ((u_var2 as i32) != 0i32) {
                    if ((u_var2 as i32) != 1i32) {
                        slots[0x478 / 8] = 20_573;
                        79
                    } else {
                        6
                    }
                } else {
                    b_var11 = (((0xff000000u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32)
                        & 1u64)
                        == 0u64);
                    pc_var8 = 20_574;
                    if b_var11 {
                        pc_var8 = 20_573;
                        5
                    } else {
                        5
                    }
                }
            }
            5 => {
                slots[0x478 / 8] = pc_var8;
                if b_var11 {
                    10
                } else {
                    76
                }
            }
            // LAB_06cac635
            6 => {
                u_var6 = (u_var5 & 0x1fu32);
                pc_var8 = 20_573;
                if (((0x3efu64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) != 0u64) {
                    pc_var8 = 20_574;
                    7
                } else {
                    7
                }
            }
            7 => {
                slots[0x478 / 8] = pc_var8;
                if (u_var6 == 3u32) {
                    slots[0x480 / 8] = 20_563;
                    8
                } else {
                    if (((7u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                        slots[0x480 / 8] = 20_562;
                        if (((0x3e8u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            pc_var8 = 20_559;
                            9
                        } else {
                            8
                        }
                    } else {
                        10
                    }
                }
            }
            // LAB_06cac67c
            8 => {
                slots[0x488 / 8] = 20_560;
                81
            }
            // LAB_06cae010
            9 => {
                slots[0x488 / 8] = pc_var8;
                81
            }
            // LAB_06cacb02
            10 => {
                slots[0x480 / 8] = 20_561;
                if ((u_var2 as i32) == 1i32) {
                    if (((0x3e8u64).wrapping_shr((u_var5 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        pc_var8 = 20_558;
                        if (((7u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) & 1u64)
                            != 0u64)
                        {
                            pc_var8 = 20_559;
                            9
                        } else {
                            9
                        }
                    } else {
                        8
                    }
                } else {
                    if ((u_var2 as i32) != 0i32) {
                        80
                    } else {
                        pc_var8 = 20_558;
                        if (((0xff000000u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32)
                            & 1u64)
                            != 0u64)
                        {
                            pc_var8 = 20_559;
                            11
                        } else {
                            11
                        }
                    }
                }
            }
            // LAB_06cac71a
            11 => {
                u_var6 = (u_var5 & 0x1fu32);
                slots[0x488 / 8] = pc_var8;
                if (((0x1f000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x490 / 8] = 19_818;
                    slots[0x498 / 8] = 20_420;
                    if (((0xff000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        16
                    } else {
                        12
                    }
                } else {
                    slots[0x490 / 8] = 19_822;
                    slots[0x498 / 8] = 20_423;
                    if (((0xff000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                        12
                    } else {
                        16
                    }
                }
            }
            // LAB_06cacb95
            12 => {
                slots[0x4a0 / 8] = 20_505;
                slots[0x4a8 / 8] = 21_163;
                13
            }
            // LAB_06cacbab
            13 => {
                slots[0x4b0 / 8] = 20_565;
                slots[0x4b8 / 8] = 19_853;
                slots[0x4c0 / 8] = 21_024;
                slots[0x4c8 / 8] = 20_991;
                14
            }
            // LAB_06cacbd7
            14 => {
                slots[0x4d0 / 8] = 21_384;
                u_var6 = 1u32;
                pc_var8 = 20_786;
                15
            }
            // LAB_06cac7f4
            15 => {
                slots[0x4d8 / 8] = pc_var8;
                91
            }
            // LAB_06cac755
            16 => {
                slots[0x4a0 / 8] = 20_503;
                slots[0x4a8 / 8] = 21_162;
                17
            }
            // LAB_06cac76b
            17 => {
                if (((0xff000000u64).wrapping_shr((u_var5 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    13
                } else {
                    slots[0x4b0 / 8] = 20_564;
                    slots[0x4b8 / 8] = 19_854;
                    18
                }
            }
            // LAB_06cac795
            18 => {
                slots[0x4c0 / 8] = 21_023;
                if ((u_var2 as i32) != 1i32) {
                    if ((u_var2 as i32) != 0i32) {
                        90
                    } else {
                        pc_var8 = 20_991;
                        u_var7 = ((0xff000000i64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32)
                            as u64);
                        u_var6 = ((u_var7 as u32) & 1u32);
                        b_var11 = ((u_var7 & 1u64) != 0u64);
                        if !(b_var11) {
                            pc_var8 = 20_990;
                            19
                        } else {
                            19
                        }
                    }
                } else {
                    u_var7 = ((u_var5 & 0x1fu32) as u64);
                    if (((0x3e8u64).wrapping_shr((u_var7) as u32) & 1u64) == 0u64) {
                        86
                    } else {
                        20
                    }
                }
            }
            19 => {
                slots[0x4c8 / 8] = pc_var8;
                if b_var11 {
                    14
                } else {
                    slots[0x4d0 / 8] = 21_382;
                    pc_var8 = 20_787;
                    15
                }
            }
            // LAB_06cad7f2
            20 => {
                slots[0x4c8 / 8] = 20_992;
                slots[0x4d0 / 8] = 21_385;
                u_var6 = (u_var5 & 0x1fu32);
                if (((7u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    89
                } else {
                    21
                }
            }
            // LAB_06cac51f
            21 => {
                slots[0x4d8 / 8] = 20_787;
                slots[0x4e0 / 8] = 20_784;
                22
            }
            // joined_r0x06cad77f
            22 => {
                if (((15u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x4e8 / 8] = 20_788;
                    if (((15u64).wrapping_shr((u_var5 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        23
                    } else {
                        24
                    }
                } else {
                    slots[0x4e8 / 8] = 20_789;
                    23
                }
            }
            // LAB_06cac54f
            23 => {
                slots[0x4f0 / 8] = 21_161;
                25
            }
            // LAB_06cad1aa
            24 => {
                slots[0x4f0 / 8] = 21_160;
                25
            }
            25 => {
                slots[0x4f8 / 8] = 21_122;
                slots[0x500 / 8] = 20_488;
                slots[0x508 / 8] = 19_833;
                slots[0x510 / 8] = 19_831;
                slots[0x518 / 8] = 19_828;
                slots[0x520 / 8] = 19_823;
                slots[0x528 / 8] = 19_846;
                slots[0x530 / 8] = 19_842;
                slots[0x538 / 8] = 19_840;
                slots[0x540 / 8] = 19_837;
                slots[0x548 / 8] = 19_825;
                slots[0x550 / 8] = 21_011;
                slots[0x558 / 8] = 21_015;
                slots[0x560 / 8] = 21_377;
                slots[0x568 / 8] = 20_806;
                slots[0x570 / 8] = 20_455;
                slots[0x578 / 8] = 20_451;
                slots[0x580 / 8] = 20_517;
                slots[0x588 / 8] = 20_805;
                if (((u_var2 as i32) == 1i32)
                    && (((0x3eeu64).wrapping_shr((u_var5 & 0x1fu32) as u32) & 1u64) != 0u64))
                {
                    slots[0x590 / 8] = 21_119;
                    26
                } else {
                    slots[0x590 / 8] = 21_117;
                    26
                }
            }
            26 => {
                slots[0x598 / 8] = 21_014;
                slots[0x5a0 / 8] = 20_836;
                slots[0x5a8 / 8] = 20_795;
                slots[0x5b0 / 8] = 20_792;
                slots[0x5b8 / 8] = 20_568;
                slots[0x5c0 / 8] = 19_848;
                slots[0x5c8 / 8] = 21_100;
                slots[0x5d0 / 8] = 20_324;
                slots[0x5d8 / 8] = 20_998;
                slots[0x5e0 / 8] = 20_656;
                if ((u_var2 as i32) == 1i32) {
                    if (((0x3efu64).wrapping_shr((u_var5 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        slots[0x5e8 / 8] = 21_157;
                        pc_var8 = 21_112;
                        27
                    } else {
                        slots[0x5e8 / 8] = 21_159;
                        pc_var8 = 21_114;
                        27
                    }
                } else {
                    slots[0x5e8 / 8] = 21_157;
                    pc_var8 = 20_682;
                    slots[0x5f0 / 8] = 21_112;
                    28
                }
            }
            27 => {
                slots[0x5f0 / 8] = pc_var8;
                pc_var8 = 20_681;
                if (((7u64).wrapping_shr((((u_var5 & 0x1fu32) as i8) as i32) as u32) & 1u64)
                    == 0u64)
                {
                    pc_var8 = 20_682;
                    28
                } else {
                    28
                }
            }
            28 => {
                slots[0x5f8 / 8] = pc_var8;
                slots[0x600 / 8] = 20_679;
                if ((u_var2 as i32) != 1i32) {
                    slots[0x608 / 8] = 20_438;
                    if ((u_var2 as i32) == 0i32) {
                        134
                    } else {
                        slots[0x610 / 8] = 21_145;
                        136
                    }
                } else {
                    u_var6 = (u_var5 & 0x1fu32);
                    if (((0x3e8u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        pc_var8 = 20_442;
                        if (((7u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) == 0u64) {
                            pc_var8 = 20_438;
                            29
                        } else {
                            29
                        }
                    } else {
                        slots[0x608 / 8] = 20_444;
                        30
                    }
                }
            }
            29 => {
                slots[0x608 / 8] = pc_var8;
                30
            }
            30 => {
                if (u_var6 == 3u32) {
                    slots[0x610 / 8] = 21_147;
                    31
                } else {
                    slots[0x610 / 8] = 21_145;
                    if (((8u64).wrapping_shr((u_var5 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        31
                    } else {
                        slots[0x618 / 8] = 20_492;
                        32
                    }
                }
            }
            // LAB_06cad3bc
            31 => {
                slots[0x618 / 8] = 20_494;
                32
            }
            32 => {
                u_var6 = (u_var5 & 0x1fu32);
                if (u_var6 == 10u32) {
                    slots[0x620 / 8] = 20_780;
                    138
                } else {
                    if (((0xf800u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        if (((0x3e8u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                            slots[0x620 / 8] = 20_782;
                            138
                        } else {
                            137
                        }
                    } else {
                        slots[0x620 / 8] = 20_781;
                        if ((u_var5 & 0x1fu32) != 3u32) {
                            139
                        } else {
                            33
                        }
                    }
                }
            }
            // LAB_06cad3e9
            33 => {
                slots[0x628 / 8] = 20_986;
                34
            }
            // LAB_06cad3f4
            34 => {
                pc_var8 = 19_802;
                if (((0x3e8u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) & 1u64) != 0u64) {
                    pc_var8 = 19_803;
                    35
                } else {
                    35
                }
            }
            35 => {
                slots[0x630 / 8] = pc_var8;
                36
            }
            // LAB_06cad418
            36 => {
                u_var6 = (u_var5 & 0x1fu32);
                s_var4 = (u_var6 as i8);
                pc_var8 = 19_800;
                if (((0x3efu64).wrapping_shr((s_var4 as i32) as u32) & 1u64) != 0u64) {
                    pc_var8 = 19_801;
                    37
                } else {
                    37
                }
            }
            37 => {
                slots[0x638 / 8] = pc_var8;
                pc_var8 = 19_797;
                if (((0xe9f00000u64).wrapping_shr((s_var4 as i32) as u32) & 1u64) != 0u64) {
                    pc_var8 = 19_798;
                    38
                } else {
                    38
                }
            }
            38 => {
                slots[0x640 / 8] = pc_var8;
                if (u_var6 == 3u32) {
                    slots[0x648 / 8] = 19_783;
                    44
                } else {
                    if (u_var6 != 0x1cu32) {
                        if (((0x3e0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            if (((0x9f00000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                                if (((0x8fc00u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                                    pc_var8 = 19_782;
                                    if (((7u64).wrapping_shr((s_var4 as i32) as u32) & 1u64)
                                        == 0u64)
                                    {
                                        pc_var8 = 19_780;
                                        39
                                    } else {
                                        39
                                    }
                                } else {
                                    slots[0x648 / 8] = 19_779;
                                    44
                                }
                            } else {
                                slots[0x648 / 8] = 19_778;
                                44
                            }
                        } else {
                            slots[0x648 / 8] = 19_784;
                            44
                        }
                    } else {
                        slots[0x648 / 8] = 19_781;
                        40
                    }
                }
            }
            39 => {
                slots[0x648 / 8] = pc_var8;
                44
            }
            // LAB_06cadcec
            40 => {
                pc_var8 = 19_785;
                if (((7u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) & 1u64) != 0u64) {
                    pc_var8 = 19_787;
                    41
                } else {
                    41
                }
            }
            41 => {
                slots[0x650 / 8] = pc_var8;
                u_var6 = (u_var5 & 0x1fu32);
                if (((0x3e8u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    45
                } else {
                    pc_var10 = 19_791;
                    b_var11 =
                        (((7u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) == 0u64);
                    pc_var8 = 19_794;
                    if b_var11 {
                        pc_var10 = 19_789;
                        42
                    } else {
                        42
                    }
                }
            }
            42 => {
                slots[0x658 / 8] = pc_var10;
                if !(b_var11) {
                    pc_var8 = 19_795;
                    43
                } else {
                    43
                }
            }
            43 => {
                slots[0x660 / 8] = pc_var8;
                if (((6u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    46
                } else {
                    if (((0x9f00000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        if (((0x8fc00u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            120
                        } else {
                            slots[0x668 / 8] = 19_806;
                            47
                        }
                    } else {
                        slots[0x668 / 8] = 19_805;
                        47
                    }
                }
            }
            // LAB_06cad479
            44 => {
                if (((0x3e8u64).wrapping_shr((u_var5 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    40
                } else {
                    slots[0x650 / 8] = 19_788;
                    45
                }
            }
            // LAB_06cad494
            45 => {
                slots[0x658 / 8] = 19_792;
                slots[0x660 / 8] = 19_796;
                if (((6u64).wrapping_shr((u_var5 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    slots[0x668 / 8] = 19_809;
                    47
                } else {
                    46
                }
            }
            // LAB_06cae130
            46 => {
                slots[0x668 / 8] = 19_808;
                47
            }
            47 => {
                if ((u_var5 & 0x1fu32) == 0x1cu32) {
                    57
                } else {
                    48
                }
            }
            // LAB_06cad4cd
            48 => {
                u_var6 = (u_var5 & 0x1fu32);
                if (((0x8f800u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    if (((0x9f00000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        u_var7 = ((0x60000000i64).wrapping_shr((u_var6) as u32) as u64);
                        49
                    } else {
                        slots[0x670 / 8] = 20_639;
                        52
                    }
                } else {
                    slots[0x670 / 8] = 20_640;
                    52
                }
            }
            // joined_r0x06cadf2d
            49 => {
                if ((u_var7 & 1u64) == 0u64) {
                    pc_var8 = 20_645;
                    50
                } else {
                    pc_var8 = 20_641;
                    50
                }
            }
            50 => {
                slots[0x670 / 8] = pc_var8;
                if ((u_var2 as i32) != 1i32) {
                    51
                } else {
                    52
                }
            }
            // LAB_06cadf4c
            51 => {
                if ((u_var2 as i32) == 2i32) {
                    122
                } else {
                    if ((u_var2 as i32) == 0i32) {
                        154
                    } else {
                        156
                    }
                }
            }
            52 => {
                u_var6 = (u_var5 & 0x1fu32);
                if (u_var6 == 0x1cu32) {
                    slots[0x678 / 8] = 20_653;
                    55
                } else {
                    if (((0x9f00000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        if (((0x8fc00u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                                if ((u_var5 & 0x1fu32) != 0x1fu32) {
                                    156
                                } else {
                                    155
                                }
                            } else {
                                53
                            }
                        } else {
                            slots[0x678 / 8] = 20_649;
                            u_var6 = 0u32;
                            54
                        }
                    } else {
                        slots[0x678 / 8] = 20_648;
                        u_var6 = 0u32;
                        54
                    }
                }
            }
            // LAB_06cae4ff
            53 => {
                slots[0x678 / 8] = 20_650;
                157
            }
            // LAB_06cad511
            54 => {
                if (u_var6 == 0u32) {
                    58
                } else {
                    55
                }
            }
            // LAB_06cad51a
            55 => {
                slots[0x680 / 8] = 20_635;
                56
            }
            // LAB_06cad525
            56 => {
                slots[0x688 / 8] = 20_621;
                61
            }
            // LAB_06cadd8f
            57 => {
                slots[0x670 / 8] = 20_644;
                slots[0x678 / 8] = 20_653;
                if (((0x10000000u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) & 1u64)
                    != 0u64)
                {
                    55
                } else {
                    58
                }
            }
            // LAB_06caddbe
            58 => {
                u_var6 = (u_var5 & 0x1fu32);
                if (((0x9f00000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    if (((0x8fc00u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        if (((0x60000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            if ((u_var5 & 0x1fu32) == 0x1fu32) {
                                158
                            } else {
                                159
                            }
                        } else {
                            59
                        }
                    } else {
                        slots[0x680 / 8] = 20_631;
                        if (u_var6 == 0x1cu32) {
                            56
                        } else {
                            152
                        }
                    }
                } else {
                    slots[0x680 / 8] = 20_630;
                    if (u_var6 == 0x1cu32) {
                        56
                    } else {
                        60
                    }
                }
            }
            // LAB_06cae4d7
            59 => {
                slots[0x680 / 8] = 20_632;
                160
            }
            // LAB_06cadde1
            60 => {
                slots[0x688 / 8] = 20_619;
                61
            }
            // LAB_06cad530
            61 => {
                pc_var8 = 20_319;
                if (((7u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) & 1u64) != 0u64) {
                    pc_var8 = 20_318;
                    62
                } else {
                    62
                }
            }
            62 => {
                slots[0x690 / 8] = pc_var8;
                63
            }
            // LAB_06cad559
            63 => {
                slots[0x698 / 8] = 20_484;
                slots[0x6a0 / 8] = 20_500;
                slots[0x6a8 / 8] = 20_706;
                slots[0x6b0 / 8] = 20_662;
                slots[0x6b8 / 8] = 20_708;
                slots[0x6c0 / 8] = 21_121;
                if ((u_var2 as i32) != 1i32) {
                    64
                } else {
                    u_var6 = (u_var5 & 0x1fu32);
                    if (u_var6 == 3u32) {
                        slots[0x6c8 / 8] = 20_377;
                        68
                    } else {
                        pc_var8 = 20_374;
                        if (u_var6 == 0x1cu32) {
                            pc_var8 = 20_375;
                            67
                        } else {
                            67
                        }
                    }
                }
            }
            // LAB_06cada47
            64 => {
                slots[0x6c8 / 8] = 20_374;
                if ((u_var2 as i32) == 0i32) {
                    169
                } else {
                    if ((u_var2 as i32) == 1i32) {
                        69
                    } else {
                        slots[0x6d0 / 8] = 20_579;
                        if ((u_var2 as i32) != 2i32) {
                            if ((u_var2 as i32) == 1i32) {
                                pc_var8 = 19_873;
                                if (((7u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32)
                                    & 1u64)
                                    != 0u64)
                                {
                                    pc_var8 = 19_871;
                                    65
                                } else {
                                    65
                                }
                            } else {
                                172
                            }
                        } else {
                            if (((0x3e0u64).wrapping_shr((u_var5 & 0x1fu32) as u32) & 1u64) == 0u64)
                            {
                                slots[0x6d8 / 8] = 19_873;
                                173
                            } else {
                                slots[0x6d8 / 8] = 19_870;
                                slots[0x6e0 / 8] = 20_714;
                                slots[0x6e8 / 8] = 19_866;
                                slots[0x6f0 / 8] = 19_998;
                                66
                            }
                        }
                    }
                }
            }
            // LAB_06cae476
            65 => {
                slots[0x6d8 / 8] = pc_var8;
                slots[0x6e0 / 8] = 20_714;
                181
            }
            // LAB_06cadaba
            66 => {
                if ((u_var5 & 0x1fu32) == 5u32) {
                    slots[0x6f8 / 8] = 20_026;
                    slots[0x700 / 8] = 19_816;
                    return;
                } else {
                    184
                }
            }
            67 => {
                slots[0x6c8 / 8] = pc_var8;
                68
            }
            68 => {
                if (((0x3e8u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    69
                } else {
                    slots[0x6d0 / 8] = 20_581;
                    70
                }
            }
            // LAB_06cad5cd
            69 => {
                u_var7 = ((7i64).wrapping_shr((u_var5 & 0x1fu32) as u32) as u64);
                170
            }
            // LAB_06cae24b
            70 => {
                slots[0x6d8 / 8] = 19_872;
                180
            }
            71 => {
                slots[0x430 / 8] = pc_var8;
                u_var9 = ((0x3000000i64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) as u64);
                if ((u_var9 & 1u64) != 0u64) {
                    slots[0x438 / 8] = 20_832;
                    slots[0x440 / 8] = 20_834;
                    if ((u_var7 & 1u64) == 0u64) {
                        72
                    } else {
                        slots[0x448 / 8] = 21_128;
                        73
                    }
                } else {
                    slots[0x438 / 8] = 20_831;
                    slots[0x440 / 8] = 20_833;
                    if ((u_var7 & 1u64) == 0u64) {
                        72
                    } else {
                        slots[0x448 / 8] = 21_128;
                        77
                    }
                }
            }
            // LAB_06cacb50
            72 => {
                slots[0x448 / 8] = 21_129;
                u_var6 = ((u_var9 as u32) & 1u32);
                if ((u_var9 & 1u64) == 0u64) {
                    77
                } else {
                    u_var6 = 0u32;
                    73
                }
            }
            73 => {
                slots[0x450 / 8] = 20_487;
                slots[0x458 / 8] = 20_373;
                if (u_var6 == 0u32) {
                    78
                } else {
                    74
                }
            }
            // LAB_06cac6dc
            74 => {
                slots[0x460 / 8] = 20_843;
                slots[0x468 / 8] = 21_380;
                75
            }
            // LAB_06cac6f2
            75 => {
                slots[0x470 / 8] = 20_801;
                slots[0x478 / 8] = 20_574;
                76
            }
            // LAB_06cac708
            76 => {
                slots[0x480 / 8] = 20_562;
                pc_var8 = 20_559;
                11
            }
            // LAB_06cac6bd
            77 => {
                slots[0x450 / 8] = 20_486;
                slots[0x458 / 8] = 20_372;
                if (u_var6 != 0u32) {
                    74
                } else {
                    78
                }
            }
            // LAB_06cac40a
            78 => {
                slots[0x460 / 8] = 20_842;
                slots[0x468 / 8] = 21_379;
                if ((u_var2 as i32) == 0i32) {
                    if (((0xff000000u64).wrapping_shr((u_var5 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        4
                    } else {
                        75
                    }
                } else {
                    slots[0x470 / 8] = 20_800;
                    slots[0x478 / 8] = 20_573;
                    79
                }
            }
            // LAB_06cac43f
            79 => {
                slots[0x480 / 8] = 20_561;
                80
            }
            // LAB_06cac44a
            80 => {
                slots[0x488 / 8] = 20_558;
                81
            }
            // LAB_06cac455
            81 => {
                slots[0x490 / 8] = 19_818;
                slots[0x498 / 8] = 20_420;
                if ((u_var2 as i32) == 1i32) {
                    pc_var8 = 20_505;
                    b_var11 =
                        (((7u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) & 1u64) != 0u64);
                    if !(b_var11) {
                        pc_var8 = 20_503;
                        82
                    } else {
                        82
                    }
                } else {
                    slots[0x4a0 / 8] = 20_503;
                    slots[0x4a8 / 8] = 21_162;
                    if ((u_var2 as i32) == 0i32) {
                        17
                    } else {
                        slots[0x4b0 / 8] = 20_564;
                        slots[0x4b8 / 8] = 19_854;
                        slots[0x4c0 / 8] = 21_023;
                        90
                    }
                }
            }
            82 => {
                slots[0x4a0 / 8] = pc_var8;
                if b_var11 {
                    slots[0x4a8 / 8] = 21_163;
                    slots[0x4b0 / 8] = 20_565;
                    if (((u_var1 as i32) & 0x1fi32) == 0i32) {
                        84
                    } else {
                        83
                    }
                } else {
                    slots[0x4a8 / 8] = 21_162;
                    slots[0x4b0 / 8] = 20_564;
                    if (((u_var1 as i32) & 0x1fi32) != 0i32) {
                        83
                    } else {
                        84
                    }
                }
            }
            // LAB_06cad7c8
            83 => {
                slots[0x4b8 / 8] = 19_854;
                u_var7 = ((u_var5 & 0x1fu32) as u64);
                if (((0x3e8u64).wrapping_shr((u_var7) as u32) & 1u64) == 0u64) {
                    if (((7u64).wrapping_shr((u_var7) as u32) & 1u64) != 0u64) {
                        85
                    } else {
                        18
                    }
                } else {
                    slots[0x4c0 / 8] = 21_025;
                    20
                }
            }
            // LAB_06cac4cb
            84 => {
                slots[0x4b8 / 8] = 19_853;
                u_var7 = 0u64;
                85
            }
            // LAB_06cac4d8
            85 => {
                slots[0x4c0 / 8] = 21_024;
                86
            }
            // LAB_06cac4e3
            86 => {
                if (((7u64).wrapping_shr((u_var7) as u32) & 1u64) == 0u64) {
                    slots[0x4c8 / 8] = 20_990;
                    pc_var8 = 21_382;
                    87
                } else {
                    slots[0x4c8 / 8] = 20_991;
                    pc_var8 = 21_384;
                    87
                }
            }
            87 => {
                slots[0x4d0 / 8] = pc_var8;
                88
            }
            // LAB_06cac50b
            88 => {
                u_var6 = (((u_var1 as i32) & 0x1fi32) as u32);
                if (((7u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    21
                } else {
                    89
                }
            }
            // LAB_06cad760
            89 => {
                slots[0x4d8 / 8] = 20_786;
                slots[0x4e0 / 8] = 20_785;
                22
            }
            // LAB_06cad160
            90 => {
                slots[0x4c8 / 8] = 20_990;
                slots[0x4d0 / 8] = 21_382;
                if ((u_var2 as i32) == 1i32) {
                    88
                } else {
                    slots[0x4d8 / 8] = 20_787;
                    if ((u_var2 as i32) != 0i32) {
                        slots[0x4e0 / 8] = 20_784;
                        slots[0x4e8 / 8] = 20_788;
                        24
                    } else {
                        u_var6 = (((0xff000000i64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32)
                            as u32)
                            & 1u32);
                        91
                    }
                }
            }
            // LAB_06cac7fb
            91 => {
                if (u_var6 == 0u32) {
                    slots[0x4e0 / 8] = 20_784;
                    if (((0xff000000u64).wrapping_shr((u_var5 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        92
                    } else {
                        slots[0x4e8 / 8] = 20_788;
                        slots[0x4f0 / 8] = 21_160;
                        93
                    }
                } else {
                    slots[0x4e0 / 8] = 20_785;
                    92
                }
            }
            // LAB_06cad0cb
            92 => {
                slots[0x4e8 / 8] = 20_789;
                slots[0x4f0 / 8] = 21_161;
                93
            }
            93 => {
                u_var6 = (u_var5 & 0x1fu32);
                pc_var8 = 21_122;
                s_var4 = (u_var6 as i8);
                u_var7 = ((0x3000000i64).wrapping_shr((s_var4 as i32) as u32) as u64);
                if ((u_var7 & 1u64) != 0u64) {
                    pc_var8 = 21_123;
                    94
                } else {
                    94
                }
            }
            94 => {
                slots[0x4f8 / 8] = pc_var8;
                u_var9 = ((0x1f000000i64).wrapping_shr((s_var4 as i32) as u32) as u64);
                if ((u_var9 & 1u64) == 0u64) {
                    slots[0x500 / 8] = 20_488;
                    slots[0x508 / 8] = 19_833;
                    slots[0x510 / 8] = 19_831;
                    95
                } else {
                    slots[0x500 / 8] = 20_489;
                    slots[0x508 / 8] = 19_834;
                    slots[0x510 / 8] = 19_832;
                    95
                }
            }
            95 => {
                if ((u_var7 & 1u64) == 0u64) {
                    if (((0x1c000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        slots[0x518 / 8] = 19_828;
                        96
                    } else {
                        slots[0x518 / 8] = 19_830;
                        if ((u_var9 & 1u64) != 0u64) {
                            97
                        } else {
                            98
                        }
                    }
                } else {
                    slots[0x518 / 8] = 19_829;
                    96
                }
            }
            // joined_r0x06cad6de
            96 => {
                if ((u_var9 & 1u64) == 0u64) {
                    98
                } else {
                    97
                }
            }
            // LAB_06cac8ae
            97 => {
                slots[0x520 / 8] = 19_824;
                slots[0x528 / 8] = 19_847;
                99
            }
            // LAB_06cad0a4
            98 => {
                slots[0x520 / 8] = 19_823;
                slots[0x528 / 8] = 19_846;
                99
            }
            99 => {
                if ((u_var7 & 1u64) != 0u64) {
                    slots[0x530 / 8] = 19_844;
                    100
                } else {
                    if (((0x1c000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                        slots[0x530 / 8] = 19_845;
                        100
                    } else {
                        slots[0x530 / 8] = 19_842;
                        if ((u_var9 & 1u64) == 0u64) {
                            slots[0x538 / 8] = 19_840;
                            126
                        } else {
                            125
                        }
                    }
                }
            }
            // LAB_06cac8d8
            100 => {
                if ((u_var9 & 1u64) != 0u64) {
                    125
                } else {
                    slots[0x538 / 8] = 19_840;
                    if ((u_var7 & 1u64) == 0u64) {
                        126
                    } else {
                        slots[0x540 / 8] = 19_838;
                        slots[0x548 / 8] = 19_826;
                        slots[0x550 / 8] = 21_012;
                        101
                    }
                }
            }
            // LAB_06cac916
            101 => {
                slots[0x558 / 8] = 21_015;
                slots[0x560 / 8] = 21_377;
                if ((u_var7 & 1u64) == 0u64) {
                    129
                } else {
                    slots[0x568 / 8] = 20_808;
                    slots[0x570 / 8] = 20_455;
                    102
                }
            }
            // LAB_06cac94b
            102 => {
                slots[0x578 / 8] = 20_451;
                slots[0x580 / 8] = 20_517;
                slots[0x588 / 8] = 20_805;
                slots[0x590 / 8] = 21_117;
                slots[0x598 / 8] = 21_014;
                slots[0x5a0 / 8] = 20_836;
                if ((u_var7 & 1u64) != 0u64) {
                    131
                } else {
                    103
                }
            }
            // LAB_06cac996
            103 => {
                if (((0x1c000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x5a8 / 8] = 20_795;
                    slots[0x5b0 / 8] = 20_792;
                    slots[0x5b8 / 8] = 20_568;
                    slots[0x5c0 / 8] = 19_848;
                    slots[0x5c8 / 8] = 21_100;
                    slots[0x5d0 / 8] = 20_324;
                    slots[0x5d8 / 8] = 20_998;
                    slots[0x5e0 / 8] = 20_656;
                    104
                } else {
                    slots[0x5a8 / 8] = 20_798;
                    slots[0x5b0 / 8] = 20_794;
                    slots[0x5b8 / 8] = 20_567;
                    slots[0x5c0 / 8] = 19_850;
                    slots[0x5c8 / 8] = 21_099;
                    slots[0x5d0 / 8] = 20_324;
                    slots[0x5d8 / 8] = 21_000;
                    slots[0x5e0 / 8] = 20_659;
                    104
                }
            }
            104 => {
                if (((0xfc000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x5e8 / 8] = 21_157;
                    pc_var8 = 21_112;
                    105
                } else {
                    slots[0x5e8 / 8] = 21_159;
                    pc_var8 = 21_114;
                    105
                }
            }
            105 => {
                slots[0x5f0 / 8] = pc_var8;
                if ((u_var9 & 1u64) != 0u64) {
                    132
                } else {
                    106
                }
            }
            // LAB_06caca30
            106 => {
                slots[0x600 / 8] = 20_679;
                pc_var8 = 20_682;
                if (((0xe0000000u64).wrapping_shr((s_var4 as i32) as u32) & 1u64) != 0u64) {
                    pc_var8 = 20_681;
                    107
                } else {
                    107
                }
            }
            107 => {
                slots[0x5f8 / 8] = pc_var8;
                if ((u_var7 & 1u64) != 0u64) {
                    133
                } else {
                    108
                }
            }
            // LAB_06caca6a
            108 => {
                if (((0x1c000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    pc_var8 = 20_438;
                    if (((0xe0000000u64).wrapping_shr((s_var4 as i32) as u32) & 1u64) != 0u64) {
                        pc_var8 = 20_442;
                        109
                    } else {
                        109
                    }
                } else {
                    slots[0x608 / 8] = 20_441;
                    if (u_var6 != 0x1du32) {
                        135
                    } else {
                        110
                    }
                }
            }
            109 => {
                slots[0x608 / 8] = pc_var8;
                134
            }
            // LAB_06cacd98
            110 => {
                slots[0x610 / 8] = 21_146;
                111
            }
            // LAB_06cacda3
            111 => {
                slots[0x618 / 8] = 20_493;
                slots[0x620 / 8] = 20_783;
                112
            }
            // LAB_06cacdbe
            112 => {
                slots[0x628 / 8] = 20_985;
                slots[0x630 / 8] = 19_802;
                if (((0x1f000000u64).wrapping_shr((u_var5 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    142
                } else {
                    113
                }
            }
            // LAB_06cacde3
            113 => {
                pc_var8 = 19_801;
                if (((0xe0000000u64).wrapping_shr((u_var5 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    114
                } else {
                    115
                }
            }
            // LAB_06cacdf6
            114 => {
                pc_var8 = 19_800;
                115
            }
            115 => {
                slots[0x638 / 8] = pc_var8;
                if ((u_var2 as i32) != 2i32) {
                    slots[0x640 / 8] = 19_797;
                    if ((u_var2 as i32) != 0i32) {
                        slots[0x648 / 8] = 19_780;
                        if ((u_var2 as i32) == 1i32) {
                            44
                        } else {
                            117
                        }
                    } else {
                        143
                    }
                } else {
                    slots[0x648 / 8] = 19_780;
                    pc_var8 = 19_797;
                    if (((6u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) & 1u64) != 0u64) {
                        pc_var8 = 19_798;
                        116
                    } else {
                        116
                    }
                }
            }
            116 => {
                slots[0x640 / 8] = pc_var8;
                117
            }
            // LAB_06cace42
            117 => {
                slots[0x650 / 8] = 19_785;
                slots[0x658 / 8] = 19_789;
                118
            }
            // LAB_06cace58
            118 => {
                pc_var8 = 19_794;
                119
            }
            // LAB_06cace5f
            119 => {
                slots[0x660 / 8] = pc_var8;
                if ((u_var2 as i32) == 0i32) {
                    147
                } else {
                    if ((u_var2 as i32) == 1i32) {
                        120
                    } else {
                        slots[0x668 / 8] = 19_807;
                        if ((u_var2 as i32) != 2i32) {
                            if ((u_var2 as i32) == 0i32) {
                                149
                            } else {
                                if ((u_var2 as i32) == 2i32) {
                                    121
                                } else {
                                    slots[0x670 / 8] = 20_645;
                                    51
                                }
                            }
                        } else {
                            if (((0xc00u64).wrapping_shr((u_var5 & 0x1fu32) as u32) & 1u64) == 0u64)
                            {
                                if (((0x3e0u64).wrapping_shr((u_var5 & 0x1fu32) as u32) & 1u64)
                                    != 0u64)
                                {
                                    slots[0x670 / 8] = 20_642;
                                    122
                                } else {
                                    121
                                }
                            } else {
                                slots[0x670 / 8] = 20_643;
                                122
                            }
                        }
                    }
                }
            }
            // LAB_06cadb46
            120 => {
                if (((u_var1 as i32) & 0x1fi32) == 0i32) {
                    slots[0x668 / 8] = 19_804;
                    48
                } else {
                    slots[0x668 / 8] = 19_807;
                    if (((u_var1 as i32) & 0x1fi32) != 0x1ci32) {
                        48
                    } else {
                        57
                    }
                }
            }
            // LAB_06cadf1f
            121 => {
                u_var7 = ((6i64).wrapping_shr((u_var5 & 0x1fu32) as u32) as u64);
                49
            }
            // LAB_06cadb9c
            122 => {
                u_var6 = (u_var5 & 0x1fu32);
                if (((0xc00u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    if (((0x3e0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        if (((6u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            156
                        } else {
                            53
                        }
                    } else {
                        slots[0x678 / 8] = 20_651;
                        123
                    }
                } else {
                    slots[0x678 / 8] = 20_652;
                    123
                }
            }
            // LAB_06cadbbb
            123 => {
                u_var6 = (u_var5 & 0x1fu32);
                if (((0xc00u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    if (((0x3e0u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        if (((6u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            159
                        } else {
                            59
                        }
                    } else {
                        slots[0x680 / 8] = 20_633;
                        124
                    }
                } else {
                    slots[0x680 / 8] = 20_634;
                    124
                }
            }
            124 => {
                slots[0x688 / 8] = 20_618;
                slots[0x690 / 8] = 20_319;
                63
            }
            // LAB_06cacc20
            125 => {
                slots[0x538 / 8] = 19_841;
                if ((u_var7 & 1u64) == 0u64) {
                    126
                } else {
                    slots[0x540 / 8] = 19_838;
                    slots[0x548 / 8] = 19_826;
                    slots[0x550 / 8] = 21_012;
                    128
                }
            }
            // LAB_06cacc34
            126 => {
                if (((0x1c000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x540 / 8] = 19_837;
                    slots[0x548 / 8] = 19_825;
                    slots[0x550 / 8] = 21_011;
                    127
                } else {
                    slots[0x540 / 8] = 19_839;
                    slots[0x548 / 8] = 19_827;
                    slots[0x550 / 8] = 21_011;
                    127
                }
            }
            127 => {
                if ((u_var9 & 1u64) == 0u64) {
                    101
                } else {
                    128
                }
            }
            128 => {
                slots[0x558 / 8] = 21_016;
                slots[0x560 / 8] = 21_378;
                if ((u_var7 & 1u64) == 0u64) {
                    129
                } else {
                    slots[0x568 / 8] = 20_808;
                    130
                }
            }
            // LAB_06cade60
            129 => {
                slots[0x568 / 8] = 20_806;
                if ((u_var9 & 1u64) == 0u64) {
                    slots[0x570 / 8] = 20_455;
                    102
                } else {
                    130
                }
            }
            130 => {
                slots[0x570 / 8] = 20_454;
                slots[0x578 / 8] = 20_453;
                slots[0x580 / 8] = 20_518;
                slots[0x588 / 8] = 20_804;
                slots[0x590 / 8] = 21_118;
                slots[0x598 / 8] = 21_013;
                slots[0x5a0 / 8] = 20_835;
                if ((u_var7 & 1u64) == 0u64) {
                    103
                } else {
                    131
                }
            }
            // LAB_06caccee
            131 => {
                slots[0x5a8 / 8] = 20_797;
                slots[0x5b0 / 8] = 20_793;
                slots[0x5b8 / 8] = 20_566;
                slots[0x5c0 / 8] = 19_849;
                slots[0x5c8 / 8] = 21_098;
                slots[0x5d0 / 8] = 20_325;
                slots[0x5d8 / 8] = 20_999;
                slots[0x5e0 / 8] = 20_658;
                slots[0x5e8 / 8] = 21_158;
                slots[0x5f0 / 8] = 21_113;
                if ((u_var9 & 1u64) == 0u64) {
                    106
                } else {
                    132
                }
            }
            // LAB_06cacd65
            132 => {
                slots[0x5f8 / 8] = 20_680;
                slots[0x600 / 8] = 20_678;
                if ((u_var7 & 1u64) == 0u64) {
                    108
                } else {
                    133
                }
            }
            // LAB_06cacd84
            133 => {
                slots[0x608 / 8] = 20_440;
                134
            }
            // LAB_06cacd8f
            134 => {
                if ((u_var5 & 0x1fu32) == 0x1du32) {
                    110
                } else {
                    135
                }
            }
            // LAB_06caca8d
            135 => {
                slots[0x610 / 8] = 21_145;
                if ((u_var5 & 0x1fu32) == 0x1du32) {
                    111
                } else {
                    136
                }
            }
            // LAB_06cad89f
            136 => {
                slots[0x618 / 8] = 20_492;
                137
            }
            // LAB_06cad8aa
            137 => {
                slots[0x620 / 8] = 20_783;
                if ((u_var2 as i32) != 0i32) {
                    if ((u_var2 as i32) == 1i32) {
                        138
                    } else {
                        slots[0x628 / 8] = 20_984;
                        slots[0x630 / 8] = 19_802;
                        if ((u_var2 as i32) == 0i32) {
                            141
                        } else {
                            if ((u_var2 as i32) == 1i32) {
                                36
                            } else {
                                114
                            }
                        }
                    }
                } else {
                    if ((u_var5 & 0x1fu32) == 0x1du32) {
                        112
                    } else {
                        slots[0x628 / 8] = 20_984;
                        slots[0x630 / 8] = 19_802;
                        141
                    }
                }
            }
            // LAB_06cad3db
            138 => {
                if ((u_var5 & 0x1fu32) == 3u32) {
                    33
                } else {
                    139
                }
            }
            // LAB_06cadc98
            139 => {
                pc_var8 = 20_984;
                if (((0x3e0u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) & 1u64) != 0u64) {
                    pc_var8 = 20_987;
                    140
                } else {
                    140
                }
            }
            140 => {
                slots[0x628 / 8] = pc_var8;
                34
            }
            // LAB_06cad8e2
            141 => {
                if (((0x1f000000u64).wrapping_shr((u_var5 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    113
                } else {
                    142
                }
            }
            // LAB_06cad8f6
            142 => {
                slots[0x638 / 8] = 19_799;
                slots[0x640 / 8] = 19_797;
                143
            }
            // LAB_06cad90c
            143 => {
                u_var6 = (u_var5 & 0x1fu32);
                u_var7 = ((0x1f000000i64).wrapping_shr(((u_var6 as i8) as i32) as u32) as u64);
                if ((u_var7 & 1u64) == 0u64) {
                    if (((0xe0000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        slots[0x648 / 8] = 19_780;
                        144
                    } else {
                        slots[0x648 / 8] = 19_782;
                        144
                    }
                } else {
                    slots[0x648 / 8] = 19_777;
                    144
                }
            }
            144 => {
                if (u_var6 == 0x1du32) {
                    slots[0x650 / 8] = 19_786;
                    slots[0x658 / 8] = 19_790;
                    145
                } else {
                    if (((0xc0000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        slots[0x650 / 8] = 19_785;
                        pc_var8 = 19_789;
                        146
                    } else {
                        slots[0x650 / 8] = 19_787;
                        pc_var8 = 19_791;
                        146
                    }
                }
            }
            // LAB_06cadc17
            145 => {
                pc_var8 = 19_795;
                if (((0xe0000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    118
                } else {
                    119
                }
            }
            146 => {
                slots[0x658 / 8] = pc_var8;
                if ((u_var7 & 1u64) == 0u64) {
                    145
                } else {
                    slots[0x660 / 8] = 19_793;
                    147
                }
            }
            // LAB_06cace6f
            147 => {
                pc_var8 = 19_807;
                if (((0xff000000u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) & 1u64)
                    != 0u64)
                {
                    pc_var8 = 19_804;
                    148
                } else {
                    148
                }
            }
            148 => {
                slots[0x668 / 8] = pc_var8;
                149
            }
            // LAB_06cace98
            149 => {
                u_var6 = (u_var5 & 0x1fu32);
                if (((0x1f000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x670 / 8] = 20_645;
                    if (u_var6 == 0x1du32) {
                        150
                    } else {
                        154
                    }
                } else {
                    slots[0x670 / 8] = 20_638;
                    if (u_var6 != 0x1du32) {
                        154
                    } else {
                        150
                    }
                }
            }
            // LAB_06cadaf4
            150 => {
                slots[0x678 / 8] = 20_654;
                151
            }
            // LAB_06cadaff
            151 => {
                slots[0x680 / 8] = 20_636;
                152
            }
            // LAB_06cadb0a
            152 => {
                slots[0x688 / 8] = 20_618;
                if ((u_var2 as i32) != 0i32) {
                    if ((u_var2 as i32) == 1i32) {
                        61
                    } else {
                        153
                    }
                } else {
                    161
                }
            }
            // LAB_06cadb28
            153 => {
                slots[0x690 / 8] = 20_319;
                63
            }
            // LAB_06cacec0
            154 => {
                if (((0x1f000000u64).wrapping_shr((u_var5 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    156
                } else {
                    155
                }
            }
            // LAB_06caced4
            155 => {
                slots[0x678 / 8] = 20_647;
                157
            }
            // LAB_06cadf60
            156 => {
                slots[0x678 / 8] = 20_655;
                157
            }
            // LAB_06cacedf
            157 => {
                if ((u_var2 as i32) == 0i32) {
                    if ((u_var5 & 0x1fu32) == 0x1du32) {
                        151
                    } else {
                        if (((0x1f000000u64).wrapping_shr((u_var5 & 0x1fu32) as u32) & 1u64)
                            != 0u64)
                        {
                            158
                        } else {
                            159
                        }
                    }
                } else {
                    if ((u_var2 as i32) == 1i32) {
                        u_var6 = (((0x10000000i64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32)
                            as u32)
                            & 1u32);
                        54
                    } else {
                        if ((u_var2 as i32) == 2i32) {
                            123
                        } else {
                            159
                        }
                    }
                }
            }
            // LAB_06cacf05
            158 => {
                slots[0x680 / 8] = 20_629;
                160
            }
            // LAB_06cae29c
            159 => {
                slots[0x680 / 8] = 20_637;
                160
            }
            // LAB_06cacf10
            160 => {
                if ((u_var2 as i32) == 1i32) {
                    if ((u_var5 & 0x1fu32) == 0x1cu32) {
                        56
                    } else {
                        if (((0x9f00000u64).wrapping_shr((u_var5 & 0x1fu32) as u32) & 1u64) != 0u64)
                        {
                            60
                        } else {
                            152
                        }
                    }
                } else {
                    slots[0x688 / 8] = 20_618;
                    if ((u_var2 as i32) != 0i32) {
                        153
                    } else {
                        161
                    }
                }
            }
            161 => {
                u_var6 = (u_var5 & 0x1fu32);
                if (((0x1f000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x698 / 8] = 20_484;
                    pc_var8 = 20_319;
                    if (((0xe0000000u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64)
                        != 0u64)
                    {
                        pc_var8 = 20_318;
                        164
                    } else {
                        164
                    }
                } else {
                    slots[0x690 / 8] = 20_320;
                    slots[0x698 / 8] = 20_485;
                    if (((0x3000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                        165
                    } else {
                        162
                    }
                }
            }
            // LAB_06cacf67
            162 => {
                slots[0x6a0 / 8] = 20_498;
                slots[0x6b0 / 8] = 20_660;
                pc_var8 = 20_705;
                if (((0x1f000000u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) == 0u64) {
                    pc_var8 = 20_706;
                    163
                } else {
                    163
                }
            }
            163 => {
                slots[0x6a8 / 8] = pc_var8;
                167
            }
            164 => {
                slots[0x690 / 8] = pc_var8;
                if (((0x3000000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                    162
                } else {
                    165
                }
            }
            // LAB_06cad9de
            165 => {
                slots[0x6a0 / 8] = 20_500;
                if (((0x1f000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x6a8 / 8] = 20_706;
                    166
                } else {
                    slots[0x6a8 / 8] = 20_705;
                    166
                }
            }
            166 => {
                if (((0x1c000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x6b0 / 8] = 20_662;
                    167
                } else {
                    slots[0x6b0 / 8] = 20_661;
                    167
                }
            }
            167 => {
                if (((0x1f000000u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                    slots[0x6b8 / 8] = 20_708;
                    slots[0x6c0 / 8] = 21_121;
                    if (u_var6 == 0x1du32) {
                        168
                    } else {
                        64
                    }
                } else {
                    slots[0x6b8 / 8] = 20_707;
                    slots[0x6c0 / 8] = 21_120;
                    if (u_var6 == 0x1du32) {
                        168
                    } else {
                        slots[0x6c8 / 8] = 20_374;
                        169
                    }
                }
            }
            // LAB_06cade88
            168 => {
                slots[0x6c8 / 8] = 20_376;
                169
            }
            // LAB_06cacfe0
            169 => {
                u_var7 = ((0xfd000000i64).wrapping_shr((u_var5 & 0x1fu32) as u32) as u64);
                170
            }
            // joined_r0x06cad5d6
            170 => {
                if ((u_var7 & 1u64) == 0u64) {
                    slots[0x6d0 / 8] = 20_579;
                    171
                } else {
                    slots[0x6d0 / 8] = 20_580;
                    171
                }
            }
            171 => {
                if ((u_var2 as i32) == 1i32) {
                    u_var6 = (u_var5 & 0x1fu32);
                    if (((0x3e8u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                        70
                    } else {
                        if (((0x8f800u64).wrapping_shr((u_var6) as u32) & 1u64) == 0u64) {
                            if (((0x9f00000u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                                slots[0x6d8 / 8] = 19_868;
                                180
                            } else {
                                if (((7u64).wrapping_shr((u_var6) as u32) & 1u64) != 0u64) {
                                    pc_var8 = 19_871;
                                    65
                                } else {
                                    slots[0x6d8 / 8] = 19_873;
                                    slots[0x6e0 / 8] = 20_714;
                                    181
                                }
                            }
                        } else {
                            slots[0x6d8 / 8] = 19_869;
                            180
                        }
                    }
                } else {
                    if ((u_var2 as i32) == 0i32) {
                        pc_var8 = 19_873;
                        if (((0xfd000000u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32)
                            & 1u64)
                            != 0u64)
                        {
                            pc_var8 = 19_871;
                            174
                        } else {
                            174
                        }
                    } else {
                        172
                    }
                }
            }
            // LAB_06cade3b
            172 => {
                slots[0x6d8 / 8] = 19_873;
                if ((u_var2 as i32) == 0i32) {
                    175
                } else {
                    173
                }
            }
            // LAB_06cae14b
            173 => {
                slots[0x6e0 / 8] = 20_714;
                slots[0x6e8 / 8] = 19_866;
                slots[0x6f0 / 8] = 19_998;
                if ((u_var2 as i32) == 2i32) {
                    66
                } else {
                    179
                }
            }
            174 => {
                slots[0x6d8 / 8] = pc_var8;
                175
            }
            // LAB_06cad626
            175 => {
                u_var6 = (u_var5 & 0x1fu32);
                pc_var8 = 20_714;
                if (((0x1f000000u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) != 0u64) {
                    pc_var8 = 20_713;
                    176
                } else {
                    176
                }
            }
            176 => {
                slots[0x6e0 / 8] = pc_var8;
                pc_var8 = 19_867;
                if (((0xc0000000u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64) == 0u64) {
                    pc_var8 = 19_866;
                    177
                } else {
                    177
                }
            }
            177 => {
                slots[0x6e8 / 8] = pc_var8;
                if (u_var6 == 0x1eu32) {
                    slots[0x6f0 / 8] = 19_999;
                    184
                } else {
                    if (u_var6 == 0x1fu32) {
                        slots[0x6f0 / 8] = 20_000;
                        184
                    } else {
                        178
                    }
                }
            }
            // LAB_06caddf8
            178 => {
                slots[0x6f0 / 8] = 19_998;
                179
            }
            179 => {
                if ((u_var2 as i32) != 1i32) {
                    184
                } else {
                    183
                }
            }
            // LAB_06cad03a
            180 => {
                slots[0x6e0 / 8] = 20_714;
                181
            }
            // LAB_06cad045
            181 => {
                b_var11 = (((7u64).wrapping_shr((((u_var5 & 0x1fu32) as i8) as i32) as u32)
                    & 1u64)
                    == 0u64);
                pc_var8 = 19_867;
                if b_var11 {
                    pc_var8 = 19_866;
                    182
                } else {
                    182
                }
            }
            182 => {
                slots[0x6e8 / 8] = pc_var8;
                if b_var11 {
                    if (((0x2e0u64).wrapping_shr((u_var5 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        178
                    } else {
                        slots[0x6f0 / 8] = 20_002;
                        183
                    }
                } else {
                    slots[0x6f0 / 8] = 20_001;
                    183
                }
            }
            183 => {
                if (((0x1f00800u64).wrapping_shr((u_var5 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    slots[0x6f8 / 8] = 20_025;
                    slots[0x700 / 8] = 19_817;
                    return;
                } else {
                    184
                }
            }
            // LAB_06cad682
            184 => {
                slots[0x6f8 / 8] = 20_024;
                slots[0x700 / 8] = 19_816;
                return;
            }
            _ => unreachable!(),
        };
    }
}

pub(crate) fn _nv005867rm(slots: &mut Slots, input: Input) {
    let mut b_var3: u8 = 0;
    let mut b_var5: u8 = 0;
    let mut b_var11: bool = false;
    let mut pc_var9: u32 = 0;
    let mut u_var1: u16 = 0;
    let mut u_var2: u16 = 0;
    let mut u_var4: u32 = 0;
    let mut u_var6: u16 = 0;
    let mut u_var7: u32 = 0;
    let mut u_var8: u32 = 0;
    let mut u_var10: u64 = 0;
    let mut block = 0;
    loop {
        block = match block {
            0 => {
                u_var1 = input.chip;
                u_var2 = ((u_var1 as i32).wrapping_shr((5i32) as u32) as u16);
                u_var4 = (u_var1 as u32);
                b_var3 = (u_var1 as u8);
                if ((u_var2 as i32) == 0i32) {
                    u_var7 = (u_var4 & 0x1fu32);
                    b_var5 = (u_var7 as u8);
                    pc_var9 = 20_512;
                    if (((0xff000000u64).wrapping_shr((b_var5 as i32) as u32) & 1u64) == 0u64) {
                        pc_var9 = 20_511;
                        31
                    } else {
                        31
                    }
                } else {
                    if ((u_var2 as i32) != 1i32) {
                        slots[0x708 / 8] = 20_511;
                        slots[0x710 / 8] = 20_457;
                        slots[0x718 / 8] = 21_038;
                        if ((u_var2 as i32) == 0i32) {
                            b_var5 = (((b_var3 as i32) & 0x1fi32) as u8);
                            36
                        } else {
                            if ((u_var2 as i32) == 1i32) {
                                u_var7 = ((0x3e8i64)
                                    .wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32)
                                    as u32);
                                1
                            } else {
                                slots[0x720 / 8] = 20_856;
                                slots[0x728 / 8] = 21_172;
                                40
                            }
                        }
                    } else {
                        u_var7 = (u_var4 & 0x1fu32);
                        pc_var9 = 20_512;
                        if (((0x3efu64).wrapping_shr(((u_var7 as i8) as i32) as u32) & 1u64)
                            == 0u64)
                        {
                            pc_var9 = 20_511;
                            3
                        } else {
                            3
                        }
                    }
                }
            }
            // LAB_06cac266
            1 => {
                u_var7 = (u_var7 & 1u32);
                pc_var9 = 20_856;
                if (((7u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) & 1u64) != 0u64) {
                    pc_var9 = 20_858;
                    2
                } else {
                    2
                }
            }
            2 => {
                slots[0x720 / 8] = pc_var9;
                8
            }
            3 => {
                slots[0x708 / 8] = pc_var9;
                if (((0x8ffe8u64).wrapping_shr((u_var7) as u32) & 1u64) == 0u64) {
                    if (((7u64).wrapping_shr((u_var7) as u32) & 1u64) == 0u64) {
                        slots[0x710 / 8] = 20_457;
                        if (((0x3e8u64).wrapping_shr((u_var7) as u32) & 1u64) == 0u64) {
                            4
                        } else {
                            6
                        }
                    } else {
                        slots[0x710 / 8] = 20_458;
                        if (((0x3e8u64).wrapping_shr((u_var7) as u32) & 1u64) == 0u64) {
                            pc_var9 = 21_039;
                            5
                        } else {
                            6
                        }
                    }
                } else {
                    slots[0x710 / 8] = 20_459;
                    if (((0x3e8u64).wrapping_shr((u_var7) as u32) & 1u64) != 0u64) {
                        6
                    } else {
                        pc_var9 = 21_039;
                        if (((7u64).wrapping_shr((u_var7) as u32) & 1u64) == 0u64) {
                            4
                        } else {
                            5
                        }
                    }
                }
            }
            // LAB_06cac242
            4 => {
                pc_var9 = 21_038;
                5
            }
            // LAB_06cac249
            5 => {
                slots[0x718 / 8] = pc_var9;
                u_var10 = ((0x3e8i64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) as u64);
                u_var7 = (u_var10 as u32);
                if ((u_var10 & 1u64) == 0u64) {
                    1
                } else {
                    7
                }
            }
            // LAB_06cab94c
            6 => {
                slots[0x718 / 8] = 21_040;
                7
            }
            7 => {
                slots[0x720 / 8] = 20_859;
                u_var7 = 1u32;
                8
            }
            // LAB_06cab967
            8 => {
                u_var8 = (u_var4 & 0x1fu32);
                if (u_var8 == 3u32) {
                    slots[0x728 / 8] = 21_175;
                    10
                } else {
                    if (((0x3e0u64).wrapping_shr((u_var8) as u32) & 1u64) == 0u64) {
                        pc_var9 = 21_172;
                        if (((7u64).wrapping_shr(((u_var8 as i8) as i32) as u32) & 1u64) != 0u64) {
                            pc_var9 = 21_174;
                            9
                        } else {
                            9
                        }
                    } else {
                        slots[0x728 / 8] = 21_176;
                        10
                    }
                }
            }
            9 => {
                slots[0x728 / 8] = pc_var9;
                10
            }
            10 => {
                if (u_var7 == 0u32) {
                    pc_var9 = 21_035;
                    if (((7u64).wrapping_shr((((u_var4 & 0x1fu32) as i8) as i32) as u32) & 1u64)
                        != 0u64)
                    {
                        pc_var9 = 21_036;
                        11
                    } else {
                        11
                    }
                } else {
                    slots[0x730 / 8] = 21_037;
                    if (u_var8 != 3u32) {
                        12
                    } else {
                        13
                    }
                }
            }
            11 => {
                slots[0x730 / 8] = pc_var9;
                if ((u_var4 & 0x1fu32) == 3u32) {
                    13
                } else {
                    12
                }
            }
            // LAB_06cac082
            12 => {
                if (((0x3e0u64).wrapping_shr((u_var4 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    42
                } else {
                    slots[0x738 / 8] = 20_530;
                    slots[0x740 / 8] = 20_527;
                    slots[0x748 / 8] = 20_982;
                    43
                }
            }
            // LAB_06cab998
            13 => {
                slots[0x738 / 8] = 20_529;
                slots[0x740 / 8] = 20_526;
                slots[0x748 / 8] = 20_982;
                14
            }
            // LAB_06cab9b9
            14 => {
                slots[0x750 / 8] = 20_316;
                15
            }
            // LAB_06cab9c4
            15 => {
                b_var11 =
                    (((15u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) & 1u64) == 0u64);
                pc_var9 = 20_059;
                if b_var11 {
                    pc_var9 = 20_058;
                    16
                } else {
                    16
                }
            }
            16 => {
                slots[0x758 / 8] = pc_var9;
                if !(b_var11) {
                    17
                } else {
                    23
                }
            }
            // LAB_06cab9ee
            17 => {
                slots[0x760 / 8] = 20_200;
                18
            }
            // LAB_06cab9f9
            18 => {
                slots[0x768 / 8] = 20_202;
                19
            }
            // LAB_06caba04
            19 => {
                u_var7 = (u_var4 & 0x1fu32);
                if (u_var7 == 10u32) {
                    slots[0x770 / 8] = 20_061;
                    20
                } else {
                    if (((0x9f8fbe0u64).wrapping_shr((u_var7) as u32) & 1u64) == 0u64) {
                        if (((0xf0000000u64).wrapping_shr((u_var7) as u32) & 1u64) == 0u64) {
                            57
                        } else {
                            slots[0x770 / 8] = 20_063;
                            20
                        }
                    } else {
                        slots[0x770 / 8] = 20_064;
                        20
                    }
                }
            }
            // joined_r0x06cac10f
            20 => {
                if (((0x9f8f800u64).wrapping_shr((u_var4 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    59
                } else {
                    slots[0x778 / 8] = 21_374;
                    21
                }
            }
            // LAB_06caba32
            21 => {
                pc_var9 = 20_538;
                if (((15u64).wrapping_shr((((u_var4 & 0x1fu32) as i8) as i32) as u32) & 1u64)
                    != 0u64)
                {
                    pc_var9 = 20_537;
                    22
                } else {
                    22
                }
            }
            22 => {
                slots[0x780 / 8] = pc_var9;
                if (((0x79f8f800u64).wrapping_shr((u_var4 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    66
                } else {
                    61
                }
            }
            // LAB_06cabcb0
            23 => {
                slots[0x760 / 8] = 20_199;
                if ((u_var2 as i32) == 0i32) {
                    24
                } else {
                    if ((u_var2 as i32) == 1i32) {
                        53
                    } else {
                        if ((u_var2 as i32) == 2i32) {
                            52
                        } else {
                            25
                        }
                    }
                }
            }
            // LAB_06cabbbb
            24 => {
                if (((0xff000000u64).wrapping_shr((u_var4 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    56
                } else {
                    25
                }
            }
            // LAB_06cabbcf
            25 => {
                slots[0x768 / 8] = 20_201;
                26
            }
            // LAB_06cabbda
            26 => {
                slots[0x770 / 8] = 20_060;
                27
            }
            // LAB_06cabbe5
            27 => {
                if ((u_var2 as i32) == 1i32) {
                    20
                } else {
                    slots[0x778 / 8] = 21_376;
                    if ((u_var2 as i32) != 0i32) {
                        60
                    } else {
                        slots[0x788 / 8] = 20_416;
                        pc_var9 = 20_538;
                        if (((0xff000000u64)
                            .wrapping_shr((((u_var4 & 0x1fu32) as i8) as i32) as u32)
                            & 1u64)
                            != 0u64)
                        {
                            pc_var9 = 20_537;
                            28
                        } else {
                            28
                        }
                    }
                }
            }
            28 => {
                slots[0x780 / 8] = pc_var9;
                if (((0x3000000u64).wrapping_shr((u_var4 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    62
                } else {
                    29
                }
            }
            // LAB_06cabc46
            29 => {
                slots[0x790 / 8] = 21_156;
                slots[0x798 / 8] = 19_957;
                30
            }
            // LAB_06cabc5c
            30 => {
                slots[0x7a0 / 8] = 19_964;
                slots[0x7a8 / 8] = 19_967;
                slots[0x7b0 / 8] = 19_985;
                slots[0x7b8 / 8] = 20_424;
                slots[0x7c0 / 8] = 21_125;
                if ((u_var2 as i32) != 2i32) {
                    79
                } else {
                    u_var10 = ((0xfe6i64).wrapping_shr((u_var4 & 0x1fu32) as u32) as u64);
                    78
                }
            }
            31 => {
                slots[0x708 / 8] = pc_var9;
                if (((0x1f000000u64).wrapping_shr((u_var7) as u32) & 1u64) == 0u64) {
                    pc_var9 = 20_458;
                    if (((0xe0000000u64).wrapping_shr((b_var5 as i32) as u32) & 1u64) == 0u64) {
                        pc_var9 = 20_457;
                        32
                    } else {
                        32
                    }
                } else {
                    slots[0x710 / 8] = 20_456;
                    33
                }
            }
            32 => {
                slots[0x710 / 8] = pc_var9;
                33
            }
            33 => {
                pc_var9 = 21_038;
                if (((0xfd000000u64).wrapping_shr((b_var5 as i32) as u32) & 1u64) != 0u64) {
                    pc_var9 = 21_039;
                    34
                } else {
                    34
                }
            }
            34 => {
                slots[0x718 / 8] = pc_var9;
                if (((0x3d000000u64).wrapping_shr((u_var7) as u32) & 1u64) == 0u64) {
                    36
                } else {
                    slots[0x720 / 8] = 20_857;
                    35
                }
            }
            // LAB_06cab7eb
            35 => {
                slots[0x728 / 8] = 21_173;
                39
            }
            // LAB_06cabb45
            36 => {
                pc_var9 = 20_858;
                if (((0xc0000000u64).wrapping_shr((b_var5 as i32) as u32) & 1u64) == 0u64) {
                    pc_var9 = 20_856;
                    37
                } else {
                    37
                }
            }
            37 => {
                slots[0x720 / 8] = pc_var9;
                if (((0x3d000000u64).wrapping_shr((u_var4 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    35
                } else {
                    pc_var9 = 21_174;
                    if (((0xc0000000u64).wrapping_shr((((u_var4 & 0x1fu32) as i8) as i32) as u32)
                        & 1u64)
                        == 0u64)
                    {
                        pc_var9 = 21_172;
                        38
                    } else {
                        38
                    }
                }
            }
            38 => {
                slots[0x728 / 8] = pc_var9;
                39
            }
            39 => {
                pc_var9 = 21_036;
                if (((0xfd000000u64).wrapping_shr((u_var4 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    40
                } else {
                    41
                }
            }
            // LAB_06cab809
            40 => {
                pc_var9 = 21_035;
                41
            }
            41 => {
                slots[0x730 / 8] = pc_var9;
                42
            }
            // LAB_06cab817
            42 => {
                slots[0x738 / 8] = 20_531;
                slots[0x740 / 8] = 20_528;
                if ((u_var2 as i32) != 0i32) {
                    slots[0x748 / 8] = 20_982;
                    if ((u_var2 as i32) == 1i32) {
                        43
                    } else {
                        slots[0x750 / 8] = 20_313;
                        if ((u_var2 as i32) != 2i32) {
                            50
                        } else {
                            pc_var9 = 20_059;
                            b_var11 = (((0xc00u64)
                                .wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32)
                                & 1u64)
                                == 0u64);
                            if b_var11 {
                                pc_var9 = 20_058;
                                45
                            } else {
                                45
                            }
                        }
                    }
                } else {
                    u_var6 = (((u_var1 as i32) & 0x1fi32) as u16);
                    if (((0x1c000000u64).wrapping_shr((u_var6 as i32) as u32) & 1u64) == 0u64) {
                        slots[0x748 / 8] = 20_982;
                        47
                    } else {
                        slots[0x748 / 8] = 20_983;
                        47
                    }
                }
            }
            // LAB_06cac0b2
            43 => {
                if ((u_var4 & 0x1fu32) == 3u32) {
                    14
                } else {
                    pc_var9 = 20_315;
                    if (((7u64).wrapping_shr((((u_var4 & 0x1fu32) as i8) as i32) as u32) & 1u64)
                        == 0u64)
                    {
                        pc_var9 = 20_313;
                        44
                    } else {
                        44
                    }
                }
            }
            44 => {
                slots[0x750 / 8] = pc_var9;
                15
            }
            45 => {
                slots[0x758 / 8] = pc_var9;
                if !(b_var11) {
                    46
                } else {
                    23
                }
            }
            // LAB_06cac1f1
            46 => {
                slots[0x760 / 8] = 20_200;
                52
            }
            47 => {
                if (((0x3000000u64).wrapping_shr((u_var6 as i32) as u32) & 1u64) == 0u64) {
                    pc_var9 = 20_313;
                    if (((0xfc000000u64).wrapping_shr(((u_var6 as i8) as i32) as u32) & 1u64)
                        != 0u64)
                    {
                        pc_var9 = 20_315;
                        48
                    } else {
                        48
                    }
                } else {
                    slots[0x750 / 8] = 20_314;
                    49
                }
            }
            48 => {
                slots[0x750 / 8] = pc_var9;
                49
            }
            49 => {
                pc_var9 = 20_059;
                if (((0xff000000u64).wrapping_shr((u_var6 as i32) as u32) & 1u64) == 0u64) {
                    50
                } else {
                    51
                }
            }
            // LAB_06cab882
            50 => {
                pc_var9 = 20_058;
                51
            }
            51 => {
                slots[0x758 / 8] = pc_var9;
                if ((u_var2 as i32) == 0i32) {
                    if (((0xff000000u64).wrapping_shr(((u_var1 as i32) & 0x1fi32) as u32) & 1u64)
                        == 0u64)
                    {
                        slots[0x760 / 8] = 20_199;
                        24
                    } else {
                        slots[0x760 / 8] = 20_200;
                        56
                    }
                } else {
                    if ((u_var2 as i32) == 1i32) {
                        if (((15u64).wrapping_shr((u_var4 & 0x1fu32) as u32) & 1u64) != 0u64) {
                            17
                        } else {
                            slots[0x760 / 8] = 20_199;
                            53
                        }
                    } else {
                        if ((u_var2 as i32) != 2i32) {
                            slots[0x760 / 8] = 20_199;
                            25
                        } else {
                            if (((0xc00u64).wrapping_shr((u_var4 & 0x1fu32) as u32) & 1u64) != 0u64)
                            {
                                46
                            } else {
                                slots[0x760 / 8] = 20_199;
                                52
                            }
                        }
                    }
                }
            }
            // LAB_06cabcd8
            52 => {
                if (((0xc00u64).wrapping_shr((u_var4 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    54
                } else {
                    slots[0x768 / 8] = 20_202;
                    55
                }
            }
            // LAB_06cabfe8
            53 => {
                if (((15u64).wrapping_shr((u_var4 & 0x1fu32) as u32) & 1u64) != 0u64) {
                    18
                } else {
                    54
                }
            }
            // LAB_06cabffc
            54 => {
                slots[0x768 / 8] = 20_201;
                if ((u_var2 as i32) == 1i32) {
                    19
                } else {
                    if ((u_var2 as i32) != 2i32) {
                        26
                    } else {
                        55
                    }
                }
            }
            55 => {
                if (((0xfe0u64).wrapping_shr((u_var4 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    if (((6u64).wrapping_shr((u_var4 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        57
                    } else {
                        slots[0x770 / 8] = 20_063;
                        58
                    }
                } else {
                    slots[0x770 / 8] = 20_062;
                    58
                }
            }
            // LAB_06cab8b8
            56 => {
                slots[0x768 / 8] = 20_202;
                57
            }
            // LAB_06cab8c8
            57 => {
                slots[0x770 / 8] = 20_060;
                if ((u_var2 as i32) != 2i32) {
                    27
                } else {
                    58
                }
            }
            58 => {
                if (((0x3e0u64).wrapping_shr((u_var4 & 0x1fu32) as u32) & 1u64) == 0u64) {
                    59
                } else {
                    slots[0x778 / 8] = 21_375;
                    60
                }
            }
            // LAB_06cac115
            59 => {
                slots[0x778 / 8] = 21_376;
                if ((u_var2 as i32) == 1i32) {
                    21
                } else {
                    60
                }
            }
            // LAB_06cabd2b
            60 => {
                slots[0x780 / 8] = 20_538;
                if ((u_var2 as i32) != 2i32) {
                    61
                } else {
                    if (((6u64).wrapping_shr((u_var4 & 0x1fu32) as u32) & 1u64) == 0u64) {
                        slots[0x788 / 8] = 20_416;
                        slots[0x790 / 8] = 21_155;
                        64
                    } else {
                        66
                    }
                }
            }
            // LAB_06caba65
            61 => {
                slots[0x788 / 8] = 20_416;
                if ((u_var2 as i32) != 0i32) {
                    67
                } else {
                    if (((0x3000000u64).wrapping_shr((u_var4 & 0x1fu32) as u32) & 1u64) != 0u64) {
                        29
                    } else {
                        62
                    }
                }
            }
            // LAB_06caba90
            62 => {
                slots[0x790 / 8] = 21_155;
                63
            }
            // LAB_06caba9b
            63 => {
                slots[0x798 / 8] = 19_957;
                30
            }
            // LAB_06cabf06
            64 => {
                pc_var9 = 19_957;
                if (((0xfe6u64).wrapping_shr(((b_var3 as i32) & 0x1fi32) as u32) & 1u64) != 0u64) {
                    pc_var9 = 19_960;
                    65
                } else {
                    65
                }
            }
            65 => {
                slots[0x798 / 8] = pc_var9;
                30
            }
            // LAB_06cabd54
            66 => {
                slots[0x788 / 8] = 20_417;
                67
            }
            // LAB_06cabd5f
            67 => {
                slots[0x790 / 8] = 21_155;
                if ((u_var2 as i32) != 1i32) {
                    if ((u_var2 as i32) != 2i32) {
                        63
                    } else {
                        64
                    }
                } else {
                    u_var4 = (u_var4 & 0x1fu32);
                    if (u_var4 == 10u32) {
                        slots[0x798 / 8] = 19_959;
                        73
                    } else {
                        if (((0x3e0u64).wrapping_shr((u_var4) as u32) & 1u64) == 0u64) {
                            pc_var9 = 19_957;
                            if (((0xf0000000u64).wrapping_shr(((u_var4 as i8) as i32) as u32)
                                & 1u64)
                                != 0u64)
                            {
                                pc_var9 = 19_960;
                                68
                            } else {
                                68
                            }
                        } else {
                            slots[0x798 / 8] = 19_958;
                            69
                        }
                    }
                }
            }
            68 => {
                slots[0x798 / 8] = pc_var9;
                69
            }
            69 => {
                if (((0xf000u64).wrapping_shr((u_var4) as u32) & 1u64) == 0u64) {
                    73
                } else {
                    slots[0x7a0 / 8] = 19_966;
                    if (((0x6000u64).wrapping_shr((u_var4) as u32) & 1u64) == 0u64) {
                        74
                    } else {
                        70
                    }
                }
            }
            // LAB_06cabdb4
            70 => {
                slots[0x7a8 / 8] = 19_968;
                71
            }
            // joined_r0x06cabf66
            71 => {
                if (((0xb000u64).wrapping_shr((u_var4) as u32) & 1u64) != 0u64) {
                    75
                } else {
                    if (((0x1e00000u64).wrapping_shr((u_var4) as u32) & 1u64) == 0u64) {
                        72
                    } else {
                        slots[0x7b0 / 8] = 19_986;
                        76
                    }
                }
            }
            // LAB_06cabf7b
            72 => {
                slots[0x7b0 / 8] = 19_985;
                76
            }
            // LAB_06cabe64
            73 => {
                if (((0x1e00000u64).wrapping_shr((u_var4) as u32) & 1u64) != 0u64) {
                    slots[0x7a0 / 8] = 19_965;
                    if (((0x6000u64).wrapping_shr((u_var4) as u32) & 1u64) != 0u64) {
                        70
                    } else {
                        74
                    }
                } else {
                    slots[0x7a0 / 8] = 19_964;
                    if (((0x6000u64).wrapping_shr((u_var4) as u32) & 1u64) != 0u64) {
                        70
                    } else {
                        slots[0x7a8 / 8] = 19_967;
                        if (((0xb000u64).wrapping_shr((u_var4) as u32) & 1u64) == 0u64) {
                            72
                        } else {
                            75
                        }
                    }
                }
            }
            // LAB_06cabf52
            74 => {
                slots[0x7a8 / 8] = 19_967;
                71
            }
            // LAB_06cabdce
            75 => {
                slots[0x7b0 / 8] = 19_987;
                76
            }
            76 => {
                if (u_var4 == 0x1cu32) {
                    slots[0x7b8 / 8] = 20_425;
                    slots[0x7c0 / 8] = 21_126;
                    77
                } else {
                    slots[0x7b8 / 8] = 20_424;
                    slots[0x7c0 / 8] = 21_125;
                    77
                }
            }
            77 => {
                u_var10 = ((0xe0000000i64).wrapping_shr((u_var4) as u32) as u64);
                78
            }
            78 => {
                if ((u_var10 & 1u64) != 0u64) {
                    slots[0x7c8 / 8] = 20_727;
                    return;
                } else {
                    79
                }
            }
            // LAB_06cabc9d
            79 => {
                slots[0x7c8 / 8] = 20_726;
                return;
            }
            _ => unreachable!(),
        };
    }
}
