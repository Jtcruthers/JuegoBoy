use crate::cartridge::{HEADER_RAM_SIZE_ADDRESS, MBC};

pub struct NoMBC {
    rom: Vec<u8>,
    ram: Vec<u8>,
}

impl NoMBC {
    pub fn new(rom: Vec<u8>) -> Self {
        let ram_size = if rom[HEADER_RAM_SIZE_ADDRESS] == 0 {
            0
        } else {
            0x2000
        };
        NoMBC {
            rom: rom,
            ram: vec![0; ram_size],
        }
    }
}
impl MBC for NoMBC {
    fn read_byte(&self, address: u16) -> u8 {
        match address {
            0x0000..=0x7FFF => self.rom[address as usize],
            0xA000..=0xBFFF => {
                if self.ram.is_empty() {
                    return 0xFF;
                }
                self.ram[address as usize - 0xA000]
            }
            _ => 0xFF,
        }
    }

    fn write_byte(&mut self, address: u16, value: u8) {
        match address {
            0x0000..=0x7FFF => {} // Do nothing since you cant write to ROM
            0xA000..=0xBFFF => {
                if self.ram.is_empty() {
                    return;
                }
                self.ram[address as usize - 0xA000] = value;
            }
            _ => (), // No OP
        }
    }

    fn read_ram(&self) -> &[u8] {
        &self.ram
    }

    fn ram_mut(&mut self) -> &mut [u8] {
        &mut self.ram
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cartridge::{HEADER_RAM_SIZE_32K, HEADER_RAM_SIZE_8K};

    #[test]
    fn test_reads_rom_directly() {
        let mut rom = vec![0; 0x8000];
        rom[0x0000] = 0x11;
        rom[0x4000] = 0x22;
        rom[0x7FFF] = 0x33;
        let mbc = NoMBC::new(rom);

        assert_eq!(mbc.read_byte(0x0000), 0x11);
        assert_eq!(mbc.read_byte(0x4000), 0x22);
        assert_eq!(mbc.read_byte(0x7FFF), 0x33);
    }

    #[test]
    fn test_rom_writes_are_ignored() {
        // Games like Tetris write to 2000-3FFF even without an MBC, nothing should change
        let mut rom = vec![0; 0x8000];
        rom[0x2000] = 0x44;
        rom[0x4000] = 0x55;
        let mut mbc = NoMBC::new(rom);

        mbc.write_byte(0x2000, 0x01);
        mbc.write_byte(0x4000, 0x02);
        mbc.write_byte(0x7FFF, 0x03);
        assert_eq!(mbc.read_byte(0x2000), 0x44);
        assert_eq!(mbc.read_byte(0x4000), 0x55);
        assert_eq!(mbc.read_byte(0x7FFF), 0x00);
    }

    #[test]
    fn test_no_ram_reads_ff_and_ignores_writes() {
        let mut mbc = NoMBC::new(vec![0; 0x8000]);

        assert_eq!(mbc.read_byte(0xA000), 0xFF);
        assert_eq!(mbc.read_byte(0xBFFF), 0xFF);

        mbc.write_byte(0xA000, 0x11);
        assert_eq!(mbc.read_byte(0xA000), 0xFF);
        assert!(mbc.read_ram().is_empty());
    }

    #[test]
    fn test_8k_ram_round_trips_without_enable() {
        // There's no MBC, so there's no RAM enable register. RAM is always accessible
        let mut rom = vec![0; 0x8000];
        rom[HEADER_RAM_SIZE_ADDRESS] = HEADER_RAM_SIZE_8K;
        let mut mbc = NoMBC::new(rom);

        mbc.write_byte(0xA000, 0x66);
        mbc.write_byte(0xBFFF, 0x77);
        assert_eq!(mbc.read_byte(0xA000), 0x66);
        assert_eq!(mbc.read_byte(0xBFFF), 0x77);
    }

    #[test]
    fn test_ram_sized_from_header() {
        let mut rom = vec![0; 0x8000];
        assert_eq!(NoMBC::new(rom.clone()).read_ram().len(), 0);

        rom[HEADER_RAM_SIZE_ADDRESS] = HEADER_RAM_SIZE_8K;
        assert_eq!(NoMBC::new(rom).read_ram().len(), 0x2000);
    }

    #[test]
    fn test_oversized_ram_header_does_not_panic() {
        // Only 8 KiB fits in A000-BFFF without banking, so a 32K header can't index out of bounds
        let mut rom = vec![0; 0x8000];
        rom[HEADER_RAM_SIZE_ADDRESS] = HEADER_RAM_SIZE_32K;
        let mut mbc = NoMBC::new(rom);

        mbc.write_byte(0xBFFF, 0x88);
        mbc.read_byte(0xBFFF);
    }
}
