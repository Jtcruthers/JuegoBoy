mod mbc1;
mod mbc3;
mod mbc5;
mod no_mbc;

use mbc1::MBC1;
use mbc3::MBC3;
use mbc5::MBC5;
use no_mbc::NoMBC;

const HEADER_ROM_TYPE: usize = 0x147;
pub const HEADER_RAM_SIZE_ADDRESS: usize = 0x0149;
pub const HEADER_RAM_SIZE_8K: u8 = 0x02;
pub const HEADER_RAM_SIZE_32K: u8 = 0x03;
pub const HEADER_RAM_SIZE_128K: u8 = 0x04;

enum MemoryBankController {
    NoMBC(no_mbc::NoMBC),
    MBC1(MBC1),
    MBC3(MBC3),
    MBC5(MBC5),
}

pub trait MBC {
    fn read_byte(&self, address: u16) -> u8;
    fn write_byte(&mut self, address: u16, value: u8);
    fn read_ram(&self) -> &[u8];
    fn ram_mut(&mut self) -> &mut [u8];
}

pub struct Cartridge {
    mbc: MemoryBankController,
}

impl Cartridge {
    pub fn new(rom: Vec<u8>) -> Cartridge {
        let mbc = match rom[HEADER_ROM_TYPE] {
            0 => MemoryBankController::NoMBC(NoMBC::new(rom)),
            0x1..=0x3 => MemoryBankController::MBC1(MBC1::new(rom)),
            0x8..=0x9 => MemoryBankController::NoMBC(NoMBC::new(rom)),
            0xF..=0x13 => MemoryBankController::MBC3(MBC3::new(rom)),
            0x19..=0x1E => MemoryBankController::MBC5(MBC5::new(rom)),
            0x20 => todo!("ROM is type MBC6"),
            0x22 => todo!("ROM is type MBC7"),
            _ => panic!("Unsupported MBC type {0:X}", rom[HEADER_ROM_TYPE]),
        };

        let cartridge = Cartridge { mbc: mbc };

        cartridge
    }

    pub fn read_byte(&self, address: u16) -> u8 {
        match &self.mbc {
            MemoryBankController::NoMBC(mbc) => mbc.read_byte(address),
            MemoryBankController::MBC1(mbc) => mbc.read_byte(address),
            MemoryBankController::MBC3(mbc) => mbc.read_byte(address),
            MemoryBankController::MBC5(mbc) => mbc.read_byte(address),
        }
    }

    pub fn write_byte(&mut self, address: u16, value: u8) {
        match &mut self.mbc {
            MemoryBankController::NoMBC(mbc) => mbc.write_byte(address, value),
            MemoryBankController::MBC1(mbc) => mbc.write_byte(address, value),
            MemoryBankController::MBC3(mbc) => mbc.write_byte(address, value),
            MemoryBankController::MBC5(mbc) => mbc.write_byte(address, value),
        }
    }

    pub fn read_ram(&self) -> &[u8] {
        match &self.mbc {
            MemoryBankController::NoMBC(mbc) => mbc.read_ram(),
            MemoryBankController::MBC1(mbc) => mbc.read_ram(),
            MemoryBankController::MBC3(mbc) => mbc.read_ram(),
            MemoryBankController::MBC5(mbc) => mbc.read_ram(),
        }
    }

    pub fn ram_mut(&mut self) -> &mut [u8] {
        match &mut self.mbc {
            MemoryBankController::NoMBC(mbc) => mbc.ram_mut(),
            MemoryBankController::MBC1(mbc) => mbc.ram_mut(),
            MemoryBankController::MBC3(mbc) => mbc.ram_mut(),
            MemoryBankController::MBC5(mbc) => mbc.ram_mut(),
        }
    }

    pub fn tick(&mut self) {
        match &mut self.mbc {
            MemoryBankController::MBC3(mbc) => mbc.tick(),
            _ => (),
        }
    }
}
