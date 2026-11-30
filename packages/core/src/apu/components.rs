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
    pub fn trigger(&mut self, nrx1: u8) {
        // Channel 3 is the only channel that ses the whole byte
        // and has length of 256
        let mask = if self.length == 256 {
            0xFF
        } else {
            0b0011_1111
        };

        self.timer = (nrx1 & mask) as u16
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
}

// The Period Counter, as it runs of the system clock every M cycle.
pub struct PeriodCounter {
    pub counter: u16,
}

impl PeriodCounter {
    pub fn new() -> Self {
        PeriodCounter { counter: 0 }
    }
}
