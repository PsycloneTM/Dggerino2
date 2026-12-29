// SPDX-License-Identifier: MIT
//! Ports of tests/src/{XDGDirectory,XDGDesktopFile,XDGHelper}.cpp, plus regressions.
//! Injected environment and temporary files keep tests independent of the user's profile.

use super::*;

fn environment(values: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
    move |name| {
        values
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| (*value).into())
    }
}

macro_rules! directory_case {
    ($name:ident, $function:ident, $kind:ident, $values:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(
                $function(DirectoryKind::$kind, &environment($values)),
                $expected.map(PathBuf::from).to_vec()
            );
        }
    };
}

// All twelve named cases from XDGDirectory.cpp. No process-global environment mutation.
directory_case!(
    config_default,
    directories_with,
    Config,
    &[("HOME", "/tmp/home")],
    ["/tmp/home/.config", "/etc/xdg"]
);
directory_case!(
    config_custom,
    directories_with,
    Config,
    &[
        ("XDG_CONFIG_HOME", "/tmp/home-data"),
        ("XDG_CONFIG_DIRS", "/tmp/sys-data-1:/tmp/sys-data-2")
    ],
    ["/tmp/home-data", "/tmp/sys-data-1", "/tmp/sys-data-2"]
);
directory_case!(
    config_user_default,
    user_directories_with,
    Config,
    &[("HOME", "/tmp/home")],
    ["/tmp/home/.config"]
);
directory_case!(
    config_user_custom,
    user_directories_with,
    Config,
    &[("XDG_CONFIG_HOME", "/tmp/home-data")],
    ["/tmp/home-data"]
);
directory_case!(
    config_base_default,
    base_directories_with,
    Config,
    &[],
    ["/etc/xdg"]
);
directory_case!(
    config_base_custom,
    base_directories_with,
    Config,
    &[(
        "XDG_CONFIG_DIRS",
        "/tmp/sys-data-1:/tmp/sys-data-2:/tmp/sys-data-3"
    )],
    ["/tmp/sys-data-1", "/tmp/sys-data-2", "/tmp/sys-data-3"]
);
directory_case!(
    data_default,
    directories_with,
    Data,
    &[("HOME", "/tmp/home")],
    ["/tmp/home/.local/share", "/usr/local/share/", "/usr/share/"]
);
directory_case!(
    data_custom,
    directories_with,
    Data,
    &[
        ("XDG_DATA_HOME", "/tmp/home-share"),
        (
            "XDG_DATA_DIRS",
            "/tmp/sys-share-1:/tmp/sys-share-2:/tmp/sys-share-3"
        )
    ],
    [
        "/tmp/home-share",
        "/tmp/sys-share-1",
        "/tmp/sys-share-2",
        "/tmp/sys-share-3"
    ]
);
directory_case!(
    data_user_default,
    user_directories_with,
    Data,
    &[("HOME", "/tmp/home")],
    ["/tmp/home/.local/share"]
);
directory_case!(
    data_user_custom,
    user_directories_with,
    Data,
    &[("XDG_DATA_HOME", "/tmp/home-share")],
    ["/tmp/home-share"]
);
directory_case!(
    data_base_default,
    base_directories_with,
    Data,
    &[],
    ["/usr/local/share/", "/usr/share/"]
);
directory_case!(
    data_base_custom,
    base_directories_with,
    Data,
    &[("XDG_DATA_DIRS", "/tmp/sys-share-1")],
    ["/tmp/sys-share-1"]
);

#[test]
fn empty_system_paths_fall_back_but_empty_user_override_is_preserved() {
    for kind in [DirectoryKind::Config, DirectoryKind::Data] {
        let (base, user) = match kind {
            DirectoryKind::Config => ("XDG_CONFIG_DIRS", "XDG_CONFIG_HOME"),
            DirectoryKind::Data => ("XDG_DATA_DIRS", "XDG_DATA_HOME"),
        };
        for value in ["", "::"] {
            assert_eq!(
                base_directories_with(kind, &environment(&[(base, value)])),
                base_directories_with(kind, &environment(&[]))
            );
        }
        assert_eq!(
            base_directories_with(kind, &environment(&[(base, ":/a::/b:")])),
            [PathBuf::from("/a"), PathBuf::from("/b")]
        );
        assert_eq!(
            user_directories_with(kind, &environment(&[(user, "")])),
            [PathBuf::new()]
        );
    }
}

/// XDGDesktopFile.String, with the original resource (line endings/trailing space normalized).
#[test]
fn desktop_file_string() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("001-mimeapps.list");
    fs::write(
        &path,
        include_str!("../../../../fixtures/platform/001-mimeapps.list"),
    )
    .unwrap();
    let file = DesktopFile::read(&path).unwrap();
    let entries = file.entries("Default Applications").unwrap();
    assert_eq!(
        entries
            .get("thisshould")
            .map(String::as_str)
            .unwrap_or_default(),
        ""
    );
    assert_eq!(entries.get("lol").map(String::as_str), Some(""));
    assert_eq!(
        entries.get("x-scheme-handler/http").map(String::as_str),
        Some("firefox.desktop")
    );
    assert_eq!(file.entries("test").unwrap().len(), 2);
}

/// Every input from XDGHelper.ParseDesktopExecProgram.
#[test]
fn parse_desktop_exec_program() {
    for (input, expected) in [
        ("firefox", "firefox"),
        ("/usr/lib/firefox/firefox %u", "/usr/lib/firefox/firefox"),
        ("\"/usr/lib/firefox/firefox\"", "/usr/lib/firefox/firefox"),
        (
            "\"/usr/lib/firefox/firefox\" %u",
            "/usr/lib/firefox/firefox",
        ),
        ("\"/usr/lib/firefox/firefox", "/usr/lib/firefox/firefox"),
        ("\"/usr/bin/my cool browser\"", "/usr/bin/my cool browser"),
        (
            r"/usr/bin/\$hadowwizardmoneybrowser",
            "/usr/bin/$hadowwizardmoneybrowser",
        ),
    ] {
        assert_eq!(
            parse_exec_program(input).as_deref(),
            Some(expected),
            "{input}"
        );
    }
}

#[test]
fn desktop_parser_merges_groups_and_keeps_first_key_like_cpp_emplace() {
    let file = DesktopFile::parse(
        "ignored=yes\n[Desktop Entry] suffix\n Exec = first \nExec=second\n[]\nEmpty=\n[broken\nStill=here\n[Other]\nx=y\n[Desktop Entry]\nMore=a=b\n#comment\n",
    );
    let entries = file.entries("Desktop Entry").unwrap();
    assert_eq!(entries["Exec"], "first");
    assert_eq!(entries["Empty"], "");
    assert_eq!(entries["Still"], "here");
    assert_eq!(entries["More"], "a=b");
    assert_eq!(entries.len(), 4);
    assert!(file.entries("missing").is_none());
    assert!(DesktopFile::parse("").entries("Desktop Entry").is_none());
}

#[test]
fn reads_desktop_entry_exec_only() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("browser.desktop");
    fs::write(
        &path,
        "[Other]\nExec=no\n[Desktop Entry]\nExec=\"/opt/My Browser/browser\" -- %u\n",
    )
    .unwrap();
    assert_eq!(
        desktop_exec(&path).as_deref(),
        Some("/opt/My Browser/browser")
    );
    assert!(desktop_exec(&dir.path().join("missing.desktop")).is_none());
    assert_eq!(
        parse_exec_program(r"/bin/\\$browser\\\\name %u").as_deref(),
        Some(r"/bin/$browser\name")
    );
}

#[test]
fn rejects_desktop_file_path_traversal() {
    for id in [
        "",
        "../browser.desktop",
        "nested/browser.desktop",
        r"nested\browser.desktop",
    ] {
        assert!(find_desktop_file_in(id, &[]).is_none());
    }
}

#[test]
fn mimeapps_precedence_removals_and_added_association_fallback() {
    let root = tempfile::tempdir().unwrap();
    let config = [
        root.path().join("user-config"),
        root.path().join("system-config"),
    ];
    let data = [
        root.path().join("user-data"),
        root.path().join("system-data"),
    ];
    for path in &config {
        fs::create_dir_all(path).unwrap();
    }
    for path in &data {
        fs::create_dir_all(path.join("applications")).unwrap();
    }
    let first = data[0].join("applications/first.desktop");
    let second = data[1].join("applications/second.desktop");
    fs::write(&first, "[Desktop Entry]\nExec=firefox\n").unwrap();
    fs::write(&second, "[Desktop Entry]\nExec=chrome\n").unwrap();
    fs::write(data[1].join("applications/first.desktop"), "").unwrap();
    assert_eq!(
        find_desktop_file_in("first.desktop", &data),
        Some(first.clone())
    );
    let mime = config[0].join("mimeapps.list");
    fs::write(
        &mime,
        "[Default Applications]\nx-scheme-handler/https=missing.desktop;first.desktop;\n",
    )
    .unwrap();
    let desktop = config[0].join("Example-mimeapps.list");
    fs::write(
        &desktop,
        "[Default Applications]\nx-scheme-handler/https=second.desktop;\n",
    )
    .unwrap();
    assert_eq!(
        browser_from_mimeapps(&config, &data, "Absent::Example"),
        Some(second.clone())
    );
    assert_eq!(
        browser_from_mimeapps(&config, &data, ""),
        Some(first.clone())
    );
    fs::write(
        &desktop,
        "[Removed Associations]\nx-scheme-handler/https=first.desktop;\n",
    )
    .unwrap();
    let system = config[1].join("mimeapps.list");
    fs::write(
        &system,
        "[Default Applications]\nx-scheme-handler/https=first.desktop; second.desktop;\n",
    )
    .unwrap();
    assert_eq!(
        browser_from_mimeapps(&config, &data, "Example"),
        Some(second.clone())
    );
    fs::remove_file(&system).unwrap();
    let legacy = data[1].join("applications/mimeapps.list");
    fs::write(
        &legacy,
        "[Default Applications]\nx-scheme-handler/https=second.desktop;\n",
    )
    .unwrap();
    assert_eq!(
        browser_from_mimeapps(&config, &data, "Example"),
        Some(second)
    );
    fs::remove_file(legacy).unwrap();
    assert!(browser_from_mimeapps(&config, &data, "Example").is_none());
    // C++'s added-association fallback does not recheck the deny list.
    fs::write(
        &mime,
        "[Added Associations]\nx-scheme-handler/https=missing.desktop; first.desktop;\n",
    )
    .unwrap();
    assert_eq!(
        browser_from_mimeapps(&config, &data, "Example"),
        Some(first)
    );
}
