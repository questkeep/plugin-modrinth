//! Finding the Modrinth App: its program and its data folder (which holds `app.db`), per platform.
//! No SDK calls here: the caller hands in the uninstall entries and the known folders (paths as
//! the plugin sees them), so this is tested natively against real folders.
//!
//! - **Windows:** the program from the app's entry in the "Apps" list (key or name
//!   `Modrinth App`; its install location is written with quotes), else the per-user default
//!   `%LOCALAPPDATA%\Modrinth App\Modrinth App.exe`. The data folder is `%APPDATA%\ModrinthApp`
//!   (`%APPDATA%\com.modrinth.theseus` before the app was renamed).
//! - **Linux:** the data folder `~/.local/share/ModrinthApp` (or `com.modrinth.theseus`), else the
//!   Flatpak's (`com.modrinth.ModrinthApp`); the program from the usual program folders, or
//!   `flatpak run com.modrinth.ModrinthApp`.
//! - **macOS:** `~/Library/Application Support/ModrinthApp` and the app bundle in `/Applications`.
//!
//! Instances are started through the app's `modrinth://` links, which the system hands to the
//! app, so the program is only needed for "Open launcher".

use std::path::Path;

use questkeep_plugin_sdk::registry::UninstallEntry;

/// The program on Windows.
pub const WINDOWS_EXE: &str = "Modrinth App.exe";
/// The data folder's name (below the user's data folder).
pub const DATA_DIR: &str = "ModrinthApp";
/// The data folder's name before the app was renamed from Theseus.
pub const LEGACY_DATA_DIR: &str = "com.modrinth.theseus";
pub const FLATPAK_ID: &str = "com.modrinth.ModrinthApp";
/// Program files tried on Linux (below the file system root as the plugin sees it).
pub const LINUX_PROGRAMS: [&str; 4] = [
    "/usr/bin/ModrinthApp",
    "/usr/bin/modrinth-app",
    "/usr/local/bin/ModrinthApp",
    "/opt/ModrinthApp/ModrinthApp",
];
/// The app bundle's program on macOS.
pub const MACOS_APP: &str = "/Applications/Modrinth App.app/Contents/MacOS/Modrinth App";

/// How the Modrinth App is started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// The program as the plugin sees it (`/host/...`), or a bare name (`flatpak`).
    pub program: String,
    /// Arguments before the app's own (`run com.modrinth.ModrinthApp` for Flatpak).
    pub prefix: Vec<String>,
}

/// Where the Modrinth App lives on this machine.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppPaths {
    /// The data folder (holds `app.db`), as the plugin sees it.
    pub data_dir: Option<String>,
    pub command: Option<Command>,
}

fn is_file(path: &String) -> bool {
    Path::new(path).is_file()
}

/// A data folder that holds the app's database.
fn has_db(dir: &String) -> bool {
    Path::new(dir).join("app.db").is_file()
}

/// The install location (a path of this PC, quotes removed) of the app's "Apps" entry.
pub fn install_location(entries: &[UninstallEntry]) -> Option<String> {
    entries
        .iter()
        .find(|e| e.key == "Modrinth App" || e.display_name.as_deref() == Some("Modrinth App"))
        .and_then(|e| e.install_location.as_deref())
        .map(|l| l.trim().trim_matches('"').trim().to_string())
        .filter(|l| !l.is_empty())
}

/// The first of `names` below `base` that holds an `app.db`.
fn data_folder(base: Option<&str>, names: &[&str]) -> Option<String> {
    let base = base?;
    names
        .iter()
        .map(|name| format!("{base}/{name}"))
        .find(has_db)
}

/// Windows. `install_dir`: the "Apps" entry's install location as the plugin sees it.
pub fn windows(
    install_dir: Option<&str>,
    local_app_data: Option<&str>,
    app_data: Option<&str>,
) -> AppPaths {
    let program = install_dir
        .map(|dir| format!("{}/{WINDOWS_EXE}", dir.trim_end_matches('/')))
        .filter(is_file)
        .or_else(|| {
            local_app_data
                .map(|dir| format!("{dir}/Modrinth App/{WINDOWS_EXE}"))
                .filter(is_file)
        });
    AppPaths {
        data_dir: data_folder(app_data, &[DATA_DIR, LEGACY_DATA_DIR]),
        command: program.map(|program| Command {
            program,
            prefix: Vec::new(),
        }),
    }
}

/// Linux and macOS. `root` is the file system root as the plugin sees it (`/host`), `home` and
/// `data` the known folders (`data` is `~/Library/Application Support` on macOS).
pub fn unix(root: &str, home: Option<&str>, data: Option<&str>, macos: bool) -> AppPaths {
    if macos {
        let program = format!("{root}{MACOS_APP}");
        return AppPaths {
            data_dir: data_folder(data, &[DATA_DIR, LEGACY_DATA_DIR]),
            command: Some(program).filter(is_file).map(|program| Command {
                program,
                prefix: Vec::new(),
            }),
        };
    }
    let native = data_folder(data, &[DATA_DIR, LEGACY_DATA_DIR]);
    let program = LINUX_PROGRAMS
        .iter()
        .map(|p| format!("{root}{p}"))
        .find(is_file);
    let flatpak = home.and_then(|h| {
        data_folder(
            Some(&format!("{h}/.var/app/{FLATPAK_ID}/data")),
            &[DATA_DIR],
        )
    });
    match (native, program, flatpak) {
        (Some(data_dir), program, _) => AppPaths {
            data_dir: Some(data_dir),
            command: program.map(|program| Command {
                program,
                prefix: Vec::new(),
            }),
        },
        (None, _, Some(data_dir)) => AppPaths {
            data_dir: Some(data_dir),
            command: Some(Command {
                program: "flatpak".into(),
                prefix: vec!["run".into(), FLATPAK_ID.into()],
            }),
        },
        (None, program, None) => AppPaths {
            data_dir: None,
            command: program.map(|program| Command {
                program,
                prefix: Vec::new(),
            }),
        },
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    struct Temp(String);

    impl Temp {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("modrinth-detect-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir.to_string_lossy().replace('\\', "/"))
        }

        fn file(&self, rel: &str) -> String {
            let path = format!("{}/{rel}", self.0);
            fs::create_dir_all(Path::new(&path).parent().unwrap()).unwrap();
            fs::write(&path, "").unwrap();
            path
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn entry(key: &str, name: &str, location: Option<&str>) -> UninstallEntry {
        UninstallEntry {
            key: key.into(),
            display_name: Some(name.into()),
            install_location: location.map(str::to_string),
            ..UninstallEntry::default()
        }
    }

    #[test]
    fn the_apps_entry_loses_its_quotes() {
        let entries = [
            entry("Other", "Other", Some("C:\\Other")),
            entry(
                "Modrinth App",
                "Modrinth App",
                Some("\"C:\\Users\\me\\AppData\\Local\\Modrinth App\""),
            ),
        ];
        assert_eq!(
            install_location(&entries).as_deref(),
            Some("C:\\Users\\me\\AppData\\Local\\Modrinth App")
        );
        assert_eq!(
            install_location(&[entry("x", "Modrinth App", Some("\"\""))]),
            None
        );
        assert_eq!(install_location(&[]), None);
    }

    #[test]
    fn windows_program_and_data_folder() {
        let t = Temp::new("win");
        let exe = t.file("Local/Modrinth App/Modrinth App.exe");
        t.file("Roaming/ModrinthApp/app.db");
        let found = windows(
            None,
            Some(&format!("{}/Local", t.0)),
            Some(&format!("{}/Roaming", t.0)),
        );
        assert_eq!(found.data_dir, Some(format!("{}/Roaming/ModrinthApp", t.0)));
        assert_eq!(found.command.unwrap().program, exe);
    }

    #[test]
    fn windows_install_location_and_the_old_data_folder() {
        let t = Temp::new("win-old");
        let exe = t.file("D/Modrinth/Modrinth App.exe");
        t.file("Roaming/com.modrinth.theseus/app.db");
        // A data folder without a database does not count.
        fs::create_dir_all(format!("{}/Roaming/ModrinthApp", t.0)).unwrap();
        let found = windows(
            Some(&format!("{}/D/Modrinth/", t.0)),
            None,
            Some(&format!("{}/Roaming", t.0)),
        );
        assert_eq!(
            found.data_dir,
            Some(format!("{}/Roaming/com.modrinth.theseus", t.0))
        );
        assert_eq!(found.command.unwrap().program, exe);
        assert_eq!(windows(None, None, None), AppPaths::default());
    }

    #[test]
    fn linux_native_flatpak_or_program_only() {
        let t = Temp::new("linux");
        let home = format!("{}/home/me", t.0);
        let data = format!("{home}/.local/share");
        t.file("home/me/.var/app/com.modrinth.ModrinthApp/data/ModrinthApp/app.db");

        let found = unix(&t.0, Some(&home), Some(&data), false);
        assert_eq!(
            found.data_dir,
            Some(format!(
                "{home}/.var/app/com.modrinth.ModrinthApp/data/ModrinthApp"
            ))
        );
        let command = found.command.unwrap();
        assert_eq!(command.program, "flatpak");
        assert_eq!(command.prefix, ["run", "com.modrinth.ModrinthApp"]);

        let program = t.file("usr/bin/ModrinthApp");
        t.file("home/me/.local/share/ModrinthApp/app.db");
        let found = unix(&t.0, Some(&home), Some(&data), false);
        assert_eq!(found.data_dir, Some(format!("{data}/ModrinthApp")));
        assert_eq!(found.command.unwrap().program, program);
    }

    #[test]
    fn macos_bundle() {
        let t = Temp::new("mac");
        let data = format!("{}/Library/Application Support", t.0);
        let app = t.file("Applications/Modrinth App.app/Contents/MacOS/Modrinth App");
        t.file("Library/Application Support/ModrinthApp/app.db");
        let found = unix(&t.0, None, Some(&data), true);
        assert_eq!(found.command.unwrap().program, app);
        assert_eq!(found.data_dir, Some(format!("{data}/ModrinthApp")));
    }
}
