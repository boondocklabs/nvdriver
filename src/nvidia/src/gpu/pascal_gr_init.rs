//! Shared Pascal GR noncontext setup. The caller owns the firmware image and
//! register lock; the chip backend supplies topology and exception registers.

use super::registers::RegisterAccess;

const FIFO_ACCESS: u32 = 0x400500;
const FIFO_ENABLE: u32 = 0x0001_0001;
const MMU_BUFFER_SIZE: u32 = 0x100cc4;
const MMU_WRITE: u32 = 0x100cc8;
const MMU_READ: u32 = 0x100ccc;

/// Two pinned framebuffer buffers owned by the caller for the lifetime of GR.
/// Pascal encodes their 256-byte-aligned VRAM addresses in the FB MMU registers.
#[derive(Clone, Copy)]
pub struct MmuBuffers {
    pub write: u64,
    pub read: u64,
    pub bytes: u32,
}

impl MmuBuffers {
    /// GP104 8 GiB layout observed in the stock 580.178.04 GR load trace.
    /// These two 64 KiB regions are outside the WPR and must be reserved and
    /// zeroed by the caller before GR initialization.
    pub fn gp104_stock_8gib(total_bytes: u64) -> Option<Self> {
        if total_bytes != 8u64 << 30 {
            return None;
        }
        Some(Self {
            write: total_bytes - 0x0106_0000,
            read: total_bytes - 0x0105_0000,
            bytes: 0x10000,
        })
    }
}

#[derive(Clone, Copy)]
pub struct PreviousMmu {
    size: u32,
    write: u32,
    read: u32,
}

impl PreviousMmu {
    pub fn restore<I: RegisterAccess>(self, io: &mut I) -> Result<(), I::Error> {
        io.write_reg(MMU_WRITE, self.write)?;
        io.write_reg(MMU_READ, self.read)?;
        io.write_reg(MMU_BUFFER_SIZE, self.size)
    }
}

pub trait GrProfile<I: RegisterAccess> {
    type Topology;

    fn wait_idle(&self, io: &mut I) -> Result<(), I::Error>;
    fn topology(&self, io: &mut I) -> Result<Self::Topology, I::Error>;
    fn raster(&self, io: &mut I, topology: &Self::Topology) -> Result<(), I::Error>;
    fn exceptions(&self, io: &mut I, topology: &Self::Topology) -> Result<(), I::Error>;
}

pub fn validate(image: &[u8]) -> bool {
    if image.is_empty() || !image.len().is_multiple_of(8) || image.len() > 4096 * 8 {
        return false;
    }
    image.as_chunks::<8>().0.iter().all(|row| {
        let offset = crate::le::idx::u32(row, 0);
        (0x400000..0x420000).contains(&offset) && offset & 3 == 0
    })
}

/// Returns the chip topology and number of noncontext register pairs applied.
pub fn initialize<I: RegisterAccess, C: GrProfile<I>>(
    io: &mut I,
    image: &[u8],
    chip: &C,
    invalid_image: I::Error,
) -> Result<(C::Topology, usize), I::Error> {
    initialize_inner(io, image, chip, None, invalid_image)
        .map(|(topology, rows, _)| (topology, rows))
}

/// GP104 stock GR load supplies the FB MMU buffers immediately after hub setup.
/// The caller must keep both buffers pinned until GR is quiesced and restore the
/// returned register state before releasing either allocation.
pub fn initialize_with_buffers<I: RegisterAccess, C: GrProfile<I>>(
    io: &mut I,
    image: &[u8],
    chip: &C,
    buffers: MmuBuffers,
    invalid_image: I::Error,
) -> Result<(C::Topology, usize, PreviousMmu), I::Error> {
    let (topology, rows, previous) =
        initialize_inner(io, image, chip, Some(buffers), invalid_image)?;
    Ok((topology, rows, previous.expect("buffer setup requested")))
}

fn initialize_inner<I: RegisterAccess, C: GrProfile<I>>(
    io: &mut I,
    image: &[u8],
    chip: &C,
    buffers: Option<MmuBuffers>,
    invalid_image: I::Error,
) -> Result<(C::Topology, usize, Option<PreviousMmu>), I::Error> {
    if !validate(image) {
        return Err(invalid_image);
    }
    if let Some(buffers) = buffers {
        if buffers.write == 0
            || buffers.read == 0
            || buffers.write & 0xff != 0
            || buffers.read & 0xff != 0
            || buffers.write >> 40 != 0
            || buffers.read >> 40 != 0
            || !matches!(buffers.bytes, 0x10000 | 0x20000)
        {
            return Err(invalid_image);
        }
    }
    let previous = io.read_reg(FIFO_ACCESS)?;
    io.write_reg(FIFO_ACCESS, previous & !FIFO_ENABLE)?;
    let mut previous_mmu = None;
    let setup = (|| {
        let hub = io.read_reg(0x100c80)?;
        io.write_reg(0x418880, hub & 0xf000_1fff)?;
        io.write_reg(0x418890, 0)?;
        io.write_reg(0x418894, 0)?;
        if let Some(buffers) = buffers {
            let saved = PreviousMmu {
                size: io.read_reg(MMU_BUFFER_SIZE)?,
                write: io.read_reg(MMU_WRITE)?,
                read: io.read_reg(MMU_READ)?,
            };
            previous_mmu = Some(saved);
            io.write_reg(MMU_WRITE, (buffers.write >> 8) as u32)?;
            io.write_reg(MMU_READ, (buffers.read >> 8) as u32)?;
            let code = if buffers.bytes == 0x10000 {
                0x20000
            } else {
                0x40000
            };
            io.write_reg(MMU_BUFFER_SIZE, (saved.size & !0x60000) | code)?;
        }
        for (source, target) in [
            (0x100cc8, 0x4188b4),
            (0x100ccc, 0x4188b8),
            (0x100cc4, 0x4188b0),
        ] {
            let value = io.read_reg(source)?;
            io.write_reg(target, value)?;
        }
        if buffers.is_some() {
            for register in [0x40880c, 0x408910, 0x408984, 0x41a8a0] {
                io.write_reg(register, 0)?;
            }
        }
        for row in image.as_chunks::<8>().0 {
            io.write_reg(crate::le::idx::u32(row, 0), crate::le::idx::u32(row, 4))?;
        }
        chip.wait_idle(io)?;
        let topology = chip.topology(io)?;
        chip.raster(io, &topology)?;
        io.write_reg(FIFO_ACCESS, FIFO_ENABLE)?;
        chip.exceptions(io, &topology)?;
        Ok(topology)
    })();
    match setup {
        Ok(topology) => Ok((topology, image.len() / 8, previous_mmu)),
        Err(error) => {
            let mmu_restore = previous_mmu.map_or(Ok(()), |saved| saved.restore(io));
            let fifo_restore = io.write_reg(FIFO_ACCESS, previous);
            mmu_restore?;
            fifo_restore?;
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    #[derive(Default)]
    struct Model {
        writes: Vec<(u32, u32)>,
        reads: Vec<u32>,
        fail_topology: bool,
        track_mmu: bool,
    }
    impl RegisterAccess for Model {
        type Error = u32;
        fn read_reg(&mut self, offset: u32) -> Result<u32, u32> {
            self.reads.push(offset);
            if self.track_mmu && matches!(offset, MMU_BUFFER_SIZE | MMU_WRITE | MMU_READ) {
                return Ok(self
                    .writes
                    .iter()
                    .rev()
                    .find(|&&(register, _)| register == offset)
                    .map_or(0, |&(_, value)| value));
            }
            Ok(match offset {
                FIFO_ACCESS => 0x0001_0001,
                0x100c80 => 0xf300_187f,
                0x100cc8 => 0x1234,
                0x100ccc => 0x5678,
                0x100cc4 => 0x9abc,
                _ => 0,
            })
        }
        fn write_reg(&mut self, offset: u32, value: u32) -> Result<(), u32> {
            self.writes.push((offset, value));
            Ok(())
        }
    }
    struct TestChip;
    impl GrProfile<Model> for TestChip {
        type Topology = u32;
        fn wait_idle(&self, io: &mut Model) -> Result<(), u32> {
            io.read_reg(0x40060c).map(|_| ())
        }
        fn topology(&self, io: &mut Model) -> Result<u32, u32> {
            if io.fail_topology {
                Err(2)
            } else {
                Ok(3)
            }
        }
        fn raster(&self, io: &mut Model, topology: &u32) -> Result<(), u32> {
            io.write_reg(0x418980, *topology)
        }
        fn exceptions(&self, io: &mut Model, topology: &u32) -> Result<(), u32> {
            io.write_reg(0x400100, *topology)
        }
    }

    #[test]
    fn shared_pascal_register_order_and_rollback() {
        let image = [0x00, 0x00, 0x40, 0x00, 0x78, 0x56, 0x34, 0x12];
        let mut model = Model::default();
        assert_eq!(initialize(&mut model, &image, &TestChip, 1), Ok((3, 1)));
        assert_eq!(
            model.writes.as_slice(),
            &[
                (FIFO_ACCESS, 0),
                (0x418880, 0xf000_187f),
                (0x418890, 0),
                (0x418894, 0),
                (0x4188b4, 0x1234),
                (0x4188b8, 0x5678),
                (0x4188b0, 0x9abc),
                (0x400000, 0x1234_5678),
                (0x418980, 3),
                (FIFO_ACCESS, FIFO_ENABLE),
                (0x400100, 3),
            ]
        );
        let mut model = Model {
            fail_topology: true,
            ..Model::default()
        };
        assert_eq!(initialize(&mut model, &image, &TestChip, 1), Err(2));
        assert_eq!(model.writes.last(), Some(&(FIFO_ACCESS, FIFO_ENABLE)));
        let mut model = Model::default();
        assert_eq!(initialize(&mut model, &[0], &TestChip, 1), Err(1));
        assert!(model.reads.is_empty() && model.writes.is_empty());
    }

    #[test]
    fn gp104_mmu_buffers_match_stock_gr_load_prefix() {
        let image = [0x00, 0x00, 0x40, 0x00, 0x78, 0x56, 0x34, 0x12];
        let buffers = MmuBuffers::gp104_stock_8gib(8u64 << 30).unwrap();
        let mut model = Model {
            track_mmu: true,
            ..Model::default()
        };
        let (_, _, previous) =
            initialize_with_buffers(&mut model, &image, &TestChip, buffers, 1).unwrap();
        assert_eq!(
            &model.writes[..14],
            &[
                (FIFO_ACCESS, 0),
                (0x418880, 0xf000_187f),
                (0x418890, 0),
                (0x418894, 0),
                (MMU_WRITE, 0x01fe_fa00),
                (MMU_READ, 0x01fe_fb00),
                (MMU_BUFFER_SIZE, 0x20000),
                (0x4188b4, 0x01fe_fa00),
                (0x4188b8, 0x01fe_fb00),
                (0x4188b0, 0x20000),
                (0x40880c, 0),
                (0x408910, 0),
                (0x408984, 0),
                (0x41a8a0, 0),
            ]
        );
        previous.restore(&mut model).unwrap();
        assert_eq!(
            &model.writes[model.writes.len() - 3..],
            &[(MMU_WRITE, 0), (MMU_READ, 0), (MMU_BUFFER_SIZE, 0),]
        );
    }
}
