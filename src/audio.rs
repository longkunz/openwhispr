use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU32, Ordering},
};

use cpal::{
    FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use tokio::sync::mpsc;

use crate::protocol::SAMPLE_RATE;

pub const CAPTURE_ERROR: &str = "Mất kết nối với micrô hoặc không thu kịp âm thanh.";

pub fn microphones() -> Vec<String> {
    let mut names: Vec<_> = cpal::default_host()
        .input_devices()
        .into_iter()
        .flatten()
        .filter_map(|device| device.name().ok())
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

pub struct Recorder {
    stream: Option<Stream>,
    name: String,
    rate: u32,
    capture: Arc<Mutex<Option<Capture>>>,
    healthy: Arc<AtomicBool>,
    level: Arc<AtomicU32>,
}

struct Capture {
    samples: mpsc::Sender<Vec<i16>>,
    failed: Arc<AtomicBool>,
    resampler: Resampler,
}

impl Default for Recorder {
    fn default() -> Self {
        Self {
            stream: None,
            name: String::new(),
            rate: 0,
            capture: Arc::new(Mutex::new(None)),
            healthy: Arc::new(AtomicBool::new(true)),
            level: Arc::new(AtomicU32::new(0)),
        }
    }
}

impl Recorder {
    pub fn start(
        &mut self,
        microphone: &str,
        samples: mpsc::Sender<Vec<i16>>,
        failed: Arc<AtomicBool>,
    ) -> Result<(), String> {
        // The default device can change while a warm stream is open. Resolve it again
        // whenever a capture starts to follow the Windows default.
        let host = cpal::default_host();
        let device = if microphone.is_empty() {
            host.default_input_device()
        } else {
            host.input_devices().ok().and_then(|mut devices| {
                devices.find(|device| device.name().is_ok_and(|name| name == microphone))
            })
        }
        .ok_or("Không tìm thấy micrô đã chọn.")?;
        let name = device.name().map_err(|_| "Không nhận diện được micrô.")?;
        if self.stream.is_none() || self.name != name || !self.healthy.load(Ordering::Relaxed) {
            self.close();
            let config = device
                .default_input_config()
                .map_err(|_| "Không đọc được cấu hình micrô.")?;
            let format = config.sample_format();
            let config: StreamConfig = config.into();
            self.rate = config.sample_rate.0;
            self.healthy.store(true, Ordering::Relaxed);
            let stream = match format {
                SampleFormat::I8 => self.build::<i8>(&device, &config),
                SampleFormat::I16 => self.build::<i16>(&device, &config),
                SampleFormat::I24 => self.build::<cpal::I24>(&device, &config),
                SampleFormat::I32 => self.build::<i32>(&device, &config),
                SampleFormat::I64 => self.build::<i64>(&device, &config),
                SampleFormat::U8 => self.build::<u8>(&device, &config),
                SampleFormat::U16 => self.build::<u16>(&device, &config),
                SampleFormat::U32 => self.build::<u32>(&device, &config),
                SampleFormat::U64 => self.build::<u64>(&device, &config),
                SampleFormat::F32 => self.build::<f32>(&device, &config),
                SampleFormat::F64 => self.build::<f64>(&device, &config),
                _ => return Err("Định dạng âm thanh của micrô chưa được hỗ trợ.".into()),
            }
            .map_err(|_| "Không mở được micrô. Hãy kiểm tra quyền truy cập.")?;
            stream.play().map_err(|_| "Không bắt đầu được bản ghi.")?;
            self.name = name;
            self.stream = Some(stream);
        }
        *self.capture.lock().map_err(|_| CAPTURE_ERROR)? = Some(Capture {
            samples,
            failed,
            resampler: Resampler::new(self.rate),
        });
        Ok(())
    }

    pub fn detach(&mut self) {
        if let Ok(mut capture) = self.capture.lock() {
            *capture = None;
        }
        self.level.store(0, Ordering::Relaxed);
    }

    pub fn close(&mut self) {
        self.detach();
        self.stream = None;
    }

    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }

    fn build<T>(
        &self,
        device: &cpal::Device,
        config: &StreamConfig,
    ) -> Result<Stream, cpal::BuildStreamError>
    where
        T: SizedSample,
        f32: FromSample<T>,
    {
        let channels = usize::from(config.channels);
        let capture = self.capture.clone();
        let on_error = capture.clone();
        let health = self.healthy.clone();
        let level = self.level.clone();
        device.build_input_stream(
            config,
            move |samples: &[T], _| {
                let Ok(mut capture) = capture.lock() else {
                    return;
                };
                let Some(capture) = capture.as_mut() else {
                    return;
                };
                let mut mono = Vec::new();
                let mut sum = 0.0;
                for frame in samples.chunks_exact(channels) {
                    let mean = frame
                        .iter()
                        .map(|sample| sample.to_sample::<f32>())
                        .sum::<f32>()
                        / channels as f32;
                    capture.resampler.push(mean, &mut mono);
                    sum += mean * mean;
                }
                let rms = (sum / (samples.len() / channels).max(1) as f32).sqrt();
                level.store(rms.to_bits(), Ordering::Relaxed);
                if !mono.is_empty() && capture.samples.try_send(mono).is_err() {
                    capture.failed.store(true, Ordering::Relaxed);
                }
            },
            move |_| {
                health.store(false, Ordering::Relaxed);
                if let Ok(capture) = on_error.lock()
                    && let Some(capture) = capture.as_ref()
                {
                    capture.failed.store(true, Ordering::Relaxed);
                }
            },
            None,
        )
    }
}

/// Average the portion of each source sample that overlaps an output sample.
/// Keep the fractional remainder across audio callbacks.
struct Resampler {
    source_rate: u32,
    used: u32,
    sum: f32,
}

impl Resampler {
    fn new(source_rate: u32) -> Self {
        Self {
            source_rate,
            used: 0,
            sum: 0.0,
        }
    }

    fn push(&mut self, sample: f32, output: &mut Vec<i16>) {
        let mut remaining = SAMPLE_RATE;
        while remaining > 0 {
            let weight = remaining.min(self.source_rate - self.used);
            self.sum += sample * weight as f32;
            self.used += weight;
            remaining -= weight;
            if self.used == self.source_rate {
                let value = (self.sum / self.source_rate as f32).clamp(-1.0, 1.0);
                output.push(value.to_sample::<i16>());
                self.used = 0;
                self.sum = 0.0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_fractional_state_at_44100_hz() {
        let mut resampler = Resampler::new(44_100);
        let mut output = Vec::new();
        for block in [511, 2048, 41_541] {
            for _ in 0..block {
                resampler.push(0.25, &mut output);
            }
        }
        assert_eq!(output.len(), 16_000);
        assert!(output.iter().all(|&value| value == 8192));
    }
}
