use crate::cartridge::{
    HEADER_RAM_SIZE_128K, HEADER_RAM_SIZE_32K, HEADER_RAM_SIZE_8K, HEADER_RAM_SIZE_ADDRESS, MBC,
};

pub struct MBC5 {
    ram_enabled: bool,
    rom_bank_high: u8,
    rom_bank_low: u8,
    ram_bank: u8,

    ram: Vec<u8>,
    rom: Vec<u8>,
}

impl MBC5 {
    pub fn new(rom: Vec<u8>) -> Self {
        let ram_size = match rom[HEADER_RAM_SIZE_ADDRESS] {
            HEADER_RAM_SIZE_8K => 0x2000,
            HEADER_RAM_SIZE_32K => 0x8000,
            HEADER_RAM_SIZE_128K => 0x20_000,
            _ => 0,
        };
        MBC5 {
            ram_enabled: false,
            rom_bank_high: 0,
            rom_bank_low: 1, // set to 1 since 0 is treated as 0 in mbc5
            ram_bank: 0,
            rom: rom,
            ram: vec![0; ram_size],
        }
    }

    fn get_rom_bank_mask(&self) -> usize {
        self.rom.len().div_ceil(0x4000).next_power_of_two() - 1
    }
}

impl MBC for MBC5 {
    fn read_byte(&self, address: u16) -> u8 {
        match address {
            0x0000..=0x3FFF => self.rom[address as usize],
            0x4000..=0x7FFF => {
                let rom_high_bit = (self.rom_bank_high as usize) << 8;
                let bank_number = rom_high_bit | self.rom_bank_low as usize;
                let rom_bank = bank_number & self.get_rom_bank_mask();

                self.rom[(address as usize - 0x4000) + rom_bank * 0x4000]
            }
            0xA000..=0xBFFF => {
                if !self.ram_enabled || self.ram.is_empty() {
                    return 0xFF;
                }
                let mask = match self.rom[HEADER_RAM_SIZE_ADDRESS] {
                    HEADER_RAM_SIZE_32K => 0b11,
                    HEADER_RAM_SIZE_128K => 0b1111,
                    _ => 0b00,
                };
                let ram_bank = self.ram_bank as usize & mask;
                self.ram[(address - 0xA000) as usize + ram_bank * 0x2000]
            }
            _ => 0xFF, // just return 0xFF if it doesn't isn't supported
        }
    }

    fn write_byte(&mut self, address: u16, value: u8) {
        match address {
            0x0000..=0x1FFF => {
                if value == 0x00 {
                    self.ram_enabled = false;
                } else if (value & 0x0F) == 0x0A {
                    self.ram_enabled = true;
                }
                // Pandocs says technically this is disabled writing anything besides 0x*A here, but
                // to not emulate that for some reason. So i'm only disabling if 0x00 is written
            }
            0x2000..=0x2FFF => {
                self.rom_bank_low = value;
            }
            0x3000..=0x3FFF => {
                self.rom_bank_high = value & 0b1;
            }
            0x4000..=0x5FFF => {
                if value > 0x0F {
                    return; // Only use values between 0x00 - 0x0F
                }
                self.ram_bank = value;
            }
            0xA000..=0xBFFF => {
                if !self.ram_enabled || self.ram.is_empty() {
                    return;
                }
                let mask = match self.rom[HEADER_RAM_SIZE_ADDRESS] {
                    HEADER_RAM_SIZE_32K => 0b11,
                    HEADER_RAM_SIZE_128K => 0b1111,
                    _ => 0b00,
                };
                let ram_bank = self.ram_bank as usize & mask;
                self.ram[(address - 0xA000) as usize + ram_bank * 0x2000] = value;
            }
            _ => (), // You can write to other places here, but they're no-ops. Just ignore them
        }
    }

    fn read_ram(&self) -> &[u8] {
        &self.ram
    }

    fn ram_mut(&mut self) -> &mut [u8] {
        &mut self.ram
    }
}
