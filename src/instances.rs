//! The Modrinth App's instances: what its database (`app.db`) says about them, and what Questkeep
//! gets for each. No SDK calls in here (only its model types and the shape of a query answer), so
//! `cargo test` covers it natively.
//!
//! The app keeps its instances in SQLite. Current versions have an `instances` table (`id` such as
//! `local:<uuid>`, `path` = the folder name below `<app dir>/profiles`, `name`, `icon_path`,
//! `install_stage`, `last_played` in Unix seconds, `submitted_time_played` +
//! `recent_time_played` in seconds), `instance_links` (the Modrinth project a modpack instance
//! came from), instance groups and hidden instances. Older versions had one `profiles` table keyed
//! by the folder name with the groups as a JSON list. `settings.custom_dir` moves the app
//! directory (and with it `profiles`).
//!
//! An instance is started with the link `modrinth://launch/instance/<id>`, the one the app's own
//! "Create shortcut" writes; Minecraft then runs in Java, which is what Questkeep tracks.

use std::collections::HashMap;

use chrono::DateTime;
use questkeep_plugin_sdk::model::{ImportedGame, PlayAction, TrackingMode};
use questkeep_plugin_sdk::sqlite::Rows;
use serde_json::Value;

/// The instances of current app versions, with the Modrinth project of modpack instances.
pub const INSTANCES_SQL: &str = "SELECT i.id, i.path, i.name, i.icon_path, i.install_stage, \
     i.last_played, i.submitted_time_played, i.recent_time_played, l.modrinth_project_id \
     FROM instances i LEFT JOIN instance_links l ON l.instance_id = i.id";
/// The instances of older app versions (`profiles`, keyed by the folder name).
pub const LEGACY_SQL: &str = "SELECT path AS id, path, name, icon_path, install_stage, \
     last_played, submitted_time_played, recent_time_played, \
     linked_project_id AS modrinth_project_id, groups FROM profiles";
/// The same with only the columns every old version had.
pub const LEGACY_MINIMAL_SQL: &str =
    "SELECT path AS id, path, name, icon_path, install_stage FROM profiles";
/// Instance id and group name, one row per membership (current versions).
pub const GROUPS_SQL: &str = "SELECT m.instance_id, g.name FROM instance_group_memberships m \
     JOIN instance_groups g ON g.id = m.group_id";
/// Instances the user hid in the app (current versions).
pub const HIDDEN_SQL: &str = "SELECT instance_id FROM hidden_instances";
/// The app directory the user chose, if any.
pub const CUSTOM_DIR_SQL: &str = "SELECT custom_dir FROM settings";

/// Turns a path written by the app (a path of this PC) into one the plugin can read; `None` when
/// it cannot see it. In Questkeep this is the SDK's `host_path`.
pub type PathMapper = fn(&str) -> Option<String>;

/// One instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Instance {
    /// The app's id (`local:<uuid>`, or the folder name in old versions): the game id.
    pub id: String,
    /// The folder name below `profiles`.
    pub path: String,
    pub name: String,
    /// The icon file as the app wrote it (a path of this PC).
    pub icon_path: Option<String>,
    pub installed: bool,
    pub last_played: Option<i64>,
    pub seconds_played: Option<u64>,
    /// The Modrinth project of a modpack instance.
    pub project_id: Option<String>,
    /// Group names (old versions keep them with the instance).
    pub groups: Vec<String>,
}

/// One row of a query answer by column name.
struct Row<'a> {
    columns: &'a [String],
    values: &'a [Value],
}

impl Row<'_> {
    fn get(&self, column: &str) -> Option<&Value> {
        let index = self.columns.iter().position(|c| c == column)?;
        self.values.get(index).filter(|v| !v.is_null())
    }

    fn text(&self, column: &str) -> Option<String> {
        let value = self.get(column)?;
        let text = match value {
            Value::String(s) => s.trim().to_string(),
            Value::Number(n) => n.to_string(),
            _ => return None,
        };
        Some(text).filter(|t| !t.is_empty())
    }

    fn int(&self, column: &str) -> Option<i64> {
        match self.get(column)? {
            Value::Number(n) => n.as_i64(),
            Value::String(s) => s.trim().parse().ok(),
            _ => None,
        }
    }
}

fn rows(table: &Rows) -> impl Iterator<Item = Row<'_>> {
    table.rows.iter().map(|values| Row {
        columns: &table.columns,
        values,
    })
}

/// A JSON list of strings kept as text (old versions' `groups`).
fn string_list(text: Option<String>) -> Vec<String> {
    text.and_then(|t| serde_json::from_str::<Vec<String>>(&t).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|g| g.trim().to_string())
        .filter(|g| !g.is_empty())
        .collect()
}

/// Unix seconds; a value that only makes sense as milliseconds is converted.
fn seconds(value: i64) -> i64 {
    if value > 100_000_000_000 {
        value / 1000
    } else {
        value
    }
}

/// The instances of a query answer ([`INSTANCES_SQL`] or one of the legacy queries), sorted by
/// name. Rows without an id or folder are skipped.
pub fn parse_instances(table: &Rows) -> Vec<Instance> {
    let mut instances: Vec<Instance> = rows(table)
        .filter_map(|row| {
            let path = row.text("path")?;
            let id = row.text("id")?;
            let played = match (
                row.int("submitted_time_played"),
                row.int("recent_time_played"),
            ) {
                (None, None) => None,
                (a, b) => {
                    Some(u64::try_from(a.unwrap_or(0).max(0) + b.unwrap_or(0).max(0)).unwrap_or(0))
                }
            };
            Some(Instance {
                name: row.text("name").unwrap_or_else(|| path.clone()),
                icon_path: row.text("icon_path"),
                installed: row
                    .text("install_stage")
                    .is_none_or(|stage| stage == "installed"),
                last_played: row.int("last_played").filter(|&t| t > 0).map(seconds),
                seconds_played: played.filter(|&s| s > 0),
                project_id: row.text("modrinth_project_id"),
                groups: string_list(row.text("groups")),
                id,
                path,
            })
        })
        .collect();
    instances.sort_by_cached_key(|i| (i.name.to_lowercase(), i.id.clone()));
    instances.dedup_by(|a, b| a.id == b.id);
    instances
}

/// The first column of every row, as text (hidden instances, the custom directory).
pub fn first_column(table: &Rows) -> Vec<String> {
    rows(table)
        .filter_map(|row| row.text(table.columns.first()?))
        .collect()
}

/// Instance id -> group names, from [`GROUPS_SQL`].
pub fn parse_groups(table: &Rows) -> HashMap<String, Vec<String>> {
    let mut groups: HashMap<String, Vec<String>> = HashMap::new();
    for row in rows(table) {
        if let (Some(id), Some(name)) = (row.text("instance_id"), row.text("name")) {
            groups.entry(id).or_default().push(name);
        }
    }
    groups
}

/// Encodes one path segment of a URL (RFC 3986: unreserved characters, sub-delims, `:` and `@`
/// stay as they are).
pub fn encode_segment(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        let keep = byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'.'
                    | b'_'
                    | b'~'
                    | b'!'
                    | b'$'
                    | b'&'
                    | b'\''
                    | b'('
                    | b')'
                    | b'*'
                    | b'+'
                    | b','
                    | b';'
                    | b'='
                    | b':'
                    | b'@'
            );
        if keep {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The link that starts the instance in the Modrinth App.
pub fn launch_url(instance_id: &str) -> String {
    format!("modrinth://launch/instance/{}", encode_segment(instance_id))
}

/// The Modrinth App on this machine, as far as the instances need it.
#[derive(Debug, Clone)]
pub struct Library {
    /// The folder holding the instance folders (`<app dir>/profiles`), as the plugin sees it.
    pub profiles_dir: String,
    pub visible: PathMapper,
}

impl Library {
    /// `profiles` below the app directory the user chose (`custom_dir`, a path of this PC), or
    /// below the data folder.
    pub fn new(data_dir: &str, custom_dir: Option<&str>, visible: PathMapper) -> Self {
        let base = custom_dir
            .and_then(visible)
            .unwrap_or_else(|| data_dir.to_string());
        Self {
            profiles_dir: format!("{}/profiles", base.trim_end_matches('/')),
            visible,
        }
    }

    /// The instance's folder, when its name is one folder name.
    pub fn instance_dir(&self, instance: &Instance) -> Option<String> {
        let path = instance.path.as_str();
        (!path.is_empty() && !path.contains(['/', '\\']) && path != "." && path != "..")
            .then(|| format!("{}/{path}", self.profiles_dir))
    }

    /// The play action: the app's launch link, tracked by the process that runs in the instance
    /// folder (the app starts Minecraft there, with `--gameDir <folder>`). Not by the name
    /// `javaw.exe`: the app runs that briefly for its Java check before every launch, and other
    /// Java programs share it.
    pub fn play_action(&self, instance: &Instance) -> PlayAction {
        PlayAction {
            tracking: TrackingMode::CommandLine,
            tracking_path: self.instance_dir(instance),
            ..PlayAction::uri(launch_url(&instance.id))
        }
    }

    pub fn to_game(&self, instance: &Instance) -> ImportedGame {
        ImportedGame {
            install_dir: self.instance_dir(instance),
            play_action: Some(self.play_action(instance)),
            playtime_seconds: instance.seconds_played,
            last_played: instance
                .last_played
                .and_then(|t| DateTime::from_timestamp(t, 0)),
            ..ImportedGame::installed(instance.id.clone(), instance.name.clone())
        }
    }

    /// The instance's own icon files that exist, best first: the icon the app shows, then an
    /// `icon.png` in the instance folder (a modpack's own icon).
    pub fn icon_files(&self, instance: &Instance) -> Vec<String> {
        let mut files: Vec<String> = Vec::new();
        if let Some(icon) = instance.icon_path.as_deref().and_then(self.visible) {
            files.push(icon);
        }
        if let Some(dir) = self.instance_dir(instance) {
            files.push(format!("{dir}/icon.png"));
        }
        files.retain(|f| std::path::Path::new(f).is_file());
        files.dedup();
        files
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::json;

    use super::*;

    fn table(columns: &[&str], rows: Vec<Vec<Value>>) -> Rows {
        Rows {
            columns: columns.iter().map(|c| c.to_string()).collect(),
            rows,
        }
    }

    fn same(path: &str) -> Option<String> {
        Some(path.replace('\\', "/"))
    }

    const COLUMNS: [&str; 9] = [
        "id",
        "path",
        "name",
        "icon_path",
        "install_stage",
        "last_played",
        "submitted_time_played",
        "recent_time_played",
        "modrinth_project_id",
    ];

    #[test]
    fn reads_current_instances() {
        let answer = table(
            &COLUMNS,
            vec![
                vec![
                    json!("local:2f9c"),
                    json!("Cobblemon Official Modpack [Fabric]"),
                    json!("Cobblemon Official Modpack [Fabric]"),
                    json!("C:\\icons\\ddc5.png"),
                    json!("installed"),
                    json!(1_795_810_279),
                    json!(3600),
                    json!(120),
                    json!("5FFgwNNP"),
                ],
                vec![
                    json!("local:aaaa"),
                    json!("Vanilla"),
                    json!(null),
                    json!(null),
                    json!("pack_installing"),
                    json!(null),
                    json!(0),
                    json!(0),
                    json!(null),
                ],
                // No folder: skipped.
                vec![json!("local:x"), json!(null)],
            ],
        );
        let instances = parse_instances(&answer);
        assert_eq!(instances.len(), 2);
        let cobblemon = &instances[0];
        assert_eq!(cobblemon.id, "local:2f9c");
        assert_eq!(cobblemon.seconds_played, Some(3720));
        assert_eq!(cobblemon.last_played, Some(1_795_810_279));
        assert_eq!(cobblemon.project_id.as_deref(), Some("5FFgwNNP"));
        assert!(cobblemon.installed);
        let vanilla = &instances[1];
        assert_eq!(vanilla.name, "Vanilla", "the folder name stands in");
        assert!(!vanilla.installed);
        assert_eq!(vanilla.seconds_played, None);
    }

    #[test]
    fn reads_old_profiles_with_their_groups() {
        let answer = table(
            &[
                "id",
                "path",
                "name",
                "install_stage",
                "last_played",
                "groups",
            ],
            vec![vec![
                json!("Old Pack"),
                json!("Old Pack"),
                json!("Old Pack"),
                json!("installed"),
                json!(1_700_000_000_000_i64),
                json!("[\"Favorites\", \" \"]"),
            ]],
        );
        let instances = parse_instances(&answer);
        assert_eq!(instances[0].groups, ["Favorites"]);
        assert_eq!(instances[0].last_played, Some(1_700_000_000), "millis");
    }

    #[test]
    fn groups_hidden_and_settings() {
        let groups = parse_groups(&table(
            &["instance_id", "name"],
            vec![
                vec![json!("local:a"), json!("Favorites")],
                vec![json!("local:a"), json!("Tech")],
                vec![json!("local:b"), json!(null)],
            ],
        ));
        assert_eq!(groups["local:a"], ["Favorites", "Tech"]);
        assert!(!groups.contains_key("local:b"));
        let custom = first_column(&table(&["custom_dir"], vec![vec![json!(null)]]));
        assert!(custom.is_empty());
    }

    #[test]
    fn launch_links_encode_the_id() {
        assert_eq!(
            launch_url("local:2f9cf606-8003"),
            "modrinth://launch/instance/local:2f9cf606-8003"
        );
        assert_eq!(
            launch_url("My Pack [Fabric]/ü"),
            "modrinth://launch/instance/My%20Pack%20%5BFabric%5D%2F%C3%BC"
        );
    }

    #[test]
    fn games_live_in_the_profiles_folder() {
        let library = Library::new("/host/c/AppData/ModrinthApp", None, same);
        assert_eq!(library.profiles_dir, "/host/c/AppData/ModrinthApp/profiles");
        let moved = Library::new("/data", Some("D:\\Modrinth\\"), |p| {
            questkeep_plugin_sdk::host_path(p)
        });
        assert_eq!(moved.profiles_dir, "/host/d/Modrinth/profiles");

        let instance = Instance {
            id: "local:1".into(),
            path: "Pack".into(),
            name: "My Pack".into(),
            icon_path: None,
            installed: true,
            last_played: Some(1_700_000_000),
            seconds_played: Some(60),
            project_id: None,
            groups: Vec::new(),
        };
        let game = library.to_game(&instance);
        assert_eq!(game.source_game_id, "local:1");
        assert_eq!(game.name, "My Pack");
        assert_eq!(
            game.install_dir.as_deref(),
            Some("/host/c/AppData/ModrinthApp/profiles/Pack")
        );
        assert_eq!(game.playtime_seconds, Some(60));
        assert_eq!(game.last_played.unwrap().timestamp(), 1_700_000_000);
        let action = game.play_action.unwrap();
        assert_eq!(action.target, "modrinth://launch/instance/local:1");
        assert_eq!(action.tracking, TrackingMode::CommandLine);
        assert_eq!(
            action.tracking_path.as_deref(),
            Some("/host/c/AppData/ModrinthApp/profiles/Pack"),
            "the instance folder, where the app starts Minecraft"
        );

        let escaping = Instance {
            path: "../x".into(),
            ..instance
        };
        assert_eq!(library.instance_dir(&escaping), None);
    }

    #[test]
    fn icons_that_exist() {
        let dir = std::env::temp_dir().join(format!("modrinth-icons-{}", std::process::id()));
        let root = dir.to_string_lossy().replace('\\', "/");
        fs::create_dir_all(dir.join("profiles/Pack")).unwrap();
        fs::write(dir.join("profiles/Pack/icon.png"), "png").unwrap();
        fs::write(dir.join("cached.png"), "png").unwrap();
        let library = Library::new(&root, None, same);
        let instance = Instance {
            id: "local:1".into(),
            path: "Pack".into(),
            name: "Pack".into(),
            icon_path: Some(format!("{root}/cached.png")),
            installed: true,
            last_played: None,
            seconds_played: None,
            project_id: None,
            groups: Vec::new(),
        };
        assert_eq!(
            library.icon_files(&instance),
            [
                format!("{root}/cached.png"),
                format!("{root}/profiles/Pack/icon.png")
            ]
        );
        let missing = Instance {
            icon_path: Some(format!("{root}/gone.png")),
            path: "Other".into(),
            ..instance
        };
        assert!(library.icon_files(&missing).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }
}
