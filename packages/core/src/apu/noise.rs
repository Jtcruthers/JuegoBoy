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

    lsfr: u16,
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

            lsfr: 0,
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

        // lsfr is set to 0 when triggering
        self.lsfr = 0;
    }

    /// Called when the period counter is hit at it's special frequency
    /// It sets LSFR by checking if bits 0 and 1 are identical. If so, set to 1, else 0
    /// This is the equivalent to !XOR
    fn shift_lsfr(&mut self) {
        let bit_1 = (self.lsfr & 0b10) >> 1;
        let bit_0 = self.lsfr & 0b1;
        let bits_equal = !(bit_1 ^ bit_0);

        let mask = match (self.nrx3 & 0b1000) >> 3 {
            0 => 0x7FFF, // empty 15th bit
            1 => 0x7F7F, // empty 15th and 7th bit
            value => panic!("Invalid lfsr width {}", value),
        };
        self.lsfr = self.lsfr & mask;

        self.lsfr = (self.lsfr & !0x8000) | (bits_equal << 15);
        if mask == 0x7F7F {
            self.lsfr = self.lsfr & !0x80 | (bits_equal << 7);
        }

        self.lsfr >>= 1;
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

    // LFSR tick, per Pan Docs: XNOR bits 0 and 1, write the result to bit 15 (and also bit 7 in
    // short mode, NR43 bit 3), then shift the whole register right by one.

    #[test]
    fn test_lfsr_tick_from_zero_shifts_in_one() {
        let mut c = NoiseChannel::new();
        c.lsfr = 0;

        // bits 0 and 1 are both 0, so XNOR = 1, written to bit 15 then shifted down to bit 14
        c.shift_lsfr();

        assert_eq!(c.lsfr, 0x4000);
    }

    #[test]
    fn test_lfsr_tick_differing_bits_shifts_in_zero() {
        let mut c = NoiseChannel::new();

        c.lsfr = 0b01;
        c.shift_lsfr();
        assert_eq!(c.lsfr, 0x0000);

        c.lsfr = 0b10;
        c.shift_lsfr();
        assert_eq!(c.lsfr, 0x0001);
    }

    #[test]
    fn test_lfsr_tick_equal_ones_shifts_in_one() {
        let mut c = NoiseChannel::new();
        c.lsfr = 0b11;

        c.shift_lsfr();

        assert_eq!(c.lsfr, 0x4001);
    }

    #[test]
    fn test_lfsr_tick_keeps_other_bits() {
        let mut c = NoiseChannel::new();
        c.lsfr = 0x1234; // bits 0 and 1 are 0, so XNOR = 1

        c.shift_lsfr();

        assert_eq!(c.lsfr, 0x491A);
    }

    #[test]
    fn test_lfsr_first_ticks_after_trigger_long_mode() {
        let mut c = NoiseChannel::new();
        c.write_byte(2, 0xF0); // DAC on
        c.write_byte(4, 0b1000_0000); // trigger resets lfsr to 0

        let expected = [0x4000, 0x6000, 0x7000, 0x7800, 0x7C00, 0x7E00];
        for value in expected {
            c.shift_lsfr();
            assert_eq!(c.lsfr, value);
        }
    }

    #[test]
    fn test_lfsr_short_mode_also_writes_bit_7() {
        let mut c = NoiseChannel::new();
        c.nrx3 = 0b1000; // short mode
        c.lsfr = 0;

        // XNOR = 1 goes into bits 15 and 7, which shift down to 14 and 6
        c.shift_lsfr();

        assert_eq!(c.lsfr, 0x4040);
    }

    #[test]
    fn test_lfsr_short_mode_overwrites_bit_7_with_zero() {
        let mut c = NoiseChannel::new();
        c.nrx3 = 0b1000; // short mode
        c.lsfr = 0x0081; // bit 7 set, bits 0 and 1 differ so XNOR = 0

        // bit 7 is replaced by 0, so only bit 0 is left, which then shifts out
        c.shift_lsfr();

        assert_eq!(c.lsfr, 0x0000);
    }

    #[test]
    fn test_lfsr_first_ticks_after_trigger_short_mode() {
        let mut c = NoiseChannel::new();
        c.write_byte(2, 0xF0); // DAC on
        c.write_byte(3, 0b1000); // short mode
        c.write_byte(4, 0b1000_0000); // trigger resets lfsr to 0

        let expected = [0x4040, 0x6060, 0x7070, 0x7878, 0x7C7C, 0x7E7E];
        for value in expected {
            c.shift_lsfr();
            assert_eq!(c.lsfr, value);
        }
    }

    #[test]
    fn test_lfsr_long_mode_repeats_every_32767_ticks() {
        let mut c = NoiseChannel::new();
        c.lsfr = 0;

        // A 15-bit maximal LFSR visits every state but one before repeating
        for i in 1..32767 {
            c.shift_lsfr();
            assert_ne!(c.lsfr, 0, "lfsr returned to start early, after {} ticks", i);
        }

        c.shift_lsfr();
        assert_eq!(c.lsfr, 0);
    }

    #[test]
    fn test_lfsr_short_mode_repeats_every_127_ticks() {
        let mut c = NoiseChannel::new();
        c.nrx3 = 0b1000; // short mode
        c.lsfr = 0;

        // Let the bits above the 7-bit loop settle before measuring the cycle
        for _ in 0..1000 {
            c.shift_lsfr();
        }
        let start = c.lsfr;

        for i in 1..127 {
            c.shift_lsfr();
            assert_ne!(c.lsfr, start, "lfsr repeated early, after {} ticks", i);
        }

        c.shift_lsfr();
        assert_eq!(c.lsfr, start);
    }

    #[test]
    fn test_lfsr_all_ones_locks_up() {
        // Matches hardware: with every bit set, XNOR is always 1 and the lfsr never changes
        let mut c = NoiseChannel::new();
        c.lsfr = 0x7FFF;

        c.shift_lsfr();

        assert_eq!(c.lsfr, 0x7FFF);
    }
}
