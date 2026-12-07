use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use windows_sys::Win32::Media::Audio::{
    waveInAddBuffer, waveInClose, waveInOpen, waveInPrepareHeader, waveInReset, waveInStart,
    waveInStop, waveInUnprepareHeader, PlaySoundW, CALLBACK_NULL, HWAVEIN, SND_ASYNC, SND_MEMORY,
    SND_NODEFAULT, WAVEFORMATEX, WAVEHDR, WAVE_FORMAT_PCM, WAVE_MAPPER, WHDR_DONE,
};

const SAMPLE_RATE: u32 = 16_000;
const CHANNELS: u16 = 1;
const BITS_PER_SAMPLE: u16 = 16;
// 20ms buffers at 16kHz -> ultra-responsive real-time voice reactivity for the Liquid Glass AI orb!
const NUM_BUFFERS: usize = 8;
const BUFFER_SAMPLES: usize = 320;

pub const NUM_BANDS: usize = 7;

// Live lock-free audio metering read by the 60fps overlay
static LIVE_LEVEL_BITS: AtomicU32 = AtomicU32::new(0);
static LIVE_BANDS_BITS: [AtomicU32; NUM_BANDS] = [
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
];

/// Returns live normalized voice volume in `[0.0, 1.0]`.
pub fn live_volume() -> f32 {
    f32::from_bits(LIVE_LEVEL_BITS.load(Ordering::Relaxed))
}

/// Returns 7 live frequency/energy bands in `[0.0, 1.0]` for the reactive AI waveform.
pub fn live_bands() -> [f32; NUM_BANDS] {
    let mut out = [0.0f32; NUM_BANDS];
    for i in 0..NUM_BANDS {
        out[i] = f32::from_bits(LIVE_BANDS_BITS[i].load(Ordering::Relaxed));
    }
    out
}

pub fn reset_live_meters() {
    LIVE_LEVEL_BITS.store(0.0f32.to_bits(), Ordering::Relaxed);
    for b in &LIVE_BANDS_BITS {
        b.store(0.0f32.to_bits(), Ordering::Relaxed);
    }
}

pub struct AudioRecorder {
    stop_flag: Arc<AtomicBool>,
    samples: Arc<Mutex<Vec<i16>>>,
    worker: Option<JoinHandle<Result<(), String>>>,
}

impl AudioRecorder {
    pub fn start() -> Result<Self, String> {
        reset_live_meters();
        let stop_flag = Arc::new(AtomicBool::new(false));
        let samples = Arc::new(Mutex::new(Vec::<i16>::with_capacity(SAMPLE_RATE as usize * 8)));

        let stop_clone = Arc::clone(&stop_flag);
        let samples_clone = Arc::clone(&samples);

        let (tx, rx) = std::sync::mpsc::channel::<Result<(), String>>();

        let worker = thread::spawn(move || record_loop(stop_clone, samples_clone, tx));

        match rx.recv_timeout(Duration::from_secs(2)) {
            Ok(Ok(())) => Ok(Self {
                stop_flag,
                samples,
                worker: Some(worker),
            }),
            Ok(Err(e)) => {
                let _ = worker.join();
                Err(e)
            }
            Err(_) => {
                stop_flag.store(true, Ordering::SeqCst);
                let _ = worker.join();
                Err("Timed out opening microphone".to_string())
            }
        }
    }

    /// Stops recording and returns `(wav_bytes, duration_secs, rms_level)`.
    pub fn stop(mut self) -> Result<(Vec<u8>, f32, f32), String> {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(handle) = self.worker.take() {
            match handle.join() {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    reset_live_meters();
                    return Err(e);
                }
                Err(_) => {
                    reset_live_meters();
                    return Err("Audio capture thread panicked".to_string());
                }
            }
        }
        reset_live_meters();

        let pcm = {
            let mut guard = self.samples.lock().map_err(|_| "Audio lock poisoned")?;
            std::mem::take(&mut *guard)
        };

        let duration_secs = pcm.len() as f32 / SAMPLE_RATE as f32;
        let rms = compute_rms(&pcm);
        let trimmed = trim_silence(&pcm);
        let wav = encode_wav(trimmed);
        Ok((wav, duration_secs, rms))
    }
}

/// Strips dead silence from the start and end (keeping 120ms padding) so cloud uploads are tiny & fast.
fn trim_silence(samples: &[i16]) -> &[i16] {
    if samples.len() < 3200 {
        return samples;
    }
    const THRESH: i16 = 380;
    const PAD: usize = 1920; // 120ms at 16kHz
    let first = samples.iter().position(|&s| s.abs() > THRESH).unwrap_or(0);
    let last = samples
        .iter()
        .rposition(|&s| s.abs() > THRESH)
        .unwrap_or(samples.len() - 1);
    let start = first.saturating_sub(PAD);
    let end = (last + PAD).min(samples.len());
    if end > start {
        &samples[start..end]
    } else {
        samples
    }
}

fn record_loop(
    stop_flag: Arc<AtomicBool>,
    samples_out: Arc<Mutex<Vec<i16>>>,
    ready_tx: std::sync::mpsc::Sender<Result<(), String>>,
) -> Result<(), String> {
    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: CHANNELS,
        nSamplesPerSec: SAMPLE_RATE,
        nAvgBytesPerSec: SAMPLE_RATE * (CHANNELS as u32) * (BITS_PER_SAMPLE as u32 / 8),
        nBlockAlign: CHANNELS * (BITS_PER_SAMPLE / 8),
        wBitsPerSample: BITS_PER_SAMPLE,
        cbSize: 0,
    };

    let mut hwi: HWAVEIN = std::ptr::null_mut();
    let open_res = unsafe {
        waveInOpen(&mut hwi, WAVE_MAPPER, &format, 0, 0, CALLBACK_NULL)
    };
    if open_res != 0 {
        let err = format!("Could not open microphone (waveInOpen error {open_res})");
        let _ = ready_tx.send(Err(err.clone()));
        return Err(err);
    }

    let mut buffers: Vec<Vec<i16>> = (0..NUM_BUFFERS)
        .map(|_| vec![0i16; BUFFER_SAMPLES])
        .collect();
    let mut headers: Vec<WAVEHDR> = buffers
        .iter_mut()
        .map(|buf| WAVEHDR {
            lpData: buf.as_mut_ptr() as *mut u8,
            dwBufferLength: (buf.len() * 2) as u32,
            dwBytesRecorded: 0,
            dwUser: 0,
            dwFlags: 0,
            dwLoops: 0,
            lpNext: std::ptr::null_mut(),
            reserved: 0,
        })
        .collect();

    unsafe {
        for hdr in &mut headers {
            waveInPrepareHeader(hwi, hdr, std::mem::size_of::<WAVEHDR>() as u32);
            waveInAddBuffer(hwi, hdr, std::mem::size_of::<WAVEHDR>() as u32);
        }
        let start_res = waveInStart(hwi);
        if start_res != 0 {
            waveInReset(hwi);
            for hdr in &mut headers {
                waveInUnprepareHeader(hwi, hdr, std::mem::size_of::<WAVEHDR>() as u32);
            }
            waveInClose(hwi);
            let err = format!("waveInStart failed ({start_res})");
            let _ = ready_tx.send(Err(err.clone()));
            return Err(err);
        }
    }

    let _ = ready_tx.send(Ok(()));

    // Poll at 8ms cadence for snappy 20ms live audio frames
    while !stop_flag.load(Ordering::Relaxed) {
        let mut collected = false;
        for (idx, hdr) in headers.iter_mut().enumerate() {
            if (hdr.dwFlags & WHDR_DONE) != 0 {
                let n_samples = (hdr.dwBytesRecorded / 2) as usize;
                if n_samples > 0 {
                    let slice = &buffers[idx][..n_samples.min(BUFFER_SAMPLES)];
                    update_live_meters(slice);
                    if let Ok(mut out) = samples_out.lock() {
                        out.extend_from_slice(slice);
                    }
                }
                hdr.dwBytesRecorded = 0;
                unsafe {
                    waveInAddBuffer(hwi, hdr, std::mem::size_of::<WAVEHDR>() as u32);
                }
                collected = true;
            }
        }
        if !collected {
            thread::sleep(Duration::from_millis(8));
        }
    }

    unsafe {
        waveInStop(hwi);
        waveInReset(hwi);
    }

    for (idx, hdr) in headers.iter_mut().enumerate() {
        let n_samples = (hdr.dwBytesRecorded / 2) as usize;
        if n_samples > 0 {
            if let Ok(mut out) = samples_out.lock() {
                out.extend_from_slice(&buffers[idx][..n_samples.min(BUFFER_SAMPLES)]);
            }
        }
        unsafe {
            waveInUnprepareHeader(hwi, hdr, std::mem::size_of::<WAVEHDR>() as u32);
        }
    }

    unsafe {
        waveInClose(hwi);
    }

    Ok(())
}

/// Computes instantaneous RMS volume and 7 voice-frequency Goertzel bands (180Hz..3600Hz)
/// so the Liquid Glass AI visualizer reacts dynamically to pitch AND loudness!
fn update_live_meters(samples: &[i16]) {
    if samples.is_empty() {
        return;
    }

    let rms = compute_rms(samples);
    // Responsive curve: quiet speech ~0.18, normal speech ~0.55, loud speech -> 1.0
    let norm_level = ((rms * 6.5).powf(0.62)).clamp(0.0, 1.0);
    LIVE_LEVEL_BITS.store(norm_level.to_bits(), Ordering::Relaxed);

    // 7 vocal formants / speech frequency centers (Hz)
    const FREQS: [f32; NUM_BANDS] = [190.0, 340.0, 580.0, 950.0, 1450.0, 2200.0, 3200.0];
    let n = samples.len() as f32;
    let sr = SAMPLE_RATE as f32;

    for (band_idx, &freq) in FREQS.iter().enumerate() {
        let omega = 2.0 * std::f32::consts::PI * freq / sr;
        let coeff = 2.0 * omega.cos();
        let mut s_prev = 0.0f32;
        let mut s_prev2 = 0.0f32;
        for &raw in samples {
            let x = raw as f32 / 32768.0;
            let s = x + coeff * s_prev - s_prev2;
            s_prev2 = s_prev;
            s_prev = s;
        }
        let power = (s_prev2 * s_prev2 + s_prev * s_prev - coeff * s_prev * s_prev2).max(0.0);
        let mag = (power.sqrt() / (n * 0.35)).powf(0.62);
        // Blend slightly with overall volume so loud speech drives every bar higher
        let val = (mag * 0.72 + norm_level * 0.45).clamp(0.0, 1.0);
        LIVE_BANDS_BITS[band_idx].store(val.to_bits(), Ordering::Relaxed);
    }
}

fn compute_rms(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples
        .iter()
        .map(|&s| {
            let v = s as f64 / 32768.0;
            v * v
        })
        .sum();
    (sum_sq / samples.len() as f64).sqrt() as f32
}

fn encode_wav(samples: &[i16]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let file_len = 36 + data_len;
    let mut buf = Vec::with_capacity(44 + data_len as usize);

    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&file_len.to_le_bytes());
    buf.extend_from_slice(b"WAVE");
    buf.extend_from_slice(b"fmt ");
    buf.extend_from_slice(&16u32.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&CHANNELS.to_le_bytes());
    buf.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    let byte_rate = SAMPLE_RATE * (CHANNELS as u32) * (BITS_PER_SAMPLE as u32 / 8);
    buf.extend_from_slice(&byte_rate.to_le_bytes());
    let block_align = CHANNELS * (BITS_PER_SAMPLE / 8);
    buf.extend_from_slice(&block_align.to_le_bytes());
    buf.extend_from_slice(&BITS_PER_SAMPLE.to_le_bytes());
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_len.to_le_bytes());

    for &s in samples {
        buf.extend_from_slice(&s.to_le_bytes());
    }
    buf
}

pub fn play_chime_start() {
    play_tone_async(660.0, 880.0, 70);
}

pub fn play_chime_stop() {
    play_tone_async(587.0, 440.0, 65);
}

pub fn play_chime_error() {
    play_tone_async(300.0, 220.0, 120);
}

fn play_tone_async(freq_start: f32, freq_end: f32, duration_ms: u32) {
    thread::spawn(move || {
        let sr = 16_000usize;
        let total = (sr * duration_ms as usize) / 1000;
        let mut pcm = Vec::with_capacity(total);
        let mut phase = 0.0f32;
        for i in 0..total {
            let t = i as f32 / total as f32;
            let freq = freq_start + (freq_end - freq_start) * t;
            let env = (std::f32::consts::PI * t).sin();
            phase += 2.0 * std::f32::consts::PI * freq / sr as f32;
            let sample = (phase.sin() * env * 0.14 * 32767.0) as i16;
            pcm.push(sample);
        }
        let wav = encode_wav(&pcm);
        unsafe {
            PlaySoundW(
                wav.as_ptr() as *const u16,
                std::ptr::null_mut(),
                SND_MEMORY | SND_NODEFAULT,
            );
        }
        let _ = SND_ASYNC;
    });
}
