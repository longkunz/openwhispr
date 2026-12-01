use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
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

pub fn start(
    microphone: &str,
    tx: mpsc::Sender<Vec<i16>>,
    failed: Arc<AtomicBool>,
) -> Result<Stream, String> {
    let host = cpal::default_host();
    let device = if microphone.is_empty() {
        host.default_input_device()
    } else {
        host.input_devices()
            .ok()
            .and_then(|mut devices| devices.find(|d| d.name().is_ok_and(|n| n == microphone)))
    }
    .ok_or("Không tìm thấy micrô đã chọn.")?;
    let config = device
        .default_input_config()
        .map_err(|_| "Không đọc được cấu hình micrô.")?;
    let format = config.sample_format();
    let config = config.into();
    let stream = match format {
        SampleFormat::I8 => stream::<i8>(&device, &config, tx, failed),
        SampleFormat::I16 => stream::<i16>(&device, &config, tx, failed),
        SampleFormat::I24 => stream::<cpal::I24>(&device, &config, tx, failed),
        SampleFormat::I32 => stream::<i32>(&device, &config, tx, failed),
        SampleFormat::I64 => stream::<i64>(&device, &config, tx, failed),
        SampleFormat::U8 => stream::<u8>(&device, &config, tx, failed),
        SampleFormat::U16 => stream::<u16>(&device, &config, tx, failed),
        SampleFormat::U32 => stream::<u32>(&device, &config, tx, failed),
        SampleFormat::U64 => stream::<u64>(&device, &config, tx, failed),
        SampleFormat::F32 => stream::<f32>(&device, &config, tx, failed),
        SampleFormat::F64 => stream::<f64>(&device, &config, tx, failed),
        _ => return Err("Định dạng âm thanh của micrô chưa được hỗ trợ.".into()),
    }
    .map_err(|_| "Không mở được micrô. Hãy kiểm tra quyền truy cập.")?;
    stream.play().map_err(|_| "Không bắt đầu được bản ghi.")?;
    Ok(stream)
}

fn stream<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    tx: mpsc::Sender<Vec<i16>>,
    failed: Arc<AtomicBool>,
) -> Result<Stream, cpal::BuildStreamError>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels);
    let mut resampler = Resampler::new(config.sample_rate.0);
    let failed_callback = failed.clone();
    device.build_input_stream(
        config,
        move |samples: &[T], _| {
            let mut mono = Vec::new();
            for frame in samples.chunks_exact(channels) {
                let mean = frame
                    .iter()
                    .map(|sample| sample.to_sample::<f32>())
                    .sum::<f32>()
                    / channels as f32;
                resampler.push(mean, &mut mono);
            }
            if !mono.is_empty() && tx.try_send(mono).is_err() {
                failed_callback.store(true, Ordering::Relaxed);
            }
        },
        move |_| failed.store(true, Ordering::Relaxed),
        None,
    )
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
