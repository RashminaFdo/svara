use std::sync::atomic::{AtomicBool, Ordering};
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
const NUM_BUFFERS: usize = 4;
const BUFFER_SAMPLES: usize = 1_600; // 100ms per buffer at 16kHz

pub struct AudioRecorder {
    stop_flag: Arc<AtomicBool>,
    samples: Arc<Mutex<Vec<i16>>>,
    worker: Option<JoinHandle<Result<(), String>>>,
}

impl AudioRecorder {
    pub fn start() -> Result<Self, String> {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let samples = Arc::new(Mutex::new(Vec::<i16>::with_capacity(SAMPLE_RATE as usize * 8)));

        let stop_clone = Arc::clone(&stop_flag);
        let samples_clone = Arc::clone(&samples);

        let (tx, rx) = std::sync::mpsc::channel::<Result<(), String>>();

        let worker = thread::spawn(move || {
            let result = record_loop(stop_clone, samples_clone, tx);
            result
        });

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
                Ok(Err(e)) => return Err(e),
                Err(_) => return Err("Audio capture thread panicked".to_string()),
            }
        }

        let pcm = {
            let mut guard = self.samples.lock().map_err(|_| "Audio lock poisoned")?;
            std::mem::take(&mut *guard)
        };

        let duration_secs = pcm.len() as f32 / SAMPLE_RATE as f32;
        let rms = compute_rms(&pcm);
        let wav = encode_wav(&pcm);
        Ok((wav, duration_secs, rms))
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
        waveInOpen(
            &mut hwi,
            WAVE_MAPPER,
            &format,
            0,
            0,
            CALLBACK_NULL,
        )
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

    // Poll buffers at 15ms cadence — tiny CPU, instant stop latency
    while !stop_flag.load(Ordering::Relaxed) {
        let mut collected = false;
        for (idx, hdr) in headers.iter_mut().enumerate() {
            if (hdr.dwFlags & WHDR_DONE) != 0 {
                let n_samples = (hdr.dwBytesRecorded / 2) as usize;
                if n_samples > 0 {
                    if let Ok(mut out) = samples_out.lock() {
                        out.extend_from_slice(&buffers[idx][..n_samples.min(BUFFER_SAMPLES)]);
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
            thread::sleep(Duration::from_millis(15));
        }
    }

    // Stop & flush any partially recorded buffer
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
    buf.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    buf.extend_from_slice(&1u16.to_le_bytes()); // PCM format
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

/// Synthesizes and plays a very subtle, pleasant chime without external audio files.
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
            // Smooth Hann-like fade in/out envelope
            let env = (std::f32::consts::PI * t).sin();
            phase += 2.0 * std::f32::consts::PI * freq / sr as f32;
            let sample = (phase.sin() * env * 0.14 * 32767.0) as i16;
            pcm.push(sample);
        }
        let wav = encode_wav(&pcm);
        unsafe {
            // Play synchronously inside this short-lived thread so the buffer stays alive until finished
            PlaySoundW(
                wav.as_ptr() as *const u16,
                std::ptr::null_mut(),
                SND_MEMORY | SND_NODEFAULT,
            );
        }
        let _ = SND_ASYNC;
    });
}
