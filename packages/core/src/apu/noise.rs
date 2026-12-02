/*!
 * Noise channel used for channel 4.
 * Output comes from a linear-feedback shift register (LFSR) that is
 * clocked at a rate set by NR43.
 */

use crate::apu::components::dac;

use super::components::{Envelope, LengthTimer};

pub struct NoiseChannel {
    /// Only enabled by triggering the channel, not writing to NR52
    pub enabled: bool,

    pub nrx1: u8,
    pub nrx2: u8,
    pub nrx3: u8,
    pub nrx4: u8,

    /// Used to count the M cycles until the next LFSR shift
    period_counter: u32,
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

            period_counter: 0,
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
        let bits_equal = !(bit_1 ^ bit_0) & 0b1;

        let seven_bit_mode = (self.nrx3 & 0b1000) >> 3 > 0;
        self.lsfr = self.lsfr & 0x7FFF; // clear top bit

        // set 15th bit based on bits equal
        self.lsfr |= bits_equal << 15;

        if seven_bit_mode {
            // also set 7th bit
            self.lsfr &= 0xFF7F;
            self.lsfr |= bits_equal << 7;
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

        self.period_counter = 0;
        self.length_timer.timer = 0;
        self.envelope.timer = 0;

        self.lsfr = 0;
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

    /// Runs every M-cycle. Noise doesn't have a typical Period Counter, so we count it here outside
    /// of the component. Instead, this shifts the lfsr via the value in nrx3.
    /// 262144 Hz is every 4 M-cycles, so the period is (4 × divider) << shift M-cycles.
    pub fn tick_period(&mut self) {
        let clock_shift = (self.nrx3 & 0b1111_0000) >> 4;

        // Shifts of 14 and 15 stop the clock, so don't reset it
        if clock_shift >= 14 {
            return;
        }

        if self.period_counter > 0 {
            self.period_counter -= 1;
            return;
        }

        let clock_divider = self.nrx3 & 0b111;
        let base = if clock_divider == 0 {
            2
        } else {
            4 * clock_divider as u32
        };

        self.period_counter = (base << clock_shift) - 1;
        self.shift_lsfr();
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

        // Bit 0 of the LFSR turns the envelope volume on or off, giving a 0 - 15 value for the DAC
        let lfsr_bit = (self.lsfr & 0b1) as u8;

        dac(lfsr_bit * self.envelope.volume)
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

    #[test]
    fn test_lfsr_shift_lsfr_from_zero_shifts_in_one() {
        let mut c = NoiseChannel::new();
        c.lsfr = 0b0000_0000_0000_0000;

        // bits 0 and 1 are both 0, so XNOR = 1, written to bit 15 then shifted down to bit 14
        c.shift_lsfr();

        assert_eq!(c.lsfr, 0b0100_0000_0000_0000, "lfsr was {:016b}", c.lsfr);
    }

    #[test]
    fn test_lfsr_shift_lsfr_differing_bits_shifts_in_zero() {
        let mut c = NoiseChannel::new();

        c.lsfr = 0b0000_0000_0000_0001;
        c.shift_lsfr();
        assert_eq!(c.lsfr, 0b0000_0000_0000_0000, "lfsr was {:016b}", c.lsfr);

        c.lsfr = 0b0000_0000_0000_0010;
        c.shift_lsfr();
        assert_eq!(c.lsfr, 0b0000_0000_0000_0001, "lfsr was {:016b}", c.lsfr);
    }

    #[test]
    fn test_lfsr_shift_lsfr_equal_ones_shifts_in_one() {
        let mut c = NoiseChannel::new();
        c.lsfr = 0b0000_0000_0000_0011;

        c.shift_lsfr();

        assert_eq!(c.lsfr, 0b0100_0000_0000_0001, "lfsr was {:016b}", c.lsfr);
    }

    #[test]
    fn test_lfsr_shift_lsfr_keeps_other_bits() {
        let mut c = NoiseChannel::new();
        c.lsfr = 0b0001_0010_0011_0100; // bits 0 and 1 are 0, so XNOR = 1

        c.shift_lsfr();

        assert_eq!(c.lsfr, 0b0100_1001_0001_1010, "lfsr was {:016b}", c.lsfr);
    }

    #[test]
    fn test_lfsr_first_shift_lsfrs_after_trigger_long_mode() {
        let mut c = NoiseChannel::new();
        c.write_byte(2, 0b1111_0000); // DAC on
        c.write_byte(4, 0b1000_0000); // trigger resets lfsr to 0

        let expected = [
            0b0100_0000_0000_0000,
            0b0110_0000_0000_0000,
            0b0111_0000_0000_0000,
            0b0111_1000_0000_0000,
            0b0111_1100_0000_0000,
            0b0111_1110_0000_0000,
        ];
        for value in expected {
            c.shift_lsfr();
            assert_eq!(c.lsfr, value, "lfsr was {:016b}", c.lsfr);
        }
    }

    #[test]
    fn test_lfsr_short_mode_also_writes_bit_7() {
        let mut c = NoiseChannel::new();
        c.nrx3 = 0b0000_1000; // short mode
        c.lsfr = 0b0000_0000_0000_0000;

        // XNOR = 1 goes into bits 15 and 7, which shift down to 14 and 6
        c.shift_lsfr();

        assert_eq!(c.lsfr, 0b0100_0000_0100_0000, "lfsr was {:016b}", c.lsfr);
    }

    #[test]
    fn test_lfsr_short_mode_overwrites_bit_7_with_zero() {
        let mut c = NoiseChannel::new();
        c.nrx3 = 0b0000_1000; // short mode
        c.lsfr = 0b0000_0000_1000_0001; // bit 7 set, bits 0 and 1 differ so XNOR = 0

        // bit 7 is replaced by 0, so only bit 0 is left, which then shifts out
        c.shift_lsfr();

        assert_eq!(c.lsfr, 0b0000_0000_0000_0000, "lfsr was {:016b}", c.lsfr);
    }

    #[test]
    fn test_lfsr_first_shift_lsfrs_after_trigger_short_mode() {
        let mut c = NoiseChannel::new();
        c.write_byte(2, 0b1111_0000); // DAC on
        c.write_byte(3, 0b0000_1000); // short mode
        c.write_byte(4, 0b1000_0000); // trigger resets lfsr to 0

        let expected = [
            0b0100_0000_0100_0000,
            0b0110_0000_0110_0000,
            0b0111_0000_0111_0000,
            0b0111_1000_0111_1000,
            0b0111_1100_0111_1100,
            0b0111_1110_0111_1110,
        ];
        for value in expected {
            c.shift_lsfr();
            assert_eq!(c.lsfr, value, "lfsr was {:016b}", c.lsfr);
        }
    }

    #[test]
    fn test_lfsr_long_mode_repeats_every_32767_shift_lsfrs() {
        let mut c = NoiseChannel::new();
        c.lsfr = 0b0000_0000_0000_0000;

        // A 15-bit maximal LFSR visits every state but one before repeating
        for i in 1..32767 {
            c.shift_lsfr();
            assert_ne!(
                c.lsfr, 0b0000_0000_0000_0000,
                "lfsr returned to start early, after {} shift_lsfrs",
                i
            );
        }

        c.shift_lsfr();
        assert_eq!(c.lsfr, 0b0000_0000_0000_0000, "lfsr was {:016b}", c.lsfr);
    }

    #[test]
    fn test_lfsr_short_mode_repeats_every_127_shift_lsfrs() {
        let mut c = NoiseChannel::new();
        c.nrx3 = 0b0000_1000; // short mode
        c.lsfr = 0b0000_0000_0000_0000;

        // Let the bits above the 7-bit loop settle before measuring the cycle
        for _ in 0..1000 {
            c.shift_lsfr();
        }
        let start = c.lsfr;

        for i in 1..127 {
            c.shift_lsfr();
            assert_ne!(
                c.lsfr, start,
                "lfsr repeated early, after {} shift_lsfrs",
                i
            );
        }

        c.shift_lsfr();
        assert_eq!(c.lsfr, start, "lfsr was {:016b}", c.lsfr);
    }

    #[test]
    fn test_lfsr_all_ones_locks_up() {
        // Matches hardware: with every bit set, XNOR is always 1 and the lfsr never changes
        let mut c = NoiseChannel::new();
        c.lsfr = 0b0111_1111_1111_1111;

        c.shift_lsfr();

        assert_eq!(c.lsfr, 0b0111_1111_1111_1111, "lfsr was {:016b}", c.lsfr);
    }

    #[test]
    fn test_sample_uses_lfsr_bit_0_and_envelope_volume() {
        let mut c = NoiseChannel::new();
        c.write_byte(2, 0b1010_0000);
        c.write_byte(4, 0b1000_0000);

        // bit 0 is 0, so digital 0
        assert_eq!(c.sample(), -1.0);

        // bit 0 is 1, so digital 10
        c.lsfr = 0b0000_0000_0000_0001;
        assert_eq!(c.sample(), dac(10));
    }
}
