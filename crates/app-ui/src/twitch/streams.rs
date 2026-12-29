// SPDX-License-Identifier: MIT
//! Asks Twitch which channels of the live notifications are live, and shows the notifications.
//! Ports the requests of `NotificationController::fetchFakeChannels` and of `Toasts.cpp`.
//! Owner: WP-411.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;
use std::{fs, io};

use platform::toasts::{self, Toast};
use twitch_helix::Stream;

use super::{Twitch, TwitchUpdate};

/// How long a picture is kept (`clearCache` in `RunGui.cpp`).
const LIFETIME: Duration = Duration::from_secs(14 * 24 * 60 * 60);

/// Where the picture of a channel is kept. `None` for a name that Twitch doesn't allow, as it
/// becomes the name of a file.
pub(crate) fn avatar_file(folder: &Path, channel: &str) -> Option<PathBuf> {
    let allowed = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let is_name = !channel.is_empty() && channel.chars().all(allowed);
    is_name.then(|| folder.join(format!("{}.png", channel.to_lowercase())))
}

impl Twitch {
    /// Asks which of these channels are live. The answer comes as a [`TwitchUpdate::Polled`].
    /// Nothing happens before [`Self::connect`].
    pub(crate) fn ask_streams(&self, batches: Vec<Vec<String>>) {
        let connected = self.connected.load(Relaxed) && self.server.is_logged_in();
        let Some(runtime) = self.runtime.as_ref().filter(|_| connected) else {
            return;
        };
        let (server, updates) = (self.server.clone(), self.updates.clone());
        runtime.spawn(async move {
            for batch in batches {
                let names: Vec<&str> = batch.iter().map(String::as_str).collect();
                let user = server.user();
                let streams: Vec<Stream> = match server.helix().fetch_streams(&[], &names).await {
                    Ok(streams) => streams,
                    Err(error) => {
                        server.note_expired_login(&user, &error);
                        tracing::warn!(target: "twitch", "failed to fetch the live status: {error}");
                        continue;
                    }
                };
                // The window is gone only while shutting down.
                let _ = updates.send(TwitchUpdate::Polled(batch, streams));
            }
        });
    }

    /// Shows a desktop notification, with the picture of the channel once that is in `folder`.
    /// A click comes as a [`TwitchUpdate::ToastClicked`].
    pub(crate) fn show_toast(&self, mut toast: Toast, folder: Option<PathBuf>) {
        let connected = self.connected.load(Relaxed);
        let Some(runtime) = self.runtime.as_ref().filter(|_| connected) else {
            return;
        };
        let (server, network) = (self.server.clone(), self.network.clone());
        let updates = self.updates.clone();
        runtime.spawn(async move {
            let file = folder.and_then(|folder| avatar_file(&folder, &toast.channel_name));
            if let Some(file) = file {
                if !is_recent(&file)
                    && let Err(error) = save_avatar(&server, &network, &toast, &file).await
                {
                    tracing::warn!(%error, "could not save the picture of a channel");
                }
                toast.avatar = file.is_file().then_some(file);
            }
            let name = toast.channel_name.clone();
            toasts::show(toast, move |reaction| {
                let _ = updates.send(TwitchUpdate::ToastClicked(name.clone(), reaction));
            });
        });
    }
}

async fn save_avatar(
    server: &super::Server,
    network: &chat_net::NetworkClient,
    toast: &Toast,
    file: &Path,
) -> Result<(), String> {
    let user = server.helix().get_user_by_name(&toast.channel_name);
    let user = user.await.map_err(|error| error.to_string())?;
    let answer = network.get(&user.profile_image_url).await;
    let answer = answer.map_err(|error| error.to_string())?;
    if !answer.is_success() {
        return Err(answer.format_error());
    }
    let (file, data) = (file.to_owned(), answer.get_data().to_vec());
    let written = tokio::task::spawn_blocking(move || write_whole(&file, &data)).await;
    let written = written.map_err(|error| error.to_string())?;
    written.map_err(|error| error.to_string())
}

/// Writes aside and renames, so that a half-written picture is never shown.
fn write_whole(file: &Path, data: &[u8]) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let partial = file.with_extension("tmp");
    fs::write(&partial, data)?;
    fs::rename(&partial, file)
}

/// Whether the picture was saved within the time after which the C++ deletes it.
fn is_recent(file: &Path) -> bool {
    let changed = fs::metadata(file).and_then(|facts| facts.modified());
    changed.is_ok_and(|changed| changed.elapsed().is_ok_and(|age| age < LIFETIME))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_names_of_channels_become_files() {
        let folder = Path::new("avatars");
        let file = avatar_file(folder, "Forsen_1");
        assert_eq!(file, Some(folder.join("forsen_1.png")));
        assert_eq!(avatar_file(folder, "../forsen"), None);
        assert_eq!(avatar_file(folder, ""), None);
    }

    #[test]
    fn a_picture_is_saved_whole() {
        let folder = std::env::temp_dir().join(format!("dggerino-avatars-{}", std::process::id()));
        let file = folder.join("forsen.png");
        assert!(!is_recent(&file));
        write_whole(&file, b"png").unwrap();
        assert!(is_recent(&file));
        assert_eq!(fs::read(&file).unwrap(), b"png");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        let _ = fs::remove_dir_all(folder);
    }
}
