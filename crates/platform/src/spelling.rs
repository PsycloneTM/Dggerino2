// SPDX-License-Identifier: MIT
//! Dictionary handling from src/controllers/spellcheck/SpellChecker.cpp.

pub use ferrolex_hunspell::HunspellDictionary as Dictionary;
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Find paired dictionaries, storing local names relative to the portable data directory.
pub fn discover(local: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut scan = |dir: &Path, relative: bool| {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let dic = path.with_extension("dic");
            if path.extension().is_some_and(|ext| ext == "aff")
                && path.is_file()
                && dic.is_file()
                && (relative || (!path.is_symlink() && !dic.is_symlink()))
            {
                found.push(
                    if relative {
                        PathBuf::from(entry.file_name())
                    } else {
                        path
                    }
                    .with_extension(""),
                );
            }
        }
    };
    scan(local, true);
    #[cfg(unix)]
    {
        let dirs = std::env::var_os("XDG_DATA_DIRS")
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
        let home = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/share")));
        for dir in home
            .into_iter()
            .chain(std::env::split_paths(&dirs))
            .filter(|d| d.is_absolute())
        {
            for sub in ["hunspell", "myspell", "myspell/dicts"] {
                scan(&dir.join(sub), false);
            }
        }
    }
    found.sort_by(|a, b| a.file_name().cmp(&b.file_name()).then(a.cmp(b)));
    found.dedup();
    found
}

/// Load only an installed pair. Preserve dots within dictionary names.
pub fn load(local: &Path, name: &Path) -> Result<Dictionary, String> {
    if name.as_os_str().is_empty() || !discover(local).iter().any(|n| n == name) {
        return Err("Dictionary not found".into());
    }
    let read = |suffix: &str| {
        let mut p = local.join(name).into_os_string();
        p.push(suffix);
        fs::read(p).map_err(|e| e.to_string())
    };
    ferrolex_hunspell::import(&read(".aff")?, &read(".dic")?).map_err(|e| e.to_string())
}

#[test]
fn paired_dictionary() {
    let dir = std::env::temp_dir().join(format!("dgg-spelling-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    fs::write(
        dir.join("test.en.aff"),
        "SET UTF-8\nSFX S Y 1\nSFX S 0 s .\n",
    )
    .unwrap();
    fs::write(dir.join("test.en.dic"), "2\ncat/S\ndog\n").unwrap();
    fs::write(dir.join("alone.dic"), "1\nalone\n").unwrap();
    assert!(!discover(&dir).contains(&PathBuf::from("alone")));
    assert!(load(&dir, Path::new("alone")).is_err());
    assert!(load(&dir, Path::new("")).is_err());
    let dict = load(&dir, Path::new("test.en")).unwrap();
    assert!(dict.contains("cats"));
    assert!(!dict.contains("cta"));
    assert!(dict.suggest("cta").words.iter().any(|s| s == "cat"));
    fs::remove_dir_all(dir).unwrap();
}
