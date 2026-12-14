//! Timeline audio track powered by `rodio`.
//! Loads WAV / MP3 / OGG / FLAC into memory, precomputes a peak waveform for
//! the timeline strip, and plays back in sync with animation frames.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::Instant;

use rodio::buffer::SamplesBuffer;
use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink, Source};

/// Waveform resolution in bins per second.
const WAVEFORM_BINS_PER_SEC: f64 = 120.0;
/// How far audio may drift from the animation before it is restarted in sync.
const MAX_DRIFT_SECS: f64 = 0.08;

/// Find a sprite's saved audio file: the stored path if it still exists,
/// otherwise a file of the same name next to the project.
pub fn resolve_audio_path(stored: &str, project: Option<&Path>) -> PathBuf {
    let p = PathBuf::from(stored);
    if p.exists() {
        return p;
    }
    if let (Some(dir), Some(name)) = (project.and_then(|pp| pp.parent()), p.file_name()) {
        let beside = dir.join(name);
        if beside.exists() {
            return beside;
        }
    }
    p
}

#[derive(Clone, Debug)]
pub struct AudioTrack {
    pub name: String,
    pub channels: u16,
    pub sample_rate: u32,
    /// Interleaved `f32` PCM samples (`-1.0..=1.0`).
    pub samples: Vec<f32>,
    /// Total duration in seconds.
    pub duration_secs: f64,
    /// Peak amplitude (`0.0..=1.0`) per time bin (`1 / WAVEFORM_BINS_PER_SEC` s).
    pub peaks: Vec<f32>,
}

impl AudioTrack {
    /// Load and decode an audio file (`.wav`, `.mp3`, `.ogg`, `.flac`) into memory.
    pub fn load(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path)
            .map_err(|e| format!("Failed to read audio file: {}", e))?;
        let decoder = Decoder::new(Cursor::new(bytes))
            .map_err(|e| format!("Unsupported or invalid audio file: {}", e))?;

        let channels = decoder.channels().max(1);
        let sample_rate = decoder.sample_rate().max(1);
        let samples: Vec<f32> = decoder.convert_samples::<f32>().collect();
        if samples.is_empty() {
            return Err("Audio file contains no samples".to_string());
        }

        let frames = samples.len() / (channels as usize);
        let duration_secs = frames as f64 / sample_rate as f64;

        // Precompute peak amplitude bins for fast timeline waveform drawing.
        let bin_count = ((duration_secs * WAVEFORM_BINS_PER_SEC).ceil() as usize).max(1);
        let frames_per_bin = (frames as f64 / bin_count as f64).max(1.0);
        let ch = channels as usize;
        let mut peaks = vec![0.0f32; bin_count];
        for (b, peak) in peaks.iter_mut().enumerate() {
            let f0 = (b as f64 * frames_per_bin) as usize;
            let f1 = (((b + 1) as f64 * frames_per_bin) as usize).min(frames);
            let mut max_amp = 0.0f32;
            for fi in f0..f1 {
                let base = fi * ch;
                for c in 0..ch {
                    if let Some(&s) = samples.get(base + c) {
                        let a = s.abs();
                        if a > max_amp {
                            max_amp = a;
                        }
                    }
                }
            }
            *peak = max_amp.min(1.0);
        }

        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "audio".to_string());

        Ok(Self {
            name,
            channels,
            sample_rate,
            samples,
            duration_secs,
            peaks,
        })
    }

    /// Peak amplitude (`0.0..=1.0`) across the time range `[t0_secs, t1_secs]`.
    pub fn peak_in_range(&self, t0_secs: f64, t1_secs: f64) -> f32 {
        if self.peaks.is_empty() || t1_secs <= 0.0 || t0_secs >= self.duration_secs {
            return 0.0;
        }
        let i0 = ((t0_secs.max(0.0) * WAVEFORM_BINS_PER_SEC).floor() as usize)
            .min(self.peaks.len() - 1);
        let i1 = ((t1_secs.max(t0_secs) * WAVEFORM_BINS_PER_SEC).ceil() as usize)
            .clamp(i0 + 1, self.peaks.len());
        self.peaks[i0..i1]
            .iter()
            .copied()
            .fold(0.0f32, f32::max)
    }
}

/// Manages the loaded timeline audio track and lazy `rodio` output stream/sink.
#[derive(Default)]
pub struct TimelineAudio {
    pub track: Option<AudioTrack>,
    pub muted: bool,
    /// The document's `audio_path` this state was loaded from (kept even if the
    /// file was missing), so the app can tell when a different sprite opens.
    pub source: Option<String>,
    /// When the current sink started and from which point in the track.
    play_started: Option<Instant>,
    play_offset: f64,
    stream: Option<OutputStream>,
    handle: Option<OutputStreamHandle>,
    sink: Option<Sink>,
    /// Tracks whether animation playback was running on the previous tick so
    /// we start/stop audio automatically on play/pause transitions.
    was_playing: bool,
    last_frame: usize,
}

impl TimelineAudio {
    pub fn load_file(&mut self, path: &Path) -> Result<String, String> {
        let track = AudioTrack::load(path)?;
        let msg = format!("Loaded audio {} ({:.1}s)", track.name, track.duration_secs);
        self.stop();
        self.track = Some(track);
        Ok(msg)
    }

    pub fn clear(&mut self) {
        self.stop();
        self.track = None;
        self.source = None;
    }

    pub fn has_track(&self) -> bool {
        self.track.is_some()
    }

    pub fn toggle_mute(&mut self) {
        self.muted = !self.muted;
        if let Some(sink) = &self.sink {
            sink.set_volume(if self.muted { 0.0 } else { 1.0 });
        }
    }

    fn ensure_output(&mut self) -> Result<(), String> {
        if self.handle.is_none() {
            let (stream, handle) = OutputStream::try_default()
                .map_err(|e| format!("Audio output unavailable: {}", e))?;
            self.stream = Some(stream);
            self.handle = Some(handle);
        }
        Ok(())
    }

    /// Start playing the loaded track from `offset_secs`.
    pub fn play_from(&mut self, offset_secs: f64) {
        self.stop();
        let Some(track) = self.track.as_ref() else { return };
        if offset_secs >= track.duration_secs {
            return;
        }
        let channels = track.channels;
        let sample_rate = track.sample_rate;
        let start_frame = (offset_secs.max(0.0) * sample_rate as f64).round() as usize;
        let start_idx = start_frame.saturating_mul(channels as usize);
        if start_idx >= track.samples.len() {
            return;
        }
        let slice = track.samples[start_idx..].to_vec();
        if self.ensure_output().is_err() {
            return;
        }
        let Some(handle) = self.handle.as_ref() else { return };
        let Ok(sink) = Sink::try_new(handle) else { return };
        sink.set_volume(if self.muted { 0.0 } else { 1.0 });
        sink.append(SamplesBuffer::new(channels, sample_rate, slice));
        self.sink = Some(sink);
        self.play_started = Some(Instant::now());
        self.play_offset = offset_secs.max(0.0);
    }

    pub fn stop(&mut self) {
        if let Some(sink) = self.sink.take() {
            sink.stop();
        }
        self.play_started = None;
    }

    /// Where in the track the playing audio should be now, if it is playing.
    fn audio_pos(&self) -> Option<f64> {
        self.play_started
            .map(|t| self.play_offset + t.elapsed().as_secs_f64())
    }

    /// Keep audio playback locked to the editor's animation playback state.
    pub fn sync(&mut self, playing: bool, active_frame: usize, frame_start_secs: f64) {
        if !playing {
            if self.was_playing {
                self.stop();
            }
            self.was_playing = false;
            self.last_frame = active_frame;
            return;
        }

        // Anything but a single step forward (a loop back to the start, or the
        // user clicking another frame mid-playback) restarts audio in sync.
        let jumped = active_frame != self.last_frame && active_frame != self.last_frame + 1;
        if !self.was_playing || jumped {
            self.play_from(frame_start_secs);
        } else if active_frame != self.last_frame {
            // Normal step: if the animation fell behind (a slow frame) or the
            // audio ran ahead, resync once the gap is audible.
            let drift = self
                .audio_pos()
                .map(|pos| (pos - frame_start_secs).abs())
                .unwrap_or(0.0);
            if drift > MAX_DRIFT_SECS && self.track.as_ref().is_some_and(|t| frame_start_secs < t.duration_secs) {
                self.play_from(frame_start_secs);
            }
        }
        self.was_playing = true;
        self.last_frame = active_frame;
    }
}
