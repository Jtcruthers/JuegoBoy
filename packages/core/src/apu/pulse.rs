/*!
 * Pulse channel, used for both channel 1 and channel 2. They are identical except channel 1 also has
 * a period sweep (and therefore an NR10 register), so channel 2 is a Pulse with no sweep.
 */

use crate::apu::components::{dac, Envelope, LengthTimer, PeriodCounter};

pub struct PulseChannel {
    /// Only enabled by triggering the channel, not writing to NR52
    /// Channel will turn off if length timer expires while enabled, or if ch1 period sweep
    /// overflows, or the DAC is turned off
    pub enabled: bool,

    pub nrx0: u8,
    pub nrx1: u8,
    pub nrx2: u8,
    pub nrx3: u8,
    pub nrx4: u8,

    duty_step: u8,
    period_counter: PeriodCounter,
    length_timer: LengthTimer,
    envelope: Envelope,
    /// Some for channel 1, None for channel 2
    sweep: Option<Sweep>,
}

impl PulseChannel {
    /// Same as channel 2, but incldues a Sweep
    pub fn new_ch1() -> Self {
        let mut channel = PulseChannel::new_ch2();
        channel.sweep = Some(Sweep::new());

        channel
    }

    pub fn new_ch2() -> Self {
        PulseChannel {
            enabled: false,

            nrx0: 0,
            nrx1: 0,
            nrx2: 0,
            nrx3: 0,
            nrx4: 0,

            duty_step: 0,
            period_counter: PeriodCounter::new(),
            length_timer: LengthTimer::new(64),
            envelope: Envelope::new(),
            sweep: None,
        }
    }

    /// Reports if the dac is active
    /// According to pandocs: channels 1, 2, and 4’s DACs are enabled if and only if
    /// the respective nrx2 & 0xF8 != 0.
    fn is_dac_active(&self) -> bool {
        self.nrx2 & 0xF8 > 0
    }

    /// Enables the channel, resets volume to initial value, sets the period divider to
    /// nrx3  and nrx4, resets the envelope timer, and on ch1 resets the sweep.
    fn trigger(&mut self) {
        if self.is_dac_active() {
            self.enabled = true;
        }

        self.envelope.volume = (self.nrx2 & 0b1111_0000) >> 4;

        self.length_timer.trigger();

        let high = self.nrx4 as u16 & 0b111;
        let low = self.nrx3 as u16;
        self.period_counter.counter = (high << 8) | low;

        self.envelope.timer = self.nrx2 & 0b111;

        if let Some(sweep) = &mut self.sweep {
            // TODO - actually do something here
            sweep.timer = 4;
        }
    }

    /// Write the byte to the register at the offset, so writing nrx2 is write_byte(2, value)
    pub fn write_byte(&mut self, address_offset: u16, value: u8) {
        match address_offset {
            0 => {
                // Only ch1 has NR10
                if self.sweep.is_some() {
                    self.nrx0 = value;
                }
            }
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

    /// Reads the register at the offset, so reading nrx2 is read_byte(2)
    pub fn read_byte(&self, address_offset: u16) -> u8 {
        match address_offset {
            0 => match self.sweep {
                Some(_) => self.nrx0 | 0b1000_0000,
                None => 0xFF, // ch2 has no NR20, so read 0xFF
            },
            1 => self.nrx1 | 0b0011_1111,
            2 => self.nrx2,
            3 => 0xFF,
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

        self.duty_step = 0;
        self.period_counter.counter = 0;
        self.length_timer.timer = 0;
        self.envelope.timer = 0;

        // TODO - reset the sweep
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

        // Get the current duty, find where we are on it, and return that
        let duty = Duty::get_duty(self.nrx1);
        let duty_value = duty.get_value();
        let duty_bit = (duty_value >> self.duty_step) & 1;

        // The duty bit turns the envelope volume on or off, giving a 0 - 15 value for the DAC
        dac(duty_bit * self.envelope.volume)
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
            // Since the period counter overflowed, the duty should move
            // If it overflows it's 0-7 range, set it to 0
            self.duty_step = (self.duty_step + 1) % 8;
        }
    }
}

enum Duty {
    Zero,
    One,
    Two,
    Three,
}

impl Duty {
    pub fn get_duty(nrx1: u8) -> Self {
        let duty = nrx1 >> 6;
        match duty {
            0b00 => Self::Zero,
            0b01 => Self::One,
            0b10 => Self::Two,
            0b11 => Self::Three,
            _ => panic!("Invalid value for wave duty"),
        }
    }

    pub fn get_value(self) -> u8 {
        match self {
            Self::Zero => 0b0000_0001,
            Self::One => 0b1000_0001,
            Self::Two => 0b1000_0111,
            Self::Three => 0b0111_1110,
        }
    }
}

/// The Period Sweep component. Only channel 1 contains one
struct Sweep {
    pub timer: u8,
}

impl Sweep {
    pub fn new() -> Self {
        Sweep { timer: 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_length_disabled_does_not_turn_off_channel() {
        let mut c = PulseChannel::new_ch2();
        c.write_byte(2, 0xF0); // DAC on
        c.write_byte(4, 0b1000_0000); // trigger, length disabled

        for _ in 0..64 {
            c.tick_length();
        }

        assert!(c.enabled);
    }

    #[test]
    fn test_length_enabled_turns_off_channel_at_64() {
        let mut c = PulseChannel::new_ch2();
        c.write_byte(2, 0xF0); // DAC on
        c.write_byte(1, 60);
        c.write_byte(4, 0b1100_0000); // trigger, length enabled

        for _ in 0..3 {
            c.tick_length();
        }
        assert!(c.enabled);

        c.tick_length();
        assert!(!c.enabled);
    }

    #[test]
    fn test_retrigger_does_not_reset_running_length_timer() {
        let mut c = PulseChannel::new_ch2();
        c.write_byte(2, 0xF0); // DAC on
        c.write_byte(1, 60);
        c.write_byte(4, 0b1100_0000);

        c.tick_length();
        c.tick_length();
        c.write_byte(4, 0b1100_0000); // retrigger without rewriting NRx1

        assert_eq!(c.length_timer.timer, 62);
    }

    #[test]
    fn test_trigger_after_expiry_resets_to_full_length() {
        let mut c = PulseChannel::new_ch2();
        c.write_byte(2, 0xF0); // DAC on
        c.write_byte(1, 63);
        c.write_byte(4, 0b1100_0000);

        c.tick_length();
        assert!(!c.enabled);

        // Retrigger without rewriting NRx1, should get the full 64 ticks, not 1
        c.write_byte(4, 0b1100_0000);
        assert_eq!(c.length_timer.timer, 0);

        for _ in 0..63 {
            c.tick_length();
        }
        assert!(c.enabled);

        c.tick_length();
        assert!(!c.enabled);
    }

    #[test]
    fn test_sample_uses_envelope_volume() {
        let mut c = PulseChannel::new_ch2();
        // 50% duty, step 0 is high
        c.write_byte(1, 0b1000_0000);
        // volume 15, envelope off
        c.write_byte(2, 0b1111_0000);
        c.write_byte(4, 0b1000_0000);
        assert_eq!(c.sample(), 1.0);

        c.write_byte(2, 0b0011_0000);
        // retrigger to load the new volume
        c.write_byte(4, 0b1000_0000);
        assert_eq!(c.sample(), dac(3));
    }

    #[test]
    fn test_sample_low_duty_bit_is_digital_zero() {
        let mut c = PulseChannel::new_ch2();
        c.write_byte(1, 0b0000_0000);
        c.write_byte(2, 0b1111_0000);
        c.write_byte(4, 0b1000_0000); // trigger
        c.duty_step = 3;

        assert_eq!(c.sample(), -1.0);
    }
}
