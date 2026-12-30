use cpal::{
    FromSample, SampleFormat, SizedSample, Stream,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use std::{
    cell::RefCell,
    sync::{Arc, Mutex},
};
#[derive(Default)]
struct Buffer {
    data: Vec<f32>,
    level: f32,
    failed: bool,
}
type Shared = Arc<Mutex<Buffer>>;
thread_local! {
 static CAPTURE: RefCell<Option<(Stream,Shared)>>=const{RefCell::new(None)};
}
fn open<T: SizedSample + Copy>(
    device: &cpal::Device,
    format: &cpal::StreamConfig,
    buf: Shared,
) -> Result<Stream, cpal::BuildStreamError>
where
    f32: FromSample<T>,
{
    let channels = format.channels as usize;
    let cap = format.sample_rate.0 as usize * 120;
    let err = buf.clone();
    device.build_input_stream(
        format,
        move |input: &[T], _| {
            let Ok(mut state) = buf.lock() else { return };
            let mut peak = 0f32;
            for frame in input.chunks_exact(channels) {
                if state.data.len() >= cap {
                    break;
                }
                let v = frame.iter().map(|&x| f32::from_sample_(x)).sum::<f32>() / channels as f32;
                peak = peak.max(v.abs());
                state.data.push(v);
            }
            state.level = peak;
        },
        move |_| {
            if let Ok(mut s) = err.lock() {
                s.failed = true;
            }
        },
        None,
    )
}
pub fn start() -> i32 {
    let Some(device) = cpal::default_host().default_input_device() else {
        return -2;
    };
    let Ok(config) = device.default_input_config() else {
        return -2;
    };
    let rate = config.sample_rate().0;
    if !(8000..=192000).contains(&rate) || config.channels() == 0 {
        return -2;
    }
    let buf = Shared::default();
    let f = config.config();
    let stream = match config.sample_format() {
        SampleFormat::F32 => open::<f32>(&device, &f, buf.clone()),
        SampleFormat::I16 => open::<i16>(&device, &f, buf.clone()),
        SampleFormat::I32 => open::<i32>(&device, &f, buf.clone()),
        SampleFormat::U16 => open::<u16>(&device, &f, buf.clone()),
        _ => return -2,
    };
    let Ok(stream) = stream else { return -1 };
    if stream.play().is_err() {
        return -1;
    }
    CAPTURE.with(|c| *c.borrow_mut() = Some((stream, buf)));
    rate as i32
}
pub fn available() -> bool {
    cpal::default_host().default_input_device().is_some()
}
pub fn settings() {
    let _ = std::process::Command::new("explorer.exe")
        .arg("ms-settings:privacy-microphone")
        .spawn();
}
pub fn level() -> f32 {
    CAPTURE.with(|c| {
        c.borrow()
            .as_ref()
            .and_then(|(_, b)| b.lock().ok().map(|s| if s.failed { -1. } else { s.level }))
            .unwrap_or(-1.)
    })
}
pub fn samples(from: usize) -> Vec<f32> {
    CAPTURE.with(|c| {
        c.borrow()
            .as_ref()
            .and_then(|(_, b)| {
                b.lock()
                    .ok()
                    .map(|s| s.data.get(from..).unwrap_or_default().to_vec())
            })
            .unwrap_or_default()
    })
}
pub fn finish() -> Vec<f32> {
    CAPTURE.with(|c| {
        let Some((stream, buf)) = c.borrow_mut().take() else {
            return vec![];
        };
        drop(stream);
        let Ok(mut s) = buf.lock() else { return vec![] };
        std::mem::take(&mut s.data)
    })
}
pub fn decode_file(path: &std::path::Path) -> Option<(Vec<f32>, u32)> {
    let (x, rate) = cipetpet_native::read_wav(path).ok()?;
    (x.len() <= 600 * rate as usize && !x.is_empty()).then_some((x, rate))
}
