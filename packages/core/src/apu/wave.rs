/*!
 * Wave channel used for channel 3.
 * Plays back the 32 4-bit samples stored in wave ram.
 * Since this is the only channel that needs wave ram, and this needs full access, I've moved wave
 * ram into it. I believe this is probably an unfaithful emulation, but it makes it easier for now
 */

use crate::apu::components::{dac, LengthTimer, PeriodCounter};

pub struct WaveChannel {
    /// Only enabled by triggering the channel, not writing to NR52
    pub enabled: bool,

    pub nrx0: u8,
    pub nrx1: u8,
    pub nrx2: u8,
    pub nrx3: u8,
    pub nrx4: u8,

    period_counter: PeriodCounter,
    length_timer: LengthTimer,

    /// Holds the index of the 4-bit sample we are using within wave ram
    /// Value will be between 0 - 31, as there are 16 bytes
    wave_index: u8,
    pub wave_ram: [u8; 16],
}

impl WaveChannel {
    pub fn new() -> Self {
        WaveChannel {
            enabled: false,

            nrx0: 0,
            nrx1: 0,
            nrx2: 0,
            nrx3: 0,
            nrx4: 0,

            period_counter: PeriodCounter::new(),
            length_timer: LengthTimer::new(256),
            wave_index: 0,
            wave_ram: [0; 16],
        }
    }

    /// Reports if the dac is active
    /// According to pandocs: CH3’s DAC is directly controlled by bit 7 of nr30 instead of nrx2
    fn is_dac_active(&self) -> bool {
        self.nrx0 & 0b1000_0000 > 0
    }

    /// Enables the channel, sets the period divider to nr33 and nr34, and resets the wave
    /// index. Wave RAM is not refilled.
    fn trigger(&mut self) {
        if self.is_dac_active() {
            self.enabled = true;
        }

        self.length_timer.trigger();

        let high = self.nrx4 as u16 & 0b111;
        let low = self.nrx3 as u16;
        self.period_counter.counter = (high << 8) | low;

        self.wave_index = 0;
    }

    /// Write the byte to the register at the offset, so writing nr32 is write_byte(2, value)
    pub fn write_byte(&mut self, address_offset: u16, value: u8) {
        match address_offset {
            0 => {
                self.nrx0 = value;

                if value & 0b1000_0000 == 0 {
                    // disable dac and channel
                    self.enabled = false;
                }
            }
            1 => {
                self.nrx1 = value;
                self.length_timer.timer = value as u16;
            }
            2 => self.nrx2 = value,
            3 => self.nrx3 = value,
            4 => {
                self.nrx4 = value;
                // if Triggered
                if value & 0b1000_0000 != 0 {
                    self.trigger();
                }
                // If length enable bit set
                if value & 0b0100_0000 != 0 {
                    // enable length
                }
            }
            _ => panic!("Invalid channel write address: {:X}", address_offset),
        }
    }

    /// Reads the register at the offset, so reading nr32 is read_byte(2)
    pub fn read_byte(&self, address_offset: u16) -> u8 {
        match address_offset {
            0 => self.nrx0 | 0b0111_1111,
            1 => self.nrx1 | 0b0011_1111,
            2 => self.nrx2 | 0b1001_1111,
            3 => 0xFF,
            4 => self.nrx4 | 0b1011_1111,
            _ => panic!("Invalid channel read address: {:X}", address_offset),
        }
    }

    /// Resets registers and timers. Wave RAM is kept.
    pub fn reset(&mut self) {
        self.enabled = false;

        self.nrx1 = 0;
        self.nrx2 = 0;
        self.nrx3 = 0;
        self.nrx4 = 0;

        self.period_counter.counter = 0;
        self.length_timer.timer = 0;
        self.wave_index = 0;
    }

    pub fn tick_length(&mut self) {
        if self.nrx4 & 0b0100_0000 == 0 {
            return;
        }

        if self.length_timer.tick() {
            self.enabled = false;
        }
    }

    pub fn tick_period(&mut self) {
        let did_pulse = self.period_counter.tick(self.nrx3, self.nrx4);
        if did_pulse {
            self.wave_index = (self.wave_index + 1) % 32;
        }
    }

    /// Get the sample for this channel in it's current state
    /// This emulates sampling the channel and having it pass through the DAC
    /// Returns a value between -1 and 1
    pub fn sample(&self) -> f32 {
        if !self.enabled {
            return 0.0;
        }

        if !self.is_dac_active() {
            return 0.0;
        }

        // Since wave index is 0-31, diving by two gives us the byte
        // if it's even, its low nibble. If its high, its high nibble
        // This nibble gives us the 0-15 value the DAC expects
        let wave_sample = self.wave_ram[self.wave_index as usize / 2];

        let sample = if self.wave_index % 2 == 0 {
            (wave_sample & 0b1111_0000) >> 4
        } else {
            wave_sample & 0b1111
        };

        let volume = (self.nrx2 & 0b110_0000) >> 5;
        let volume_shift = match volume {
            0b00 => 4,
            0b01 => 0,
            0b10 => 1,
            0b11 => 2,
            _ => panic!("volume {} not between 0b0 - 0b11", volume),
        };

        dac(sample >> volume_shift)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_trigger_resets_wave_index() {
        let mut c = WaveChannel::new();
        c.wave_index = 4;

        c.trigger();

        assert_eq!(c.wave_index, 0);
    }

    #[test]
    fn test_dac_is_nr30_bit_7_not_nr33() {
        let mut c = WaveChannel::new();
        c.write_byte(0, 0x00); // DAC off
        c.write_byte(3, 0xFF); // period low has bit 7 set
        c.write_byte(4, 0b1000_0000); // trigger

        assert!(!c.enabled);
    }

    #[test]
    fn test_nr30_bit_7_clear_disables_channel() {
        let mut c = WaveChannel::new();
        c.write_byte(0, 0x80); // DAC on
        c.write_byte(4, 0b1000_0000); // trigger
        assert!(c.enabled);

        c.write_byte(0, 0x7F); // DAC off, other bits set
        assert!(!c.enabled);
    }

    #[test]
    fn test_length_enabled_turns_off_channel_at_256() {
        let mut c = WaveChannel::new();
        c.write_byte(0, 0x80); // DAC on
        c.write_byte(1, 0);
        c.write_byte(4, 0b1100_0000); // trigger, length enabled

        for _ in 0..255 {
            c.tick_length();
        }
        assert!(c.enabled);

        c.tick_length();
        assert!(!c.enabled);
    }
}
