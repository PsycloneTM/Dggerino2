// SPDX-License-Identifier: MIT
//! Playing notification sounds, port of `src/controllers/sound/MiniaudioBackend.cpp` with rodio.
//!
//! The audio device belongs to its own thread. It is opened for the first sound and closed after
//! 30 seconds of silence, unless it is to be kept open.

use std::fs::File;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink};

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
            let file = match File::open(path) {
                Ok(file) => file,
                Err(error) => {
                    tracing::warn!(%error, path = %path.display(), "cannot open the sound");
                    return;
                }
            };
            match Decoder::try_from(file) {
                Ok(source) => device.mixer().add(source),
                Err(error) => {
                    tracing::warn!(%error, path = %path.display(), "cannot decode the sound");
                }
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
