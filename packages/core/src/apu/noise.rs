/*!
 * Noise channel used for channel 4.
 * Output comes from a linear-feedback shift register (LFSR) that is
 * clocked at a rate set by NR43.
 */

use super::components::{Envelope, LengthTimer, PeriodCounter};

pub struct NoiseChannel {
    /// Only enabled by triggering the channel, not writing to NR52
    pub enabled: bool,

    pub nrx1: u8,
    pub nrx2: u8,
    pub nrx3: u8,
    pub nrx4: u8,

    period_counter: PeriodCounter,
    length_timer: LengthTimer,
    envelope: Envelope,
}

impl NoiseChannel {
    pub fn new() -> Self {
        NoiseChannel {
            enabled: false,

            nrx1: 0,
            nrx2: 0,
            nrx3: 0,
            nrx4: 0,

            period_counter: PeriodCounter::new(),
            length_timer: LengthTimer::new(64),
            envelope: Envelope::new(),
        }
    }

    /// Reports if the dac is active
    /// According to pandocs: channels 1, 2, and 4’s DACs are enabled if and only if
    /// the respective nrx2 & 0xF8 != 0.
    fn is_dac_active(&self) -> bool {
        self.nrx2 & 0xF8 > 0
    }

    /// Enables the channel, resets volume to initial value, resets the envelope timer, and resets
    /// the LFSR bits.
    fn trigger(&mut self) {
        if self.is_dac_active() {
            self.enabled = true;
        }

        self.envelope.volume = (self.nrx2 & 0b1111_0000) >> 4;

        self.length_timer.trigger();

        self.envelope.timer = self.nrx2 & 0b111;

        // TODO - reset lfsr
    }

    /// Write the byte to the register at the offset, so writing nr42 is write_byte(2, value)
    pub fn write_byte(&mut self, address_offset: u16, value: u8) {
        match address_offset {
            0 => (), // NR40 doesn't exist
            1 => {
                self.nrx1 = value;
                self.length_timer.timer = (value & 0b11_1111) as u16;
            }
            2 => {
                self.nrx2 = value;
                if value & 0b1111_1000 == 0 {
                    // disable dac and channel
                    self.enabled = false;
                }
            }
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

    /// Reads the register at the offset, so reading nr42 is read_byte(2)
    pub fn read_byte(&self, address_offset: u16) -> u8 {
        match address_offset {
            0 => 0xFF, // NR40 doesn't exist, so read 0xFF
            1 => self.nrx1 | 0b0011_1111,
            2 => self.nrx2,
            3 => self.nrx3,
            4 => self.nrx4 | 0b1011_1111,
            _ => panic!("Invalid channel read address: {:X}", address_offset),
        }
    }

    pub fn reset(&mut self) {
        self.enabled = false;

        self.nrx1 = 0;
        self.nrx2 = 0;
        self.nrx3 = 0;
        self.nrx4 = 0;

        self.period_counter.counter = 0;
        self.length_timer.timer = 0;
        self.envelope.timer = 0;

        // TODO - reset the lfsr
    }

    pub fn tick_length(&mut self) {
        if self.nrx4 & 0b0100_0000 == 0 {
            return;
        }

        if self.length_timer.tick() {
            self.enabled = false;
        }
    }

    pub fn tick_envelope(&mut self) {
        self.envelope.tick(self.nrx2);
    }

    pub fn tick_period(&mut self) {
        let did_pulse = self.period_counter.tick(self.nrx3, self.nrx4);
        if did_pulse {
            // Since the period counter overflowed, so do somehting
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

        // TODO - actually calculate this
        return 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_length_disabled_does_not_turn_off_channel() {
        let mut c = NoiseChannel::new();
        c.write_byte(2, 0xF0); // DAC on
        c.write_byte(4, 0b1000_0000); // trigger, length disabled

        for _ in 0..64 {
            c.tick_length();
        }

        assert!(c.enabled);
    }
}
