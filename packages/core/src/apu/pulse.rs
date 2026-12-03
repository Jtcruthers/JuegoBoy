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
            if sweep.trigger(self.nrx0, self.period_counter.counter) {
                self.enabled = false;
            }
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

        if let Some(sweep) = &mut self.sweep {
            self.nrx0 = 0;
            sweep.timer = 0;
            sweep.shadow = 0;
            sweep.enabled = false;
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

    /// Ticks the sweep for channel 1. Every `pace` ticks, the period is moved up or down by
    /// period >> step and written back to nrx3/nrx4. If the period goes past 0x7FF, the
    /// channel turns off.
    pub fn tick_sweep(&mut self) {
        let Some(sweep) = &mut self.sweep else {
            debug_assert!(false, "Sweep is empty but being called");
            return;
        };

        let result = sweep.tick(self.nrx0);

        if let Some(new_period) = result.new_period {
            self.nrx3 = (new_period & 0xFF) as u8;
            self.nrx4 = (self.nrx4 & !0b111) | ((new_period >> 8) as u8 & 0b111);
        }
        if result.overflow {
            self.enabled = false;
        }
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
    /// Set on trigger if pace or step is non-zero
    pub enabled: bool,
    pub timer: u8,
    /// Copy of the period taken on trigger.
    /// The sweep calculates from this, so writes to nr13/nr14 mid sweep don't affect it
    /// until the next trigger
    pub shadow: u16,
}

impl Sweep {
    pub fn new() -> Self {
        Sweep {
            timer: 0,
            shadow: 0,
            enabled: false,
        }
    }

    /// Resets the sweep for a channel trigger, copying the period into the shadow.
    /// Returns true if the period would immediately overflow, so the channel should turn off.
    pub fn trigger(&mut self, nrx0: u8, period: u16) -> bool {
        let pace = (nrx0 & 0b0111_0000) >> 4;
        let subtract = nrx0 & 0b1000 != 0;
        let step = nrx0 & 0b111;

        self.shadow = period;
        self.timer = if pace == 0 { 8 } else { pace };
        self.enabled = pace != 0 || step != 0;

        // With a non-zero step, the overflow check runs immediately, so a sweep that
        // starts too high turns the channel off right away
        step != 0 && !subtract && self.shadow + (self.shadow >> step) > 0x7FF
    }

    /// Ticks the sweep timer. Every `pace` ticks, the shadow period is moved up or down by
    /// shadow >> step. Returns the new period to write to nrx3/nrx4, and whether the channel
    /// overflowed past 0x7FF and should turn off. Both can happen on the same tick.
    pub fn tick(&mut self, nrx0: u8) -> SweepTick {
        let pace = (nrx0 & 0b0111_0000) >> 4;
        let subtract = nrx0 & 0b1000 != 0;
        let step = nrx0 & 0b111;

        let mut result = SweepTick {
            new_period: None,
            overflow: false,
        };

        if self.timer > 0 {
            self.timer -= 1;
        }
        if self.timer != 0 {
            return result;
        }

        // Pace 0 reloads the timer with 8, but doesn't update the period
        self.timer = if pace == 0 { 8 } else { pace };
        if !self.enabled || pace == 0 {
            return result;
        }

        let delta = self.shadow >> step;
        let new_period = if subtract {
            self.shadow - delta
        } else {
            self.shadow + delta
        };

        if new_period > 0x7FF {
            result.overflow = true;
            return result;
        }

        if step != 0 {
            self.shadow = new_period;
            result.new_period = Some(new_period);

            // Hardware checks overflow a second time with the new period, without writing it
            // back. Only addition can overflow, subtraction can't go below 0.
            result.overflow = !subtract && new_period + (new_period >> step) > 0x7FF;
        }

        result
    }
}

/// The result of a sweep tick
struct SweepTick {
    /// The new period to write back to nrx3/nrx4
    new_period: Option<u16>,
    /// The period went past 0x7FF, so the channel should turn off
    overflow: bool,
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

    /// Sets up ch1 with the DAC on, writes nr10 and the period, and triggers it
    fn triggered_ch1(nr10: u8, period: u16) -> PulseChannel {
        let mut c = PulseChannel::new_ch1();
        c.write_byte(0, nr10);
        c.write_byte(2, 0xF0);
        c.write_byte(3, (period & 0xFF) as u8);
        c.write_byte(4, 0b1000_0000 | (period >> 8) as u8);
        c
    }

    fn period(c: &PulseChannel) -> u16 {
        ((c.nrx4 as u16 & 0b111) << 8) | c.nrx3 as u16
    }

    #[test]
    fn test_sweep_adds_shifted_period() {
        // pace 1, add, step 2
        let mut c = triggered_ch1(0b0001_0010, 0x400);
        c.tick_sweep();
        assert_eq!(period(&c), 0x500);
        assert!(c.enabled);

        c.tick_sweep();
        assert_eq!(period(&c), 0x640);
        assert!(c.enabled);
    }

    #[test]
    fn test_sweep_subtracts_shifted_period() {
        // pace 1, subtract, step 1
        let mut c = triggered_ch1(0b0001_1001, 0x400);
        c.tick_sweep();
        assert_eq!(period(&c), 0x200);
        assert!(c.enabled);
    }

    #[test]
    fn test_sweep_waits_pace_ticks() {
        // pace 3, add, step 1
        let mut c = triggered_ch1(0b0011_0001, 0x100);
        c.tick_sweep();
        c.tick_sweep();
        assert_eq!(period(&c), 0x100);

        c.tick_sweep();
        assert_eq!(period(&c), 0x180);
    }

    #[test]
    fn test_sweep_pace_0_does_not_change_period() {
        // pace 0, add, step 1
        let mut c = triggered_ch1(0b0000_0001, 0x100);
        for _ in 0..20 {
            c.tick_sweep();
        }
        assert_eq!(period(&c), 0x100);
        assert!(c.enabled);
    }

    #[test]
    fn test_sweep_overflow_on_trigger_disables_channel() {
        // pace 1, add, step 1: 0x7F0 + 0x3F8 is past 0x7FF
        let c = triggered_ch1(0b0001_0001, 0x7F0);
        assert!(!c.enabled);
    }

    #[test]
    fn test_sweep_second_overflow_check_disables_channel() {
        // pace 1, add, step 1: 0x400 -> 0x600 is written, then 0x600 + 0x300 overflows
        let mut c = triggered_ch1(0b0001_0001, 0x400);
        assert!(c.enabled);
        c.tick_sweep();
        assert_eq!(period(&c), 0x600);
        assert!(!c.enabled);
    }

    #[test]
    fn test_sweep_ignores_period_writes_until_retrigger() {
        // pace 1, add, step 2
        let mut c = triggered_ch1(0b0001_0010, 0x400);
        // Game writes a new low period byte mid sweep, the shadow is still 0x400
        c.write_byte(3, 0x00);
        c.write_byte(4, 0b0000_0001);
        c.tick_sweep();
        assert_eq!(period(&c), 0x500);
    }
}
