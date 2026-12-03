/*!
 * This module emulates the gameboy's APU. It contains 4 channels, each of which has it's own
 * Digital-to-Analog Converter (DAC). The output of the 4 DACs go into a mixer, which adds them into
 * two analog outputs based on NR51, one for left and one for right. Each of the two stereo outputs
 * from the Mixer have their volume scaled based twice, once from NR50 and once from the voumne knob
 * on the gameboy. Each of the two outputs then pass through a High-pass filter, and then sent to the
 * speaker. The real APU is driven off of T-Cycles, however my emulator is based on M-cycles. I will
 * need to see how that affects the implementation.
 *
 * The docs say that the APU is a bunch of counters. There is one main counter for the APU as a
 * whole, the DIV-APU. This increases whenever the timer's DIV's bit 4 goes from high to low, to keep
 * a 512 Hz pace. But each of the channels have their own timers.
 *
 * Each channel has a set of components that control different parts of the sound generation. Each
 * channel has a period counter and a length timer. Channels 1 2 and 4 contain an envelope. Only
 * channel 1 has a sweep timer. The length, sweep, and envelope timers all fire when the div-apu hits
 * a certain number of ticks. The components are differentiated as either a counter if it is tied to
 * the system clock, or a timer if it is driven off of DIV-APU events.
 *
 * As the DIV-APU increments at 512 hz, the timers are triggered at either 256, 128, or 64 hz.
 * All of the components are timers except for each channel's Period Counter.
 */

mod components;
mod noise;
mod pulse;
mod wave;

use std::{
    hash::{BuildHasher, Hasher, RandomState},
    ops::Div,
};

use noise::NoiseChannel;
use pulse::PulseChannel;
use wave::WaveChannel;

pub struct APU {
    nr52: u8,
    nr51: u8,
    nr50: u8,
    channel1: PulseChannel,
    channel2: PulseChannel,
    channel3: WaveChannel,
    channel4: NoiseChannel,

    div_apu: u32,
    timer_div_last: u8,

    /// The host's playback rate in hz. The APU's output changes every M cycle, which is 1+ million
    /// times per second. So we just use whatever sample rate is asked for since that is too many
    /// to actually use
    cycles_per_sample: f32,
    sample_timer: u32,
    pub samples: Vec<f32>,
}

const M_CYCLES_PER_SECOND: f32 = 1_048_576.0;

impl APU {
    pub fn new(sample_rate: u32) -> Self {
        APU {
            channel1: PulseChannel::new_ch1(),
            channel2: PulseChannel::new_ch2(),
            channel3: WaveChannel::new(),
            channel4: NoiseChannel::new(),
            nr52: 0x00,
            nr51: 0x00,
            nr50: 0x00,

            div_apu: 0,
            timer_div_last: 0,

            cycles_per_sample: M_CYCLES_PER_SECOND.div(sample_rate as f32),
            sample_timer: 0,
            samples: Vec::new(),
        }
    }

    pub fn tick(&mut self, timer_div: u8) {
        // We need to take a sample every M_CYCLES_PER_SECOND / sample_rate to resample for
        // the actual device's rate
        self.sample_timer += 1;
        if self.sample_timer as f32 >= self.cycles_per_sample {
            self.sample_timer = 0;
            self.sample();
        }

        // Have to tick periods before anything else, as they always run each M cycle
        self.channel1.tick_period();
        self.channel2.tick_period();

        // channel 3 actually ticks twice as fast as the pulse channesl
        self.channel3.tick_period();
        self.channel3.tick_period();

        // Let the channel handle its specialized period tick
        self.channel4.tick_period();

        // increment div_apu when bit 4 of timer_div goes from 1 to 0
        // I think since the timer is kind of the driver, the div_apu increment should be handled
        // first before the rest of the tick.
        let timer_div_last = self.timer_div_last;
        self.timer_div_last = timer_div;
        if timer_div_last & 0b0001_0000 > 0 && timer_div & 0b0001_0000 == 0 {
            self.div_apu += 1;
        } else {
            // work here is done, we only actually do the rest of this when div_apu ticks
            return;
        }

        // If nr52 is off, we don't do anything else. The div apu tick still has to happen
        // so it has to be after the div apu increment
        if self.nr52 & 0b1000_0000 == 0 {
            return;
        }

        if self.div_apu % 8 == 0 {
            self.channel1.tick_envelope();
            self.channel2.tick_envelope();
            self.channel4.tick_envelope();
        }

        if self.div_apu % 2 == 0 {
            self.channel1.tick_length();
            self.channel2.tick_length();
            self.channel3.tick_length();
            self.channel4.tick_length();
        }

        if self.div_apu % 4 == 0 {
            self.channel1.tick_sweep();
        }
    }

    pub fn write_byte(&mut self, address: u16, value: u8) {
        if self.nr52 & 0b1000_0000 == 0 && address < 0xFF24 {
            // If audio is off, writes here are ignored, but wave_ram is still accissible
            return;
        }
        match address {
            0xFF26 => {
                self.nr52 = value & 0b1000_0000; // Only bit 7 can be set

                // Reset these on write so subsequent ticks can do stuff still
                if self.nr52 & 0b1000_0000 == 0 {
                    self.channel1.reset();
                    self.channel2.reset();
                    self.channel3.reset();
                    self.channel4.reset();
                }
            }
            0xFF25 => self.nr51 = value,
            0xFF24 => self.nr50 = value,
            0xFF10..=0xFF14 => self.channel1.write_byte(address - 0xFF10, value),
            0xFF15..=0xFF19 => self.channel2.write_byte(address - 0xFF15, value),
            0xFF1A..=0xFF1E => self.channel3.write_byte(address - 0xFF1A, value),
            0xFF1F..=0xFF23 => self.channel4.write_byte(address - 0xFF1F, value),
            0xFF30..=0xFF3F => self.channel3.wave_ram[(address - 0xFF30) as usize] = value,
            _ => panic!("Invalid APU write address: {:X}", address),
        }
    }

    pub fn read_byte(&self, address: u16) -> u8 {
        match address {
            0xFF26 => {
                let mut nr52 = self.nr52 | 0b0111_0000;
                if self.channel1.enabled {
                    nr52 |= 0b1
                }
                if self.channel2.enabled {
                    nr52 |= 0b10
                }
                if self.channel3.enabled {
                    nr52 |= 0b100
                }
                if self.channel4.enabled {
                    nr52 |= 0b1000
                }

                nr52
            }
            0xFF25 => self.nr51,
            0xFF24 => self.nr50,
            0xFF1B => 0xFF, // nr31 is write-only, return 0xFF
            0xFF20 => 0xFF, // nr41 is write-only, return 0xFF
            0xFF10..=0xFF14 => self.channel1.read_byte(address - 0xFF10),
            0xFF15..=0xFF19 => self.channel2.read_byte(address - 0xFF15),
            0xFF1A..=0xFF1E => self.channel3.read_byte(address - 0xFF1A),
            0xFF1F..=0xFF23 => self.channel4.read_byte(address - 0xFF1F),
            0xFF30..=0xFF3F => self.channel3.wave_ram[(address - 0xFF30) as usize],
            _ => panic!("Invalid APU read address: {:X}", address),
        }
    }

    /// Push two samples onto the queue, one for the left channel and one for the right channel
    fn sample(&mut self) {
        let ch1_sample = self.channel1.sample() as f32;
        let ch2_sample = self.channel2.sample() as f32;
        let ch3_sample = self.channel3.sample() as f32;
        let ch4_sample = self.channel4.sample() as f32;

        // Mixer
        let mut left_sample = 0.0;
        let mut right_sample = 0.0;
        if self.nr51 & 0b1000_0000 > 0 {
            left_sample += ch4_sample;
        }
        if self.nr51 & 0b0100_0000 > 0 {
            left_sample += ch3_sample;
        }
        if self.nr51 & 0b0010_0000 > 0 {
            left_sample += ch2_sample;
        }
        if self.nr51 & 0b0001_0000 > 0 {
            left_sample += ch1_sample;
        }
        if self.nr51 & 0b0000_1000 > 0 {
            right_sample += ch4_sample;
        }
        if self.nr51 & 0b0000_0100 > 0 {
            right_sample += ch3_sample;
        }
        if self.nr51 & 0b0000_0010 > 0 {
            right_sample += ch2_sample;
        }
        if self.nr51 & 0b0000_0001 > 0 {
            right_sample += ch1_sample;
        }

        let left_volume = (self.nr50 & 0b0111_0000) >> 4;
        let right_volume = self.nr50 & 0b111;

        // Volume is 0-7, but 0 doesn't turn it off.
        // So instead of dividing by 7, add 1 and divide by 8.
        // So the scale is between 1/8 and 1
        let left_volume_scale = (left_volume as f32 + 1.0) / 8.0;
        let right_volume_scale = (right_volume as f32 + 1.0) / 8.0;

        // Since we added 4 channels together, scale them by 0.25 to keep within the 0-1
        left_sample = left_sample * left_volume_scale * 0.25;
        right_sample = right_sample * right_volume_scale * 0.25;

        self.samples.push(left_sample);
        self.samples.push(right_sample);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_read_nr10() {
        let mut apu = APU::new(48_000);

        apu.channel1.nrx0 = 0;
        assert_eq!(apu.read_byte(0xFF10), 0b1000_0000);

        apu.channel1.nrx0 = 0xFF;
        assert_eq!(apu.read_byte(0xFF10), 0xFF);
    }

    #[test]
    fn test_read_nr11() {
        let mut apu = APU::new(48_000);

        apu.channel1.nrx1 = 0;
        assert_eq!(apu.read_byte(0xFF11), 0b0011_1111);

        apu.channel1.nrx1 = 0xFF;
        assert_eq!(apu.read_byte(0xFF11), 0xFF);
    }

    #[test]
    fn test_read_nr12() {
        let mut apu = APU::new(48_000);

        apu.channel1.nrx2 = 0;
        assert_eq!(apu.read_byte(0xFF12), 0);

        apu.channel1.nrx2 = 0xFF;
        assert_eq!(apu.read_byte(0xFF12), 0b1111_1111);
    }

    #[test]
    fn test_read_nr13() {
        let mut apu = APU::new(48_000);

        apu.channel1.nrx3 = 0;
        assert_eq!(apu.read_byte(0xFF13), 0xFF);

        apu.channel1.nrx3 = 0xFF;
        assert_eq!(apu.read_byte(0xFF13), 0xFF);
    }

    #[test]
    fn test_read_n1x4() {
        let mut apu = APU::new(48_000);

        apu.channel1.nrx4 = 0;
        assert_eq!(apu.read_byte(0xFF14), 0b1011_1111);

        apu.channel1.nrx4 = 0xFF;
        assert_eq!(apu.read_byte(0xFF14), 0xFF);
    }

    #[test]
    fn test_read_nr21() {
        let mut apu = APU::new(48_000);

        apu.channel2.nrx1 = 0;
        assert_eq!(apu.read_byte(0xFF16), 0b0011_1111);

        apu.channel2.nrx1 = 0xFF;
        assert_eq!(apu.read_byte(0xFF16), 0xFF);
    }

    #[test]
    fn test_read_nr22() {
        let mut apu = APU::new(48_000);

        apu.channel2.nrx2 = 0;
        assert_eq!(apu.read_byte(0xFF17), 0);

        apu.channel2.nrx2 = 0xFF;
        assert_eq!(apu.read_byte(0xFF17), 0b1111_1111);
    }

    #[test]
    fn test_read_nr23() {
        let mut apu = APU::new(48_000);

        apu.channel2.nrx3 = 0;
        assert_eq!(apu.read_byte(0xFF18), 0xFF);

        apu.channel2.nrx3 = 0xFF;
        assert_eq!(apu.read_byte(0xFF13), 0xFF);
    }

    #[test]
    fn test_read_nr24() {
        let mut apu = APU::new(48_000);

        apu.channel2.nrx4 = 0;
        assert_eq!(apu.read_byte(0xFF19), 0b1011_1111);

        apu.channel2.nrx4 = 0xFF;
        assert_eq!(apu.read_byte(0xFF19), 0xFF);
    }

    #[test]
    fn test_read_nr30() {
        let mut apu = APU::new(48_000);

        apu.channel3.nrx0 = 0;
        assert_eq!(apu.read_byte(0xFF1A), 0b0111_1111);

        apu.channel3.nrx0 = 0xFF;
        assert_eq!(apu.read_byte(0xFF1A), 0xFF);
    }

    #[test]
    fn test_read_nr31() {
        let mut apu = APU::new(48_000);

        apu.channel3.nrx1 = 0;
        assert_eq!(apu.read_byte(0xFF1B), 0xFF);

        apu.channel3.nrx1 = 0xFF;
        assert_eq!(apu.read_byte(0xFF1B), 0xFF);
    }

    #[test]
    fn test_read_nr32() {
        let mut apu = APU::new(48_000);

        apu.channel3.nrx2 = 0;
        assert_eq!(apu.read_byte(0xFF1C), 0b1001_1111);

        apu.channel3.nrx2 = 0xFF;
        assert_eq!(apu.read_byte(0xFF1C), 0xFF);
    }

    #[test]
    fn test_read_nr33() {
        let mut apu = APU::new(48_000);

        apu.channel3.nrx3 = 0;
        assert_eq!(apu.read_byte(0xFF1D), 0xFF);

        apu.channel3.nrx3 = 0xFF;
        assert_eq!(apu.read_byte(0xFF1D), 0xFF);
    }

    #[test]
    fn test_read_nr34() {
        let mut apu = APU::new(48_000);

        apu.channel3.nrx4 = 0;
        assert_eq!(apu.read_byte(0xFF1E), 0b1011_1111);

        apu.channel3.nrx4 = 0xFF;
        assert_eq!(apu.read_byte(0xFF1E), 0xFF);
    }

    #[test]
    fn test_read_nr41() {
        let mut apu = APU::new(48_000);

        apu.channel4.nrx1 = 0;
        assert_eq!(apu.read_byte(0xFF20), 0xFF);

        apu.channel4.nrx1 = 0xFF;
        assert_eq!(apu.read_byte(0xFF20), 0xFF);
    }

    #[test]
    fn test_read_nr42() {
        let mut apu = APU::new(48_000);

        apu.channel4.nrx2 = 0;
        assert_eq!(apu.read_byte(0xFF21), 0);

        apu.channel4.nrx2 = 0xFF;
        assert_eq!(apu.read_byte(0xFF21), 0b1111_1111);
    }

    #[test]
    fn test_read_nr43() {
        let mut apu = APU::new(48_000);

        apu.channel4.nrx3 = 0;
        assert_eq!(apu.read_byte(0xFF22), 0);

        apu.channel4.nrx3 = 0xFF;
        assert_eq!(apu.read_byte(0xFF22), 0xFF);
    }

    #[test]
    fn test_read_nr44() {
        let mut apu = APU::new(48_000);

        apu.channel4.nrx4 = 0;
        assert_eq!(apu.read_byte(0xFF23), 0b1011_1111);

        apu.channel4.nrx4 = 0xFF;
        assert_eq!(apu.read_byte(0xFF23), 0xFF);
    }

    #[test]
    fn test_read_nr52_channel_enabled() {
        let mut apu = APU::new(48_000);

        apu.write_byte(0xFF26, 0);

        assert_eq!(apu.read_byte(0xFF26), 0b0111_0000);

        apu.channel1.enabled = true;
        assert_eq!(apu.read_byte(0xFF26), 0b0111_0001);

        apu.channel2.enabled = true;
        assert_eq!(apu.read_byte(0xFF26), 0b0111_0011);

        apu.channel3.enabled = true;
        assert_eq!(apu.read_byte(0xFF26), 0b0111_0111);

        apu.channel4.enabled = true;
        assert_eq!(apu.read_byte(0xFF26), 0b0111_1111);
    }

    #[test]
    fn test_nr51() {
        let mut apu = APU::new(48_000);

        apu.write_byte(0xFF25, 0);
        assert_eq!(apu.read_byte(0xFF25), 0);

        apu.write_byte(0xFF25, 0xAA);
        assert_eq!(apu.read_byte(0xFF25), 0xAA);

        apu.write_byte(0xFF25, 0xFF);
        assert_eq!(apu.read_byte(0xFF25), 0xFF);
    }

    #[test]
    fn test_nr50() {
        let mut apu = APU::new(48_000);

        apu.write_byte(0xFF24, 0);
        assert_eq!(apu.read_byte(0xFF24), 0);

        apu.write_byte(0xFF24, 0xAA);
        assert_eq!(apu.read_byte(0xFF24), 0xAA);

        apu.write_byte(0xFF24, 0xFF);
        assert_eq!(apu.read_byte(0xFF24), 0xFF);
    }
}
