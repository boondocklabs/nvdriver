//! Shared Pascal GR noncontext setup. The caller owns the firmware image and
//! register lock; the chip backend supplies topology and exception registers.

use super::registers::RegisterAccess;

const FIFO_ACCESS: u32 = 0x400500;
const FIFO_ENABLE: u32 = 0x0001_0001;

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
    if !validate(image) {
        return Err(invalid_image);
    }
    let previous = io.read_reg(FIFO_ACCESS)?;
    io.write_reg(FIFO_ACCESS, previous & !FIFO_ENABLE)?;
    let setup = (|| {
        let hub = io.read_reg(0x100c80)?;
        io.write_reg(0x418880, hub & 0xf000_1fff)?;
        io.write_reg(0x418890, 0)?;
        io.write_reg(0x418894, 0)?;
        for (source, target) in [
            (0x100cc8, 0x4188b4),
            (0x100ccc, 0x4188b8),
            (0x100cc4, 0x4188b0),
        ] {
            let value = io.read_reg(source)?;
            io.write_reg(target, value)?;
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
    if setup.is_err() {
        io.write_reg(FIFO_ACCESS, previous)?;
    }
    setup.map(|topology| (topology, image.len() / 8))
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
    }
    impl RegisterAccess for Model {
        type Error = u32;
        fn read_reg(&mut self, offset: u32) -> Result<u32, u32> {
            self.reads.push(offset);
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
            if io.fail_topology { Err(2) } else { Ok(3) }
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
        assert_eq!(model.writes.as_slice(), &[
            (FIFO_ACCESS, 0),
            (0x418880, 0xf000_187f), (0x418890, 0), (0x418894, 0),
            (0x4188b4, 0x1234), (0x4188b8, 0x5678), (0x4188b0, 0x9abc),
            (0x400000, 0x1234_5678), (0x418980, 3),
            (FIFO_ACCESS, FIFO_ENABLE), (0x400100, 3),
        ]);
        let mut model = Model { fail_topology: true, ..Model::default() };
        assert_eq!(initialize(&mut model, &image, &TestChip, 1), Err(2));
        assert_eq!(model.writes.last(), Some(&(FIFO_ACCESS, FIFO_ENABLE)));
        let mut model = Model::default();
        assert_eq!(initialize(&mut model, &[0], &TestChip, 1), Err(1));
        assert!(model.reads.is_empty() && model.writes.is_empty());
    }
}
