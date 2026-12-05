pub struct RomOnly {
    rom: Vec<u8>,
}

impl RomOnly {
    pub fn new(rom: Vec<u8>) -> Self {
        RomOnly { rom: rom }
    }

    pub fn read_byte(&self, address: u16) -> u8 {
        self.rom[address as usize]
    }
}
