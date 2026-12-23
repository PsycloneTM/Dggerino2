// SPDX-License-Identifier: MIT
//! Playing notification sounds, port of `src/controllers/sound/MiniaudioBackend.cpp` with rodio.
//!
//! The audio device belongs to its own thread. It is opened for the first sound and closed after
//! 30 seconds of silence, unless it is to be kept open.

use std::fs::File;
use std::io::{BufReader, Cursor, Read, Seek};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use rodio::{ChannelCount, Decoder, DeviceSinkBuilder, MixerDeviceSink, SampleRate, Source};

const STOP_AFTER: Duration = Duration::from_secs(30);

/// A sound to play.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sound {
    /// A built-in sound by its resource URL, such as `qrc:/sounds/ping2.wav`.
    Builtin(String),
    /// A WAV, FLAC or MP3 file of the user's.
    File(PathBuf),
}

/// The bytes of a built-in sound (`resources/sounds`, licences in its `REUSE.toml`).
fn builtin(resource: &str) -> Option<&'static [u8]> {
    match resource.strip_prefix("qrc:/sounds/")? {
        "ping2.wav" => Some(include_bytes!("../../../resources/sounds/ping2.wav")),
        "sadiquecat-c4-harmonic.wav" => Some(include_bytes!(
            "../../../resources/sounds/sadiquecat-c4-harmonic.wav"
        )),
        "cat-fox_alex-8bit-fx-jump-3.wav" => Some(include_bytes!(
            "../../../resources/sounds/cat-fox_alex-8bit-fx-jump-3.wav"
        )),
        "yfjesse-notification.wav" => Some(include_bytes!(
            "../../../resources/sounds/yfjesse-notification.wav"
        )),
        _ => None,
    }
}

/// An MP3 stream, decoded as it is played.
struct Mp3<R> {
    reader: nanomp3::Reader<R>,
    channels: ChannelCount,
    sample_rate: SampleRate,
    buffer: [f32; 2048],
    len: usize,
    next: usize,
}

impl<R: Read + Seek> Mp3<R> {
    /// `None` if no MP3 audio is found.
    fn new(input: R) -> Option<Self> {
        let reader = nanomp3::Reader::new(input).ok()?;
        let channels = match reader.channels()? {
            nanomp3::Channels::Mono => ChannelCount::new(1)?,
            nanomp3::Channels::Stereo => ChannelCount::new(2)?,
        };
        let sample_rate = SampleRate::new(reader.sample_rate())?;
        Some(Self {
            reader,
            channels,
            sample_rate,
            buffer: [0.0; 2048],
            len: 0,
            next: 0,
        })
    }
}

impl<R: Read + Seek> Iterator for Mp3<R> {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.next == self.len {
            // A damaged stream ends the sound.
            self.len = self.reader.read(&mut self.buffer).ok()?;
            self.next = 0;
        }
        let sample = self.buffer[..self.len].get(self.next).copied()?;
        self.next += 1;
        Some(sample)
    }
}

impl<R: Read + Seek> Source for Mp3<R> {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        self.channels
    }

    fn sample_rate(&self) -> SampleRate {
        self.sample_rate
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

/// Plays sounds without blocking the caller. Dropping it stops the thread.
#[derive(Debug)]
pub struct SoundPlayer {
    sounds: Sender<Sound>,
}

impl SoundPlayer {
    /// Starts the audio thread. `keep_open` is `/sound/miniaudio/keepEngineAlive`.
    ///
    /// # Errors
    /// If the thread can't be started.
    pub fn start(keep_open: bool) -> std::io::Result<Self> {
        let (sounds, received) = mpsc::channel();
        thread::Builder::new()
            .name("sound".to_owned())
            .spawn(move || run(&received, keep_open))?;
        Ok(Self { sounds })
    }

    /// Queues `sound`. Sounds may overlap.
    pub fn play(&self, sound: Sound) {
        if self.sounds.send(sound).is_err() {
            tracing::warn!("the audio thread has stopped");
        }
    }
}

fn open() -> Option<MixerDeviceSink> {
    match DeviceSinkBuilder::open_default_sink() {
        Ok(mut device) => {
            device.log_on_drop(false);
            Some(device)
        }
        Err(error) => {
            tracing::warn!(%error, "cannot open an audio device");
            None
        }
    }
}

fn play_on(device: &MixerDeviceSink, sound: &Sound) {
    match sound {
        Sound::Builtin(resource) => {
            let Some(bytes) = builtin(resource) else {
                tracing::debug!(%resource, "no such built-in sound");
                return;
            };
            match Decoder::try_from(Cursor::new(bytes)) {
                Ok(source) => device.mixer().add(source),
                Err(error) => tracing::warn!(%error, %resource, "cannot decode"),
            }
        }
        Sound::File(path) => {
            let reopen = || File::open(path);
            let file = match reopen() {
                Ok(file) => file,
                Err(error) => {
                    tracing::warn!(%error, path = %path.display(), "cannot open the sound");
                    return;
                }
            };
            match Decoder::try_from(file) {
                Ok(source) => device.mixer().add(source),
                // Not WAV or FLAC: try MP3, from the start of the file again.
                Err(error) => match reopen().ok().and_then(|f| Mp3::new(BufReader::new(f))) {
                    Some(source) => device.mixer().add(source),
                    None => {
                        tracing::warn!(%error, path = %path.display(), "cannot decode the sound");
                    }
                },
            }
        }
    }
}

fn run(sounds: &Receiver<Sound>, keep_open: bool) {
    let mut device = if keep_open { open() } else { None };
    loop {
        let next = if keep_open || device.is_none() {
            sounds.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            sounds.recv_timeout(STOP_AFTER)
        };
        match next {
            Ok(sound) => {
                if device.is_none() {
                    device = open();
                }
                if let Some(device) = &device {
                    play_on(device, &sound);
                }
            }
            Err(RecvTimeoutError::Timeout) => device = None,
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_mp3() {
        // Silent frames: MPEG-1 layer III, 128 kbit/s, 44.1 kHz, mono, 417 bytes each.
        let mut frame = vec![0; 417];
        frame[..4].copy_from_slice(&[0xFF, 0xFB, 0x90, 0xC4]);
        let source = Mp3::new(Cursor::new(frame.repeat(8))).expect("MP3");
        assert_eq!(source.channels().get(), 1);
        assert_eq!(source.sample_rate().get(), 44_100);
        assert_eq!(source.count(), 8 * 1152);
    }

    #[test]
    fn rejects_other_data() {
        assert!(Mp3::new(Cursor::new(vec![0; 4096])).is_none());
    }
}
