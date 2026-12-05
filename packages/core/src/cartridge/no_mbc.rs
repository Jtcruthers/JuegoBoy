use crate::cartridge::{HEADER_RAM_SIZE_ADDRESS, MBC};

pub struct NoMBC {
    rom: Vec<u8>,
    ram: Vec<u8>,
}

impl NoMBC {
    pub fn new(rom: Vec<u8>) -> Self {
        NoMBC {
            rom: rom,
            ram: Vec::new(),
        }
    }
}
impl MBC for NoMBC {
    fn read_byte(&self, address: u16) -> u8 {
        match address {
            0x0000..=0x7FFF => self.rom[address as usize],
            0xA000..=0xBFFF => {
                if self.rom[HEADER_RAM_SIZE_ADDRESS] == 0 {
                    // No RAM available
                    0xFF;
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
                if self.rom[HEADER_RAM_SIZE_ADDRESS] == 0 {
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
