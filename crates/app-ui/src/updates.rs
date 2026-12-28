// SPDX-License-Identifier: MIT
//! Looks on GitHub for a newer build and downloads its installer (`singletons/Updates.cpp`).

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use app_core::version::{self, Build};
use chat_net::{NetworkClient, digest};
use serde_json::Value;

const RELEASES: &str = "https://api.github.com/repos/PsycloneTM/Dggerino2/releases?per_page=30";
/// Every installer must come from here.
const DOWNLOADS: &str = "https://github.com/PsycloneTM/Dggerino2/releases/download/";
/// The release that every commit replaces.
const NIGHTLY_TAG: &str = "nightly-build";
const MAX_INSTALLER: usize = 200 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Installer {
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
    pub(crate) installer: Option<Installer>,
}

/// The file name of the installer for this system, if it has one.
fn installer_name(nightly: bool) -> Option<String> {
    if !cfg!(windows) {
        return None;
    }
    let prefix = match std::env::consts::ARCH {
        "x86_64" => "",
        "aarch64" => "Experimental-ARM64-",
        _ => return None,
    };
    let kind = if nightly { "Nightly." } else { "" };
    Some(format!("{prefix}Dggerino.{kind}Installer.exe"))
}

fn installer(release: &Value, name: &str) -> Option<Installer> {
    let asset = release["assets"]
        .as_array()?
        .iter()
        .find(|asset| asset["name"].as_str() == Some(name))?;
    let url = asset["browser_download_url"].as_str()?;
    let sha256 = asset["digest"].as_str()?.strip_prefix("sha256:")?;
    url.starts_with(DOWNLOADS).then(|| Installer {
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
    Some(Offer {
        version,
        page: format!("https://github.com/PsycloneTM/Dggerino2/releases/tag/{tag}"),
        installer: installer_name(nightly).and_then(|name| installer(release, &name)),
    })
}

/// Asks GitHub for a newer build. `None` also when it can't be reached, as in C++.
pub(crate) async fn check(betas: bool) -> Option<Offer> {
    // Flatpak updates its own
    if Path::new("/.flatpak-info").exists() {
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

/// Whether the installer put this copy here. Any other may be anywhere, and is updated by hand.
pub(crate) fn is_installed() -> bool {
    let program = std::env::current_exe().ok();
    program
        .as_deref()
        .and_then(Path::parent)
        .is_some_and(|directory| directory.join("unins000.exe").exists())
}

fn file(directory: &Path) -> PathBuf {
    directory.join("Update.exe")
}

/// Removes the installer of the last update (`Updates::deleteOldFiles`).
pub(crate) fn delete_old_files(directory: &Path) {
    // it is there only after an update
    let _ = std::fs::remove_file(file(directory));
}

/// Downloads `installer` into `directory` and starts it. The application must then quit, so that
/// its file can be replaced. An error is a sentence for the user.
pub(crate) async fn install(installer: &Installer, directory: &Path) -> Result<(), &'static str> {
    const RUN_FAILED: &str = "Failed to execute update binary. This could be due to window \
                              settings or antivirus software.\n\nTry manually downloading the \
                              update.";
    let program = download(installer, directory).await?;
    // shows its progress, asks nothing, and starts the new version
    std::process::Command::new(&program)
        .args(["/SILENT", "/NORESTART"])
        .spawn()
        .map(drop)
        .map_err(|error| {
            tracing::warn!(%error, "could not start the update");
            RUN_FAILED
        })
}

async fn download(installer: &Installer, directory: &Path) -> Result<PathBuf, &'static str> {
    const DOWNLOAD_FAILED: &str =
        "Failed to download the update.\n\nTry manually downloading the update.";
    const SAVE_FAILED: &str = "Failed to save the update file. This could be due to window \
                               settings or antivirus software.\n\nTry manually downloading the \
                               update.";
    let network = NetworkClient::new().map_err(|_| DOWNLOAD_FAILED)?;
    let request = network
        .request(chat_net::NetworkRequestType::Get, &installer.url)
        .timeout(600_000)
        .max_body_bytes(MAX_INSTALLER);
    let answer = request.send().await.map_err(|error| {
        tracing::warn!(%error, "could not download the update");
        DOWNLOAD_FAILED
    })?;
    if answer.status() != Some(200) {
        return Err(DOWNLOAD_FAILED);
    }
    // never run what isn't the file that was published
    if digest::sha256_hex(answer.get_data()).as_deref() != Some(installer.sha256.as_str()) {
        tracing::warn!("the downloaded update is not the published file");
        return Err(DOWNLOAD_FAILED);
    }
    let program = file(directory);
    std::fs::create_dir_all(directory)
        .and_then(|()| std::fs::write(&program, answer.get_data()))
        .map_err(|error| {
            tracing::warn!(%error, "could not save the update");
            SAVE_FAILED
        })?;
    Ok(program)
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
        assert_eq!(installer(&good, name).unwrap().sha256, "ab12");
        let mut elsewhere = good.clone();
        elsewhere["assets"][0]["browser_download_url"] = "https://example.com/a.exe".into();
        assert_eq!(installer(&elsewhere, name), None);
        let mut unhashed = good;
        unhashed["assets"][0]["digest"] = Value::Null;
        assert_eq!(installer(&unhashed, name), None);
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
            let mut installer = offer.installer.unwrap();
            let program = download(&installer, &directory).await.unwrap();
            assert!(std::fs::metadata(program).unwrap().len() > 1_000_000);
            delete_old_files(&directory);
            assert!(!file(&directory).exists());
            installer.sha256 = "00".to_owned();
            assert!(download(&installer, &directory).await.is_err());
            assert!(!file(&directory).exists());
        });
    }
}
