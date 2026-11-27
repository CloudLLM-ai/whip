//! Per-OS memory directory resolution.

use std::ffi::OsString;
use std::path::PathBuf;

use whip_core::{paths, Platform};

fn env<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
    move |name| {
        vars.iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| OsString::from(value))
    }
}

#[test]
fn memory_dir_on_macos_is_under_application_support() {
    assert_eq!(
        paths::memory_dir(Platform::MacOs, env(&[("HOME", "/Users/ada")])),
        Some(PathBuf::from(
            "/Users/ada/Library/Application Support/Whip/memory"
        ))
    );
    assert_eq!(paths::memory_dir(Platform::MacOs, env(&[])), None);
}

#[test]
fn memory_dir_on_windows_is_under_local_app_data() {
    let vars = [
        ("LOCALAPPDATA", r"C:\Users\ada\AppData\Local"),
        ("APPDATA", r"C:\Users\ada\AppData\Roaming"),
    ];
    assert_eq!(
        paths::memory_dir(Platform::Windows, env(&vars)),
        Some(
            PathBuf::from(r"C:\Users\ada\AppData\Local")
                .join("Whip")
                .join("memory")
        )
    );
    assert_eq!(
        paths::memory_dir(Platform::Windows, env(&[("APPDATA", "x")])),
        None
    );
}

#[test]
fn memory_dir_on_linux_prefers_an_absolute_xdg_data_home() {
    let xdg = [("XDG_DATA_HOME", "/data"), ("HOME", "/home/ada")];
    assert_eq!(
        paths::memory_dir(Platform::Linux, env(&xdg)),
        Some(PathBuf::from("/data/whip/memory"))
    );
    for ignored in ["relative/dir", ""] {
        let vars = [("XDG_DATA_HOME", ignored), ("HOME", "/home/ada")];
        assert_eq!(
            paths::memory_dir(Platform::Linux, env(&vars)),
            Some(PathBuf::from("/home/ada/.local/share/whip/memory")),
            "{ignored:?}"
        );
    }
    assert_eq!(
        paths::memory_dir(Platform::Linux, env(&[("HOME", "")])),
        None
    );
}

#[test]
fn default_memory_dir_follows_the_build_platform() {
    let dir = paths::default_memory_dir();
    if let Some(dir) = dir {
        assert!(dir.ends_with("memory"));
    }
}
