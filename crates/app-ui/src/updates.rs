// SPDX-License-Identifier: MIT
//! Looks on GitHub for a newer build and installs it (`singletons/Updates.cpp`). A portable copy
//! replaces its own program, which in C++ a program of its own does.

use std::cmp::Ordering;
use std::io;
use std::path::{Path, PathBuf};

use app_core::{
    Modes,
    version::{self, Build},
};
use chat_net::{NetworkClient, digest};
use serde_json::Value;

const RELEASES: &str = "https://api.github.com/repos/PsycloneTM/Dggerino2/releases?per_page=30";
/// Every update must come from here.
const DOWNLOADS: &str = "https://github.com/PsycloneTM/Dggerino2/releases/download/";
/// The release that every commit replaces.
const NIGHTLY_TAG: &str = "nightly-build";
const MAX_SIZE: usize = 200 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Download {
    url: String,
    /// In lower-case hexadecimal, as GitHub counted it when the file was uploaded.
    sha256: String,
}

/// A build newer than this one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Offer {
    pub(crate) version: String,
    /// Its page, for those who update by hand.
    pub(crate) page: String,
    /// `None` where there is no installer that can be run.
    pub(crate) installer: Option<Download>,
    /// The zip of the portable version, likewise.
    pub(crate) portable: Option<Download>,
}

/// The names of the installer and the portable zip for this system, if it has them.
fn file_names(nightly: bool) -> Option<[String; 2]> {
    if !cfg!(windows) {
        return None;
    }
    let prefix = match std::env::consts::ARCH {
        "x86_64" => "",
        "aarch64" => "Experimental-ARM64-",
        _ => return None,
    };
    let kind = if nightly { "Nightly." } else { "" };
    Some(["Installer.exe", "Portable.zip"].map(|name| format!("{prefix}Dggerino.{kind}{name}")))
}

fn asset(release: &Value, name: &str) -> Option<Download> {
    let asset = release["assets"]
        .as_array()?
        .iter()
        .find(|asset| asset["name"].as_str() == Some(name))?;
    let url = asset["browser_download_url"].as_str()?;
    let sha256 = asset["digest"].as_str()?.strip_prefix("sha256:")?;
    url.starts_with(DOWNLOADS).then(|| Download {
        url: url.to_owned(),
        sha256: sha256.to_lowercase(),
    })
}

/// The number of the workflow run that `build.yml` writes into the text of a nightly.
fn nightly_run(release: &Value) -> Option<u64> {
    let (_, after) = release["body"].as_str()?.split_once("(run ")?;
    after.split_once(')')?.0.parse().ok()
}

/// What GitHub's list of `releases` has for `build`. `betas` is whether betas count for a build
/// that isn't one itself.
fn newer(releases: &Value, build: Build, betas: bool) -> Option<Offer> {
    let releases = releases.as_array()?.iter();
    let mut releases = releases.filter(|release| release["draft"].as_bool() != Some(true));
    let (version, release, nightly) = match build {
        Build::Local => return None,
        Build::Nightly(current) => {
            let release = releases.find(|release| release["tag_name"] == NIGHTLY_TAG)?;
            let online = nightly_run(release)?;
            let run = current.rsplit('.').next()?.parse::<u64>().ok()?;
            if online <= run {
                return None;
            }
            (format!("0.0.{online}"), release, true)
        }
        Build::Release(current) => {
            let betas = betas || version::is_beta(current);
            let (online, release) = releases
                .filter_map(|release| {
                    let tag = release["tag_name"].as_str()?;
                    let online = tag.strip_prefix('v')?;
                    let wanted = betas || !version::is_beta(online);
                    let newer = version::compare(online, current) == Some(Ordering::Greater);
                    (wanted && newer).then_some((online, release))
                })
                .max_by(|(a, _), (b, _)| version::compare(a, b).unwrap_or(Ordering::Equal))?;
            (online.to_owned(), release, false)
        }
    };
    let tag = release["tag_name"].as_str()?;
    let [installer, portable] = file_names(nightly).map_or([None, None], |names| {
        names.map(|name| asset(release, &name))
    });
    Some(Offer {
        version,
        page: format!("https://github.com/PsycloneTM/Dggerino2/releases/tag/{tag}"),
        installer,
        portable,
    })
}

/// Asks GitHub for a newer build. `None` also when it can't be reached, as in C++.
pub(crate) async fn check(betas: bool) -> Option<Offer> {
    // Flatpak and package managers update their own
    let packaged = std::env::current_exe()
        .ok()
        .and_then(|program| Some(Modes::load(program.parent()?, false).externally_packaged));
    if packaged == Some(true) || Path::new("/.flatpak-info").exists() {
        return None;
    }
    let answer = async {
        let network = NetworkClient::new().map_err(|error| error.to_string())?;
        let request = network.request(chat_net::NetworkRequestType::Get, RELEASES);
        let request = request.header("Accept", "application/vnd.github+json");
        let answer = request.timeout(60_000).send().await;
        let answer = answer.map_err(|error| error.to_string())?;
        if answer.status() != Some(200) {
            return Err(answer.format_error());
        }
        serde_json::from_slice::<Value>(answer.get_data()).map_err(|error| error.to_string())
    };
    match answer.await {
        Ok(releases) => newer(&releases, version::build(), betas),
        Err(error) => {
            tracing::warn!(%error, "could not look for updates");
            None
        }
    }
}

/// How this copy is updated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Way {
    /// The installer put it here, and does it again. It is saved in this directory.
    Installer(Download, PathBuf),
    /// Portable: this program is replaced.
    Portable(Download, PathBuf),
}

impl Offer {
    /// `directory` is where the installer may be saved. `None` for a copy that is updated by
    /// hand, as it may be anywhere.
    pub(crate) fn way(&self, directory: Option<PathBuf>) -> Option<Way> {
        let program = std::env::current_exe().ok()?;
        let folder = program.parent()?;
        if Modes::load(folder, false).portable {
            return Some(Way::Portable(self.portable.clone()?, program));
        }
        let installed = folder.join("unins000.exe").exists();
        let installer = self.installer.clone().filter(|_| installed)?;
        Some(Way::Installer(installer, directory?))
    }
}

/// Where the installer is saved.
fn installer_file(directory: &Path) -> PathBuf {
    directory.join("Update.exe")
}

/// The folder beside `program` that an update is unpacked in. Beside it, so that the new
/// program only has to be renamed.
fn unpacked(program: &Path) -> PathBuf {
    program.with_file_name("Update")
}

/// What `program` is called once it is replaced: Windows lets a running program be renamed, but
/// not removed.
fn replaced(program: &Path) -> PathBuf {
    let mut name = program.file_name().unwrap_or_default().to_owned();
    name.push(".old");
    program.with_file_name(name)
}

/// Removes what the last update left (`Updates::deleteOldFiles`).
pub(crate) fn delete_old_files(directory: Option<&Path>, program: Option<&Path>) {
    // each is there only after an update
    if let Some(directory) = directory {
        let _ = std::fs::remove_file(installer_file(directory));
    }
    if let Some(program) = program {
        let _ = std::fs::remove_file(replaced(program));
    }
}

const RUN_FAILED: &str = "Failed to execute update binary. This could be due to window settings \
                          or antivirus software.\n\nTry manually downloading the update.";
const REPLACE_FAILED: &str = "Failed to replace the program with the update. Its folder may be \
                              read-only.\n\nTry manually downloading the update.";

/// Downloads the update and puts it to work. The application must then quit. The program returned
/// is to be started once it has. An error is a sentence for the user.
pub(crate) async fn install(way: &Way) -> Result<Option<PathBuf>, &'static str> {
    match way {
        Way::Installer(installer, directory) => {
            let program = installer_file(directory);
            std::fs::create_dir_all(directory)
                .map_err(|error| tracing::warn!(%error, "could not make the update's directory"))
                .map_err(|()| SAVE_FAILED)?;
            download(installer, &program).await?;
            // shows its progress, asks nothing, waits for the program to close and starts the
            // new version
            std::process::Command::new(&program)
                .args(["/SILENT", "/NORESTART"])
                .spawn()
                .map_err(|error| {
                    tracing::warn!(%error, "could not start the update");
                    RUN_FAILED
                })?;
            Ok(None)
        }
        Way::Portable(zip, program) => {
            let folder = unpacked(program);
            let result = async {
                // what an update that was cut off left
                let _ = std::fs::remove_dir_all(&folder);
                std::fs::create_dir(&folder).map_err(|error| {
                    tracing::warn!(%error, "could not make a folder beside the program");
                    REPLACE_FAILED
                })?;
                let file = folder.join("update.zip");
                download(zip, &file).await?;
                unpack(&file, &folder)
                    .and_then(|()| replace(program, &folder.join("Dggerino")))
                    .map_err(|error| {
                        tracing::warn!(%error, "could not replace the program");
                        REPLACE_FAILED
                    })
            }
            .await;
            // only the new program was needed of it
            let _ = std::fs::remove_dir_all(&folder);
            result.map(|()| Some(program.clone()))
        }
    }
}

/// Unpacks a zip with the `tar` that Windows has.
fn unpack(zip: &Path, folder: &Path) -> io::Result<()> {
    let system = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let mut tar = std::process::Command::new(Path::new(&system).join("System32").join("tar.exe"));
    tar.arg("-xf").arg(zip).arg("-C").arg(folder);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        tar.creation_flags(CREATE_NO_WINDOW);
    }
    let status = tar.status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("tar ended with {status}")))
    }
}

/// Puts the program of the folder `new` in the place of `program`, which may be running and may
/// have been given another name. Everything else in its folder stays as it is but the licences.
fn replace(program: &Path, new: &Path) -> io::Result<()> {
    let update = new.join("dggerino.exe");
    if !update.is_file() {
        return Err(io::Error::other("the update has no program"));
    }
    let old = replaced(program);
    if old.exists() {
        std::fs::remove_file(&old)?;
    }
    std::fs::rename(program, &old)?;
    if let Err(error) = std::fs::rename(&update, program) {
        // back to how it was
        std::fs::rename(&old, program)?;
        return Err(error);
    }
    for name in ["LICENSE", "THIRD-PARTY-LICENSES.txt"] {
        if let Err(error) = std::fs::copy(new.join(name), program.with_file_name(name)) {
            tracing::warn!(%error, name, "could not replace a licence");
        }
    }
    Ok(())
}

const SAVE_FAILED: &str = "Failed to save the update file. This could be due to window settings \
                           or antivirus software.\n\nTry manually downloading the update.";

/// Saves an update as `file`, if it is what was published.
async fn download(update: &Download, file: &Path) -> Result<(), &'static str> {
    const DOWNLOAD_FAILED: &str =
        "Failed to download the update.\n\nTry manually downloading the update.";
    let network = NetworkClient::new().map_err(|_| DOWNLOAD_FAILED)?;
    let request = network
        .request(chat_net::NetworkRequestType::Get, &update.url)
        .timeout(600_000)
        .max_body_bytes(MAX_SIZE);
    let answer = request.send().await.map_err(|error| {
        tracing::warn!(%error, "could not download the update");
        DOWNLOAD_FAILED
    })?;
    if answer.status() != Some(200) {
        return Err(DOWNLOAD_FAILED);
    }
    // never run what isn't the file that was published
    if digest::sha256_hex(answer.get_data()).as_deref() != Some(update.sha256.as_str()) {
        tracing::warn!("the downloaded update is not the published file");
        return Err(DOWNLOAD_FAILED);
    }
    std::fs::write(file, answer.get_data()).map_err(|error| {
        tracing::warn!(%error, "could not save the update");
        SAVE_FAILED
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use serde_json::json;

    use super::*;

    fn release(tag: &str, body: &str) -> Value {
        let asset = |name: &str| {
            json!({
                "name": name,
                "digest": "sha256:AB12",
                "browser_download_url": format!("{DOWNLOADS}{tag}/{name}"),
            })
        };
        let names = [
            "Dggerino.Installer.exe",
            "Dggerino.Nightly.Installer.exe",
            "Experimental-ARM64-Dggerino.Installer.exe",
            "Experimental-ARM64-Dggerino.Nightly.Installer.exe",
        ];
        json!({
            "tag_name": tag,
            "body": body,
            "draft": false,
            "assets": names.map(asset),
        })
    }

    fn version(releases: &Value, build: Build, betas: bool) -> Option<String> {
        newer(releases, build, betas).map(|offer| offer.version)
    }

    #[test]
    fn a_nightly_is_offered_only_a_later_nightly() {
        let releases = json!([
            release("v9.0.0", ""),
            release(
                NIGHTLY_TAG,
                "Built from 100608d (run 269). Unsigned builds."
            ),
        ]);
        let offered = |current| version(&releases, Build::Nightly(current), true);
        assert_eq!(offered("0.0.268").as_deref(), Some("0.0.269"));
        assert_eq!(offered("0.0.269"), None);
        assert_eq!(offered("0.0.270"), None);
        assert_eq!(version(&releases, Build::Local, true), None);
    }

    #[test]
    fn a_release_is_offered_the_latest_release() {
        let mut draft = release("v0.9.0", "");
        draft["draft"] = true.into();
        let releases = json!([
            draft,
            release("v0.2.0", ""),
            release("v0.10.0", ""),
            release(NIGHTLY_TAG, "(run 269)"),
        ]);
        let offered = |current| version(&releases, Build::Release(current), false);
        assert_eq!(offered("0.1.0").as_deref(), Some("0.10.0"));
        assert_eq!(offered("0.10.0"), None);
    }

    #[test]
    fn a_regular_release_is_offered_betas_only_if_asked_for() {
        let releases = json!([release("v1.2.0-beta.1", ""), release("v1.1.0", "")]);
        let offered = |betas| version(&releases, Build::Release("1.0.0"), betas);
        assert_eq!(offered(false).as_deref(), Some("1.1.0"));
        assert_eq!(offered(true).as_deref(), Some("1.2.0-beta.1"));
    }

    #[test]
    fn an_installer_must_have_a_hash_and_come_from_the_releases() {
        let name = "Dggerino.Installer.exe";
        let good = release("v0.2.0", "");
        assert_eq!(asset(&good, name).unwrap().sha256, "ab12");
        let mut elsewhere = good.clone();
        elsewhere["assets"][0]["browser_download_url"] = "https://example.com/a.exe".into();
        assert_eq!(asset(&elsewhere, name), None);
        let mut unhashed = good;
        unhashed["assets"][0]["digest"] = Value::Null;
        assert_eq!(asset(&unhashed, name), None);
    }

    #[test]
    fn an_answer_that_is_no_list_offers_nothing() {
        let answer = json!({ "message": "API rate limit exceeded" });
        assert_eq!(newer(&answer, Build::Nightly("0.0.1"), true), None);
    }

    /// Against the nightly that is out now. Nothing is run.
    #[test]
    #[ignore = "downloads the nightly from GitHub"]
    fn the_published_nightly_can_be_downloaded() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let directory = std::env::temp_dir().join("dggerino-update-test");
        runtime.block_on(async {
            let network = NetworkClient::new().unwrap();
            let answer = network.get(RELEASES).await.unwrap();
            let releases: Value = serde_json::from_slice(answer.get_data()).unwrap();
            let offer = newer(&releases, Build::Nightly("0.0.1"), false).unwrap();
            let _ = std::fs::remove_dir_all(&directory);
            std::fs::create_dir_all(&directory).unwrap();
            let program = directory.join("mine.exe");
            std::fs::write(&program, "old").unwrap();
            std::fs::write(directory.join("modes"), "portable\nmine").unwrap();
            let way = Way::Portable(offer.portable.clone().unwrap(), program.clone());
            assert_eq!(install(&way).await, Ok(Some(program.clone())));
            assert!(std::fs::metadata(&program).unwrap().len() > 1_000_000);
            assert!(!unpacked(&program).exists());
            let modes = std::fs::read_to_string(directory.join("modes")).unwrap();
            assert_eq!(modes, "portable\nmine");

            let file = directory.join("Update.exe");
            let mut installer = offer.installer.unwrap();
            download(&installer, &file).await.unwrap();
            assert!(replaced(&program).exists());
            delete_old_files(Some(&directory), Some(&program));
            assert!(!file.exists() && !replaced(&program).exists());
            installer.sha256 = "00".to_owned();
            assert!(download(&installer, &file).await.is_err());
            assert!(!file.exists());
        });
    }

    #[test]
    fn a_program_is_replaced_and_the_rest_of_its_folder_kept() {
        let folder = std::env::temp_dir().join(format!("dggerino-replace-{}", std::process::id()));
        let new = folder.join("Update").join("Dggerino");
        std::fs::create_dir_all(&new).unwrap();
        let read = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap();
        let program = folder.join("chat.exe");
        std::fs::write(&program, "old").unwrap();
        std::fs::write(folder.join("modes"), "mine").unwrap();

        // an update without a program changes nothing
        std::fs::write(new.join("modes"), "theirs").unwrap();
        assert!(replace(&program, &new).is_err());
        assert_eq!(read("chat.exe"), "old");

        std::fs::write(new.join("dggerino.exe"), "new").unwrap();
        // one that was replaced before
        std::fs::write(folder.join("chat.exe.old"), "older").unwrap();
        replace(&program, &new).unwrap();
        assert_eq!(read("chat.exe"), "new");
        assert_eq!(read("chat.exe.old"), "old");
        assert_eq!(read("modes"), "mine");
        delete_old_files(None, Some(&program));
        assert!(!folder.join("chat.exe.old").exists());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
