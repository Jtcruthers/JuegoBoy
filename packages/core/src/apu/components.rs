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

    /// Ticks the length timer
    pub fn tick(&mut self, nrx2: u8) {
        if nrx2 & 0b111 == 0 {
            return; // This disables the Envelope
        }

        let direction = nrx2 & 0b0000_1000;
        let pace = nrx2 & 0b111;

        let new_volume = if direction > 0 {
            self.volume + pace
        } else {
            self.volume.wrapping_sub(pace)
        };

        // If new_volume is outside of the 0 - 15 range, nothing happens
        if new_volume <= 15 {
            self.volume = new_volume;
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
