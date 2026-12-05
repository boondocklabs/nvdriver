// SPDX-License-Identifier: MIT
//! Classic PREL32 ksymtab records shared by the compatibility bridges.

#[cfg(nv_rs_bridge_trim_exports)]
include!(env!("NV_RS_BRIDGE_SELECTED_EXPORTS"));

#[cfg(not(nv_rs_bridge_trim_exports))]
macro_rules! nv_rs_bridge_export_selected {
    ($_name:ident, $body:item) => {
        $body
    };
}

macro_rules! export_classic_symbol {
    ($name:ident) => {
        // Kbuild looks for these markers even when the export is trimmed.
        #[cfg(nv_rs_bridge_trim_exports)]
        core::arch::global_asm!(concat!(
            ".pushsection .discard.ksym,\"aw\"\n",
            ".balign 4\n",
            "__ksym_marker_",
            stringify!($name),
            ":\n",
            ".popsection\n",
        ));

        nv_rs_bridge_export_selected!($name,
            core::arch::global_asm!(concat!(
                ".pushsection __ksymtab_strings,\"aMS\",%progbits,1\n",
                "__kstrtab_",
                stringify!($name),
                ":\n",
                ".asciz \"",
                stringify!($name),
                "\"\n",
                "__kstrtabns_",
                stringify!($name),
                ":\n",
                ".asciz \"\"\n",
                ".popsection\n",
                ".pushsection \"___ksymtab+",
                stringify!($name),
                "\",\"a\"\n",
                ".balign 4\n",
                "__ksymtab_",
                stringify!($name),
                ":\n",
                ".long ",
                stringify!($name),
                " - .\n",
                ".long __kstrtab_",
                stringify!($name),
                " - .\n",
                ".long __kstrtabns_",
                stringify!($name),
                " - .\n",
                ".popsection\n",
            ));
        );

        // Older module loaders read the sorted CRC table emitted beside ksymtab.
        nv_rs_bridge_export_selected!($name,
            #[cfg(nv_rs_bridge_elf_crc_table)]
            core::arch::global_asm!(
                concat!(
                    ".pushsection \"___kcrctab+",
                    stringify!($name),
                    "\",\"a\"\n",
                    ".weak __crc_", stringify!($name), "\n",
                    ".if {relative}\n",
                    ".long __crc_", stringify!($name), " - .\n",
                    ".else\n",
                    ".long __crc_", stringify!($name), "\n",
                    ".endif\n",
                    ".popsection\n",
                ),
                relative = const cfg!(nv_rs_bridge_relative_crcs) as u8,
            );
        );
    };
}
