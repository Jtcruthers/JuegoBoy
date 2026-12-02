/*!
 * The shared individual hardware components each channel shares,
 * such as LengthTimer, Envelope, and DAC.
 *
 * The actual Gameboy's channels are built with the exact same hardware components,
 * so i've emulated the components as pieces composed in the actual channels
 */

/// Timer that runs off of DIV APU events at 256 Hz.
/// It ticks up from the value its set at until it hits its length and turns the channel off.
/// Length timer is 64 for channels 1, 2, and 4, but 256 for channel 3
pub struct LengthTimer {
    pub timer: u16,
    length: u16,
}

impl LengthTimer {
    pub fn new(length: u16) -> Self {
        LengthTimer {
            timer: 0,
            length: length,
        }
    }

    /// Ticks the length timer. Returns true if it overflowed
    /// The channel holds the bit to tell if this timer is enabled,
    /// so this method does not check it.
    pub fn tick(&mut self) -> bool {
        if self.timer == self.length {
            return false;
        }

        self.timer += 1;
        self.timer == self.length
    }

    /// Triggers the length timer. Loads the value at nrx1
    pub fn trigger(&mut self) {
        // If length is full, it resets to 0
        if self.timer == self.length {
            self.timer = 0;
        }
    }
}

/// A timer that runs off of DIV APU events every 64 Hz.
/// Every 1-7 of the ticks, it will either increase or decrease the volume
pub struct Envelope {
    pub timer: u8,
    pub volume: u8,
}

impl Envelope {
    pub fn new() -> Self {
        Envelope {
            timer: 0,
            volume: 0,
        }
    }

    /// Ticks the envelope. Called at 64 Hz.
    /// Every `pace` ticks the volume moves by 1,.
    /// It goes up if nrx2 bit 3 is set, otherwise down.
    /// It stops at 0 or 15 rather than wrapping.
    pub fn tick(&mut self, nrx2: u8) {
        let pace = nrx2 & 0b111;
        if pace == 0 {
            // This disables the Envelope
            return;
        }

        if self.timer > 0 {
            self.timer -= 1;
        }
        if self.timer > 0 {
            return;
        }

        self.timer = pace;

        let increasing = nrx2 & 0b0000_1000 != 0;
        if increasing && self.volume < 15 {
            self.volume += 1;
        } else if !increasing && self.volume > 0 {
            self.volume -= 1;
        }
    }
}

// The Period Counter, as it runs of the system clock every M cycle.
// It's job is to count from whatever is set in the registers up to overflow.
// When it overflows, it sends out a "pulse". This pulse is a way to turn the M cycles
// into a programmable length that sets the period. Since the period is related to the frequency of
// the waves, you can controll the sound coming out with this. If you want it to be a high
// frequency, you'd set this to high so the period overflows quickly.
// For a low frequency, you'd set the period counter to be a low number so it takes a long time
// to overflow. Since the period doesn't change unless you write to the regsiters, the same
// frequency will be held, so the same note can be played.
pub struct PeriodCounter {
    pub counter: u16,
}

impl PeriodCounter {
    pub fn new() -> Self {
        PeriodCounter { counter: 0 }
    }

    // Ticks the period counter. Returns true when the value overflows
    pub fn tick(&mut self, nrx3: u8, nrx4: u8) -> bool {
        // If overflows, set it to contents of nrx3 as low bits and nrs4 as high bits
        if self.counter == 0x7FF {
            self.counter = (((nrx4 & 0b111) as u16) << 8) + nrx3 as u16;
            return true;
        }

        self.counter += 1;

        false
    }
}

pub fn dac(digital_sample: u8) -> f32 {
    debug_assert!(
        digital_sample <= 15,
        "Digital sample {} not between 0 - 15",
        digital_sample
    );

    (digital_sample as f32) / 7.5 - 1.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_envelope_decreases_by_one_every_pace_ticks() {
        let mut e = Envelope::new();
        e.volume = 15;
        e.timer = 3;
        let nrx2 = 0b1111_0011;

        e.tick(nrx2);
        e.tick(nrx2);
        assert_eq!(e.volume, 15);

        e.tick(nrx2);
        assert_eq!(e.volume, 14);

        e.tick(nrx2);
        e.tick(nrx2);
        e.tick(nrx2);
        assert_eq!(e.volume, 13);
    }

    #[test]
    fn test_envelope_increases_when_direction_bit_set() {
        let mut e = Envelope::new();
        e.volume = 0;
        e.timer = 1;
        let nrx2 = 0b0000_1001;

        e.tick(nrx2);
        assert_eq!(e.volume, 1);

        e.tick(nrx2);
        assert_eq!(e.volume, 2);
    }

    #[test]
    fn test_envelope_stops_at_0_and_15() {
        let mut e = Envelope::new();
        e.volume = 1;
        e.timer = 1;
        for _ in 0..10 {
            e.tick(0b0001_0001);
        }
        assert_eq!(e.volume, 0);

        e.volume = 14;
        for _ in 0..10 {
            e.tick(0b1110_1001);
        }
        assert_eq!(e.volume, 15);
    }

    #[test]
    fn test_envelope_pace_0_does_nothing() {
        let mut e = Envelope::new();
        e.volume = 7;
        e.timer = 0;

        for _ in 0..100 {
            e.tick(0b0111_0000);
        }

        assert_eq!(e.volume, 7);
    }
}
