use crate::cartridge::{HEADER_RAM_SIZE_32K, HEADER_RAM_SIZE_8K, HEADER_RAM_SIZE_ADDRESS, MBC};

const M_CYCLES_PER_SECOND: u32 = 1_048_576;

pub struct MBC3 {
    /// 1-bit register, write only to 0x0000-1FFF. Allows read/write to both external ram and also
    /// the RTC registers.
    is_ram_rtc_enabled: bool,

    /// 7-bit register, write only to 0x2000-3FFF. Selects which ROM bank number for the 4000-7FFF
    /// region. If this register is set to 0x00, it behaves as if it's 0x01 to prevent duplicating
    /// 0x0000-3FFF.
    rom_bank: u8,

    /// 12-bit register, write only to 0x4000-5FFF. Used to select a RAM bank between 0x00-07
    /// or a corresponding rtc register when between 0x8 - 0xC.
    ram_rtc_bank: u8,

    rtc_s: u8,
    rtc_m: u8,
    rtc_h: u8,
    /// Lower 8 bits of Day counter
    rtc_dl: u8,
    /// bit 0 is bit 8 of Day counter, bit 6 is HALT where 1 stops the timer, and bit 7 is day
    /// counter carry bit, where 1 is the overflow. Does a whole bunch of stuff. Halt flag needs set
    /// before writing to rtc registers
    rtc_dh: u8,

    rtc_cycles: u32,

    /// Snapshot of the live rtc registers [s, m, h, dl, dh], taken on a 0x00 -> 0x01 write to 0x6000-7FFF.
    /// We use this for reads so the game sees a consistent time as it checks
    rtc_latched: [u8; 5],
    last_latch_write: u8,

    /// External RAM, sized from the RAM size in the header. It will either be empty, 8K, or 32K in
    /// the form of 4 8K banks. To use the 32 KiB ram, the ROM must be <= 512 KiB.
    ram: Vec<u8>,

    rom: Vec<u8>,
}

impl MBC3 {
    pub fn new(rom: Vec<u8>) -> Self {
        let ram_size = match rom[HEADER_RAM_SIZE_ADDRESS] {
            HEADER_RAM_SIZE_8K => 0x2000,
            HEADER_RAM_SIZE_32K => 0x8000,
            _ => 0,
        };

        MBC3 {
            rom_bank: 0,
            ram_rtc_bank: 0,
            is_ram_rtc_enabled: false,
            rtc_s: 0,
            rtc_m: 0,
            rtc_h: 0,
            rtc_dl: 0,
            rtc_dh: 0,
            rtc_latched: [0; 5],
            rtc_cycles: 0,
            last_latch_write: 0xFF, // Dont set to 0 so we can tell if they wrote 0 last
            rom: rom,
            ram: vec![0; ram_size],
        }
    }

    pub fn tick(&mut self) {
        if self.rtc_dh & 0b0100_0000 > 0 {
            // Game set the timer to halt, so stop ticking
            return;
        }
        self.rtc_cycles += 1;
        if self.rtc_cycles < M_CYCLES_PER_SECOND {
            return;
        }

        self.rtc_cycles = 0;
        self.rtc_s += 1;

        if self.rtc_s == 60 {
            self.rtc_s = 0;
            self.rtc_m += 1;
        }

        if self.rtc_m == 60 {
            self.rtc_m = 0;
            self.rtc_h += 1;
        }

        if self.rtc_h == 24 {
            self.rtc_h = 0;
            self.rtc_dl = self.rtc_dl.wrapping_add(1);
            if self.rtc_dl == 0 {
                if self.rtc_dh & 0b1 == 0 {
                    self.rtc_dh |= 0b1 // Last bit wasn't set, so set it
                } else {
                    // since the last bit was already set, we just need to set the last bit for the
                    // day carry. then reset the 0th bit to 0
                    self.rtc_dh = (self.rtc_dh | 0b1000_0000) & 0b1111_1110;
                }
            }
        }
    }
}

impl MBC for MBC3 {
    fn write_byte(&mut self, address: u16, value: u8) {
        match address {
            0x0000..=0x1FFF => {
                self.is_ram_rtc_enabled = (value & 0x0F) == 0x0A;
            }
            0x2000..=0x3FFF => {
                if value & 0b111_1111 == 0 {
                    self.rom_bank = 1; // 0 is equivalent to 1 here
                } else {
                    self.rom_bank = value & 0b111_1111;
                }
            }
            0x4000..=0x5FFF => {
                // RAM banks wrap to the RAM size on access, so store the raw value
                if value <= 0x0C {
                    self.ram_rtc_bank = value;
                }
            }
            0x6000..=0x7FFF => {
                if self.last_latch_write == 0 && value == 1 {
                    self.rtc_latched =
                        [self.rtc_s, self.rtc_m, self.rtc_h, self.rtc_dl, self.rtc_dh];
                }
                self.last_latch_write = value;
            }
            0xA000..=0xBFFF => {
                // Carts without RAM ignore writes
                if !self.is_ram_rtc_enabled {
                    return;
                }
                match self.ram_rtc_bank {
                    0..=0x7 => {
                        if self.ram.is_empty() {
                            return; // Trying to access RAM but its empty
                        }
                        // Bank lines beyond the RAM size aren't wired up, so the banks mirror
                        let bank = self.ram_rtc_bank as usize;
                        let offset = (bank * 0x2000 + (address - 0xA000) as usize) % self.ram.len();
                        self.ram[offset] = value;
                    }
                    0x8..=0xC => {
                        match self.ram_rtc_bank {
                            0x8 => self.rtc_s = value,
                            0x9 => self.rtc_m = value,
                            0xA => self.rtc_h = value,
                            0xB => self.rtc_dl = value,
                            0xC => self.rtc_dh = value,
                            _ => debug_assert!(false, "Cannot happen due to initial match"),
                        }
                        // Also update latched time on write
                        self.rtc_latched[(self.ram_rtc_bank - 0x8) as usize] = value;
                    }
                    _ => {} // Invalid register
                }
            }
            _ => {} // Invalid address
        }
    }

    fn read_byte(&self, address: u16) -> u8 {
        match address {
            0x0000..=0x3FFF => self.rom[address as usize],
            0x4000..=0x7FFF => {
                let bank = if self.rom_bank == 0 { 1 } else { self.rom_bank } as usize;
                let mask = self.rom.len().div_ceil(0x4000).next_power_of_two() - 1;

                self.rom[(address as usize - 0x4000) + (bank & mask) * 0x4000]
            }
            0xA000..=0xBFFF => {
                if !self.is_ram_rtc_enabled {
                    return 0xFF;
                }
                match self.ram_rtc_bank {
                    0..=0x7 => {
                        if self.ram.is_empty() {
                            return 0xFF; // Trying to access RAM but its empty
                        }
                        // Bank lines beyond the RAM size aren't wired up, so the banks mirror
                        let bank = self.ram_rtc_bank as usize;
                        let offset = (bank * 0x2000 + (address - 0xA000) as usize) % self.ram.len();
                        self.ram[offset]
                    }
                    0x8..=0xC => self.rtc_latched[(self.ram_rtc_bank - 0x8) as usize],
                    _ => 0xFF, // Invalid register
                }
            }
            _ => 0xFF, // just return 0xFF if it doesn't isn't supported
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

    #[test]
    fn test_reading_rom_bank_nn() {
        let mut rom = vec![0; 0x10000];
        rom[0x8000] = 0xFF; // 8000 is first byte of rom bank 02

        let mut mbc3 = MBC3::new(rom);

        mbc3.rom_bank = 1;
        assert_eq!(mbc3.read_byte(0x4000), 0x00);
        mbc3.rom_bank = 2;
        assert_eq!(mbc3.read_byte(0x4000), 0xFF);
        mbc3.rom_bank = 3;
        assert_eq!(mbc3.read_byte(0x4000), 0x00);
    }

    #[test]
    fn test_setting_ram_enable() {
        let mut mbc3 = MBC3::new(vec![0; 0x8000]);
        mbc3.is_ram_rtc_enabled = false;
        mbc3.write_byte(0x0000, 0xA);
        assert_eq!(mbc3.is_ram_rtc_enabled, true);
        mbc3.write_byte(0x1FFF, 0);
        assert_eq!(mbc3.is_ram_rtc_enabled, false);
    }

    #[test]
    fn test_setting_rom_bank() {
        let mut mbc3 = MBC3::new(vec![0; 0x8000]);
        mbc3.rom_bank = 0;
        mbc3.write_byte(0x2000, 10);
        assert_eq!(mbc3.rom_bank, 10);
        mbc3.write_byte(0x3FFF, 5);
        assert_eq!(mbc3.rom_bank, 5);
    }

    #[test]
    fn test_setting_ram_bank() {
        let mut mbc3 = MBC3::new(vec![0; 0x8000]);
        mbc3.ram_rtc_bank = 0;
        mbc3.write_byte(0x4000, 3);
        assert_eq!(mbc3.ram_rtc_bank, 3);
        mbc3.write_byte(0x5FFF, 1);
        assert_eq!(mbc3.ram_rtc_bank, 1);
    }

    #[test]
    fn test_full_7_bit_rom_bank() {
        // 2 MiB ROM = 128 banks, so all 7 bank bits are used and they all come from 2000-3FFF
        let mut rom = vec![0; 0x200000];
        rom[0x61 * 0x4000] = 0x61;
        rom[0x7F * 0x4000 + 0x123] = 0x7F;

        let mut mbc3 = MBC3::new(rom);

        mbc3.write_byte(0x2000, 0x61);
        assert_eq!(mbc3.read_byte(0x4000), 0x61);

        // Offsets within the bank still work
        mbc3.write_byte(0x2000, 0x7F);
        assert_eq!(mbc3.read_byte(0x4123), 0x7F);
    }

    #[test]
    fn test_rom_bank_zero_maps_to_one() {
        let mut rom = vec![0; 0x200000];
        rom[0x4000] = 0x01;
        let mut mbc3 = MBC3::new(rom);

        mbc3.write_byte(0x2000, 0x00);
        assert_eq!(mbc3.read_byte(0x4000), 0x01);

        // Only the low 7 bits are used, so 0x80 is also bank 0, which maps to 1
        mbc3.write_byte(0x2000, 0x80);
        assert_eq!(mbc3.read_byte(0x4000), 0x01);
    }

    #[test]
    fn test_ram_bank_select_does_not_affect_rom() {
        // Unlike MBC1, 4000-5FFF only selects RAM/RTC and never feeds the ROM bank
        let mut rom = vec![0; 0x200000];
        rom[0x01 * 0x4000] = 0x01;
        let mut mbc3 = MBC3::new(rom);

        mbc3.write_byte(0x2000, 1);
        mbc3.write_byte(0x4000, 0b11);
        assert_eq!(mbc3.read_byte(0x4000), 0x01);
        assert_eq!(mbc3.read_byte(0x0000), 0x00);
    }

    #[test]
    fn test_read_ram_bank_nn() {
        let mut rom = vec![0; 0x8000];
        rom[HEADER_RAM_SIZE_ADDRESS] = HEADER_RAM_SIZE_32K; // 32 KiB RAM
        let mut mbc3 = MBC3::new(rom);
        mbc3.is_ram_rtc_enabled = true;
        mbc3.ram[0] = 0xAA;
        mbc3.ram[0x2000] = 0xBB;
        mbc3.ram[0x4000] = 0xCC;
        mbc3.ram[0x6000] = 0xDD;

        mbc3.ram_rtc_bank = 0;
        assert_eq!(mbc3.read_byte(0xA000), 0xAA);

        mbc3.ram_rtc_bank = 1;
        assert_eq!(mbc3.read_byte(0xA000), 0xBB);

        mbc3.ram_rtc_bank = 2;
        assert_eq!(mbc3.read_byte(0xA000), 0xCC);

        mbc3.ram_rtc_bank = 3;
        assert_eq!(mbc3.read_byte(0xA000), 0xDD);
    }

    #[test]
    fn test_rom_bank_wraps_on_small_rom() {
        // 256 KiB ROM = 16 banks, mask 0x0F
        let mut rom = vec![0; 0x40000];
        rom[0x4000] = 0x01;
        rom[0x3 * 0x4000] = 0x03;
        let mut mbc3 = MBC3::new(rom);

        // 0x13 wraps to bank 3
        mbc3.write_byte(0x2000, 0x13);
        assert_eq!(mbc3.read_byte(0x4000), 0x03);

        // 0x10 is not 0, so no 0 -> 1 fixup, and it wraps to bank 0
        mbc3.write_byte(0x2000, 0x10);
        assert_eq!(mbc3.read_byte(0x4000), 0x00);
    }

    #[test]
    fn test_rom_bank_wraps_on_1mib_rom() {
        // 1 MiB ROM = 64 banks, so bit 6 of the bank number isn't wired up
        let mut rom = vec![0; 0x100000];
        rom[0x21 * 0x4000] = 0x21;
        let mut mbc3 = MBC3::new(rom);

        // 0x61 wraps to 0x21
        mbc3.write_byte(0x2000, 0x61);
        assert_eq!(mbc3.read_byte(0x4000), 0x21);
    }

    #[test]
    fn test_write_ram_ignored_when_disabled() {
        let mut rom = vec![0; 0x8000];
        rom[HEADER_RAM_SIZE_ADDRESS] = HEADER_RAM_SIZE_32K;
        let mut mbc3 = MBC3::new(rom);

        mbc3.write_byte(0xA000, 0x11);
        mbc3.write_byte(0x0000, 0x0A);
        assert_eq!(mbc3.read_byte(0xA000), 0x00);
    }

    #[test]
    fn test_write_ram_uses_selected_bank() {
        // No banking mode on MBC3, the selected bank is always the bank used
        let mut rom = vec![0; 0x8000];
        rom[HEADER_RAM_SIZE_ADDRESS] = HEADER_RAM_SIZE_32K;
        let mut mbc3 = MBC3::new(rom);

        mbc3.write_byte(0x0000, 0x0A);
        mbc3.write_byte(0x4000, 2);
        mbc3.write_byte(0xA123, 0x22);
        mbc3.write_byte(0xBFFF, 0x33);
        assert_eq!(mbc3.ram[2 * 0x2000 + 0x0123], 0x22);
        assert_eq!(mbc3.ram[2 * 0x2000 + 0x1FFF], 0x33);
        assert_eq!(mbc3.read_byte(0xBFFF), 0x33);
        assert_eq!(mbc3.ram[0x0123], 0x00);
    }

    #[test]
    fn test_8k_ram_banks_mirror_bank_0() {
        // An 8 KiB RAM chip has no bank lines, so every bank is the same 8 KiB
        let mut rom = vec![0; 0x8000];
        rom[HEADER_RAM_SIZE_ADDRESS] = HEADER_RAM_SIZE_8K;
        let mut mbc3 = MBC3::new(rom);

        mbc3.write_byte(0x0000, 0x0A);
        mbc3.write_byte(0x4000, 0);
        mbc3.write_byte(0xA123, 0x55);

        for bank in 1..=7 {
            mbc3.write_byte(0x4000, bank);
            assert_eq!(mbc3.read_byte(0xA123), 0x55);
        }

        mbc3.write_byte(0x4000, 3);
        mbc3.write_byte(0xBFFF, 0x66);
        assert_eq!(mbc3.ram[0x1FFF], 0x66);
    }

    #[test]
    fn test_32k_ram_bank_out_of_range_mirrors() {
        // Banks 4-7 only exist on MBC30, a normal 32 KiB cart wraps them to 0-3
        let mut rom = vec![0; 0x8000];
        rom[HEADER_RAM_SIZE_ADDRESS] = HEADER_RAM_SIZE_32K;
        let mut mbc3 = MBC3::new(rom);

        mbc3.write_byte(0x0000, 0x0A);
        mbc3.write_byte(0x4000, 7);
        mbc3.write_byte(0xA000, 0x44);
        assert_eq!(mbc3.ram[3 * 0x2000], 0x44);
    }

    #[test]
    fn test_ram_sized_from_header() {
        let mut rom = vec![0; 0x8000];
        assert_eq!(MBC3::new(rom.clone()).ram.len(), 0);

        rom[HEADER_RAM_SIZE_ADDRESS] = HEADER_RAM_SIZE_8K;
        assert_eq!(MBC3::new(rom.clone()).ram.len(), 0x2000);

        rom[HEADER_RAM_SIZE_ADDRESS] = HEADER_RAM_SIZE_32K;
        assert_eq!(MBC3::new(rom).ram.len(), 0x8000);
    }

    #[test]
    fn test_no_ram_reads_ff_and_ignores_writes() {
        let mut mbc3 = MBC3::new(vec![0; 0x8000]);

        mbc3.write_byte(0x0000, 0x0A);
        mbc3.write_byte(0xA000, 0x11);
        assert_eq!(mbc3.read_byte(0xA000), 0xFF);
    }

    #[test]
    fn test_rtc_reads_latched_not_live() {
        let mut mbc3 = MBC3::new(vec![0; 0x8000]);
        mbc3.write_byte(0x0000, 0x0A);
        mbc3.write_byte(0x4000, 0x08);

        mbc3.rtc_s = 42;
        assert_eq!(mbc3.read_byte(0xA000), 0);

        mbc3.write_byte(0x6000, 0x00);
        mbc3.write_byte(0x6000, 0x01);
        assert_eq!(mbc3.read_byte(0xA000), 42);

        mbc3.rtc_s = 43;
        assert_eq!(mbc3.read_byte(0xA000), 42);
    }

    #[test]
    fn test_rtc_latch_needs_0_then_1() {
        let mut mbc3 = MBC3::new(vec![0; 0x8000]);
        mbc3.write_byte(0x0000, 0x0A);
        mbc3.write_byte(0x4000, 0x09);
        mbc3.rtc_m = 7;

        // 1 without a preceding 0 doesn't latch
        mbc3.write_byte(0x6000, 0x01);
        assert_eq!(mbc3.read_byte(0xA000), 0);

        // 0, something else, 1 doesn't latch either
        mbc3.write_byte(0x6000, 0x00);
        mbc3.write_byte(0x6000, 0x05);
        mbc3.write_byte(0x6000, 0x01);
        assert_eq!(mbc3.read_byte(0xA000), 0);

        mbc3.write_byte(0x7FFF, 0x00);
        mbc3.write_byte(0x7FFF, 0x01);
        assert_eq!(mbc3.read_byte(0xA000), 7);
    }

    #[test]
    fn test_tick_updates_rtc_s() {
        let mut mbc3 = MBC3::new(vec![0; 0x8000]);
        mbc3.rtc_cycles = M_CYCLES_PER_SECOND - 1;

        assert_eq!(mbc3.rtc_s, 0);
        mbc3.tick();
        assert_eq!(mbc3.rtc_s, 1);
        assert_eq!(mbc3.rtc_cycles, 0);
    }

    #[test]
    fn test_tick_updates_rtc_m() {
        let mut mbc3 = MBC3::new(vec![0; 0x8000]);
        mbc3.rtc_cycles = M_CYCLES_PER_SECOND - 1;
        mbc3.rtc_s = 59;

        assert_eq!(mbc3.rtc_m, 0);
        mbc3.tick();
        assert_eq!(mbc3.rtc_m, 1);
        assert_eq!(mbc3.rtc_s, 0);
    }

    #[test]
    fn test_tick_updates_rtc_h() {
        let mut mbc3 = MBC3::new(vec![0; 0x8000]);
        mbc3.rtc_cycles = M_CYCLES_PER_SECOND - 1;
        mbc3.rtc_s = 59;
        mbc3.rtc_m = 59;

        assert_eq!(mbc3.rtc_h, 0);
        mbc3.tick();
        assert_eq!(mbc3.rtc_h, 1);
        assert_eq!(mbc3.rtc_m, 0);
        assert_eq!(mbc3.rtc_s, 0);
    }

    #[test]
    fn test_tick_updates_rtc_dl() {
        let mut mbc3 = MBC3::new(vec![0; 0x8000]);
        mbc3.rtc_cycles = M_CYCLES_PER_SECOND - 1;
        mbc3.rtc_s = 59;
        mbc3.rtc_m = 59;
        mbc3.rtc_h = 23;

        assert_eq!(mbc3.rtc_dl, 0);
        mbc3.tick();
        assert_eq!(mbc3.rtc_dl, 1);
        assert_eq!(mbc3.rtc_h, 0);
        assert_eq!(mbc3.rtc_m, 0);
        assert_eq!(mbc3.rtc_s, 0);
    }

    #[test]
    fn test_tick_updates_rtc_dh() {
        let mut mbc3 = MBC3::new(vec![0; 0x8000]);
        mbc3.rtc_cycles = M_CYCLES_PER_SECOND - 1;
        mbc3.rtc_s = 59;
        mbc3.rtc_m = 59;
        mbc3.rtc_h = 23;
        mbc3.rtc_dl = 0xFF;

        assert_eq!(mbc3.rtc_dh, 0);
        mbc3.tick();
        assert_eq!(mbc3.rtc_dh, 1);
        assert_eq!(mbc3.rtc_dl, 0);
        assert_eq!(mbc3.rtc_h, 0);
        assert_eq!(mbc3.rtc_m, 0);
        assert_eq!(mbc3.rtc_s, 0);
        assert_eq!(mbc3.rtc_cycles, 0);
    }

    #[test]
    fn test_tick_updates_rtc_dh_carry() {
        let mut mbc3 = MBC3::new(vec![0; 0x8000]);
        mbc3.rtc_cycles = M_CYCLES_PER_SECOND - 1;
        mbc3.rtc_s = 59;
        mbc3.rtc_m = 59;
        mbc3.rtc_h = 23;
        mbc3.rtc_dl = 0xFF;
        mbc3.rtc_dh = 0b0000_0001;

        mbc3.tick();
        assert_eq!(mbc3.rtc_dh, 0b1000_0000);
    }

    #[test]
    fn test_halt_doesnt_tick() {
        let mut mbc3 = MBC3::new(vec![0; 0x8000]);
        mbc3.rtc_cycles = M_CYCLES_PER_SECOND - 1;
        mbc3.rtc_dh = 0b0100_0000;

        assert_eq!(mbc3.rtc_s, 0);
        mbc3.tick();
        assert_eq!(mbc3.rtc_s, 0);
    }
}
