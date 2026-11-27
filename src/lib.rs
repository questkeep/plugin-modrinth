//! Questkeep store plugin for the Modrinth App (<https://modrinth.com/app>): every Minecraft
//! instance is a game.
//!
//! - [`detect`] finds the app (program and data folder), [`instances`] reads its database and
//!   turns instances into games, [`api`] reads the Modrinth API; all three are tested natively.
//!   This file is the [`Provider`] that wires them to what the SDK offers.
//! - Instances are started with the app's own launch link (`modrinth://launch/instance/<id>`, the
//!   one its "Create shortcut" writes) and tracked by Minecraft's Java process; the app records
//!   the playtime too, which Questkeep merges.
//! - Modpack instances get their description, links, categories and changelog (as news) from
//!   modrinth.com (`permissions.http`: `api.modrinth.com` only), and their icon and gallery
//!   images.
//! - The app's instance groups become Questkeep categories.
//! - "Add game" offers a new instance (opens the app, where its "+" button creates one) and a
//!   modpack from the website (whose Install button hands the pack to the app); Questkeep then
//!   imports the new instance by itself.
#![cfg_attr(test, allow(clippy::unwrap_used))]

pub mod api;
pub mod detect;
pub mod instances;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use questkeep_plugin_sdk::model::{
    AddGameOption, GameMetadata, GameNews, ImportedGame, LauncherClose, LauncherProcess, PlayAction,
};
use questkeep_plugin_sdk::settings::{StoreOption, StoreSettings};
use questkeep_plugin_sdk::{
    HOST_ROOT, ImageCandidate, Platform, Provider, ProviderError, export_provider, host_path, http,
    known_folder, log, platform, registry, sqlite,
};
use serde::de::DeserializeOwned;

use api::{Member, Organization, Project, Version};
use detect::AppPaths;
use instances::{Instance, Library};

/// The store id and the plugin's id (`plugin.json`); games are stored with it, so it never
/// changes.
pub const ID: &str = "modrinth";
const NAME: &str = "Modrinth";
/// The store's logo: a monochrome SVG drawn with `currentColor`.
const ICON: &str = include_str!("../store-icon.svg");
/// Sent with every API request, as Modrinth asks of API clients.
const USER_AGENT: &str = concat!(
    "questkeep-plugin-modrinth/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/questkeep/plugin-modrinth)"
);
/// The store option that lists the instances hidden in the app too.
pub const INCLUDE_HIDDEN: &str = "includeHidden";
/// Add-game option ids.
const NEW_INSTANCE: &str = "new-instance";
const BROWSE_MODPACKS: &str = "browse-modpacks";
const MODPACKS_URL: &str = "https://modrinth.com/discover/modpacks";

/// Looks for the app in the usual places for this platform.
fn find() -> AppPaths {
    if platform() == Platform::Windows {
        let install_dir = match registry::uninstall_entries() {
            Ok(entries) => detect::install_location(&entries).and_then(|d| host_path(&d)),
            Err(err) => {
                log::warn(format!("could not read the Apps list: {err}"));
                None
            }
        };
        detect::windows(
            install_dir.as_deref(),
            known_folder("local-app-data").as_deref(),
            known_folder("app-data").as_deref(),
        )
    } else {
        detect::unix(
            HOST_ROOT,
            known_folder("home").as_deref(),
            known_folder("data").as_deref(),
            platform() == Platform::MacOs,
        )
    }
}

/// `GET url` from the Modrinth API as JSON; `Ok(None)` for 404.
fn get_json<T: DeserializeOwned>(url: &str) -> Result<Option<T>, ProviderError> {
    let response = http::request(http::Request::new("GET", url).header("User-Agent", USER_AGENT))?;
    match response.status {
        404 => Ok(None),
        _ if response.is_success() => response.json().map(Some),
        status => Err(ProviderError::Network(format!(
            "modrinth.com answered {status} for {url}"
        ))),
    }
}

/// One query on the app's database.
fn query(db: &str, sql: &str) -> Result<sqlite::Rows, ProviderError> {
    sqlite::query(db, sql, &[])
}

#[derive(Default)]
struct ModrinthStore {
    /// The app, found once: `configure`, which Questkeep calls before every scan, looks again.
    found: RefCell<Option<AppPaths>>,
    include_hidden: Cell<bool>,
    /// Projects already fetched, by project id (they change rarely; dropped on reload).
    projects: RefCell<HashMap<String, Project>>,
}

impl ModrinthStore {
    fn app(&self) -> AppPaths {
        self.found.borrow_mut().get_or_insert_with(find).clone()
    }

    fn db(&self) -> Result<String, ProviderError> {
        self.app()
            .data_dir
            .map(|d| format!("{d}/app.db"))
            .ok_or_else(|| ProviderError::NotFound("The Modrinth App was not found".into()))
    }

    /// The library (where instance folders are) and every instance the database lists.
    fn read(&self) -> Result<(Library, Vec<Instance>), ProviderError> {
        let db = self.db()?;
        let data_dir = db.trim_end_matches("/app.db").to_string();
        let custom_dir = query(&db, instances::CUSTOM_DIR_SQL)
            .ok()
            .and_then(|rows| instances::first_column(&rows).into_iter().next());
        let library = Library::new(
            &data_dir,
            custom_dir.as_deref(),
            platform() == Platform::Windows,
            host_path,
        );
        let rows = query(&db, instances::INSTANCES_SQL)
            .or_else(|current| {
                query(&db, instances::LEGACY_SQL)
                    .or_else(|_| query(&db, instances::LEGACY_MINIMAL_SQL))
                    .map_err(|_| current)
            })
            .map_err(|err| {
                ProviderError::Io(format!(
                    "Could not read the Modrinth App's instances: {err}"
                ))
            })?;
        Ok((library, instances::parse_instances(&rows)))
    }

    /// Instances the user hid in the app (none in older versions).
    fn hidden(&self) -> Vec<String> {
        self.db()
            .and_then(|db| query(&db, instances::HIDDEN_SQL))
            .map(|rows| instances::first_column(&rows))
            .unwrap_or_default()
    }

    fn instance(&self, id: &str) -> Option<(Library, Instance)> {
        let (library, list) = self.read().ok()?;
        let instance = list.into_iter().find(|i| i.id == id)?;
        Some((library, instance))
    }

    /// The Modrinth project of a modpack instance, fetched once.
    fn project(&self, source_game_id: &str) -> Result<Option<Project>, ProviderError> {
        let Some(project_id) = self
            .instance(source_game_id)
            .and_then(|(_, i)| i.project_id)
            .filter(|id| api::valid_id(id))
        else {
            return Ok(None);
        };
        if let Some(project) = self.projects.borrow().get(&project_id) {
            return Ok(Some(project.clone()));
        }
        let project: Option<Project> = get_json(&api::project_url(&project_id))?;
        if let Some(project) = &project {
            self.projects
                .borrow_mut()
                .insert(project_id, project.clone());
        }
        Ok(project)
    }

    /// The icon files of the instance, then the project's icon.
    fn icons(&self, source_game_id: &str) -> Vec<ImageCandidate> {
        let mut candidates: Vec<ImageCandidate> = self
            .instance(source_game_id)
            .map(|(library, instance)| library.icon_files(&instance))
            .unwrap_or_default()
            .into_iter()
            .map(ImageCandidate::File)
            .collect();
        match self.project(source_game_id) {
            Ok(Some(project)) => candidates.extend(project.icon().map(ImageCandidate::Url)),
            Ok(None) => {}
            Err(err) => log::warn(format!("no Modrinth icon for {source_game_id}: {err}")),
        }
        candidates
    }
}

impl Provider for ModrinthStore {
    fn id(&self) -> String {
        ID.into()
    }

    fn name(&self) -> String {
        NAME.into()
    }

    fn icon_svg(&self) -> String {
        ICON.into()
    }

    /// Looks for the app again (it may have been installed or moved since the last sync).
    fn configure(&self, config: &serde_json::Value) {
        *self.found.borrow_mut() = None;
        self.include_hidden.set(config[INCLUDE_HIDDEN] == true);
    }

    fn can_scan(&self) -> bool {
        self.app().data_dir.is_some()
    }

    /// Installed means the app's database is there: instances start through its link, which works
    /// whether or not the program was found.
    fn is_installed(&self) -> bool {
        self.can_scan()
    }

    fn settings(&self) -> StoreSettings {
        StoreSettings {
            options: vec![StoreOption {
                key: INCLUDE_HIDDEN.into(),
                label: "Include hidden instances".into(),
                hint: "Also list the instances you hid in the Modrinth App.".into(),
            }],
            ..StoreSettings::default()
        }
    }

    /// Starts the app itself (with the Flatpak prefix, if any), when the program was found.
    fn launcher(&self) -> Option<PlayAction> {
        let command = self.app().command?;
        let mut action = PlayAction::file(command.program);
        action.args = Some(command.prefix.join(" ")).filter(|a| !a.is_empty());
        Some(action)
    }

    /// The app's window on Windows (declared in `permissions.launcher.processNames`).
    fn launcher_process(&self) -> Option<LauncherProcess> {
        (platform() == Platform::Windows).then(|| LauncherProcess {
            process_names: vec![detect::WINDOWS_EXE.into()],
            close: LauncherClose::CloseWindows {
                process_names: Vec::new(),
            },
        })
    }

    /// "New Modrinth instance" opens the app (its "+" button creates an instance); "Modpack from
    /// Modrinth" opens the modpacks on modrinth.com, whose Install button hands the pack to the
    /// app. Questkeep then watches for the new instance and imports it.
    fn add_game_options(&self) -> Vec<AddGameOption> {
        let mut options = Vec::new();
        if self.app().command.is_some() {
            options.push(
                AddGameOption::new(NEW_INSTANCE, "New Modrinth instance").opening_launcher(""),
            );
        }
        options.push(
            AddGameOption::new(BROWSE_MODPACKS, "Modpack from Modrinth")
                .opening_browser(MODPACKS_URL),
        );
        options
    }

    fn scan_installed(&self) -> Result<Vec<ImportedGame>, ProviderError> {
        let (library, list) = self.read()?;
        let hidden = if self.include_hidden.get() {
            Vec::new()
        } else {
            self.hidden()
        };
        let games: Vec<ImportedGame> = list
            .iter()
            .filter(|i| i.installed && !hidden.contains(&i.id))
            .map(|i| library.to_game(i))
            .collect();
        log::info(format!("found {} Modrinth App instances", games.len()));
        Ok(games)
    }

    /// The app's instance groups ("Favorites" and the user's own).
    fn scan_categories(
        &self,
        _config: &serde_json::Value,
    ) -> Result<Option<HashMap<String, Vec<String>>>, ProviderError> {
        let (_, list) = self.read()?;
        let mut groups: HashMap<String, Vec<String>> = list
            .iter()
            .filter(|i| !i.groups.is_empty())
            .map(|i| (i.id.clone(), i.groups.clone()))
            .collect();
        if let Ok(rows) = query(&self.db()?, instances::GROUPS_SQL) {
            for (id, names) in instances::parse_groups(&rows) {
                groups.entry(id).or_default().extend(names);
            }
        }
        Ok(Some(groups))
    }

    fn metadata(&self, source_game_id: &str) -> Result<Option<GameMetadata>, ProviderError> {
        let Some(project) = self.project(source_game_id)? else {
            return Ok(None);
        };
        let organization: Option<Organization> = match &project.organization {
            Some(org) if api::valid_id(org) => get_json(&api::organization_url(org))
                .unwrap_or_else(|err| {
                    log::warn(format!(
                        "could not read the organization of {}: {err}",
                        project.id
                    ));
                    None
                }),
            _ => None,
        };
        let members: Vec<Member> = if organization.is_some() {
            Vec::new()
        } else {
            get_json(&api::members_url(&project.id))?.unwrap_or_default()
        };
        Ok(Some(project.metadata(api::developers(
            organization.as_ref(),
            &members,
        ))))
    }

    /// The modpack's newest versions with their changelogs.
    fn news(&self, source_game_id: &str) -> Result<Option<GameNews>, ProviderError> {
        let Some(project) = self.project(source_game_id)? else {
            return Ok(None);
        };
        let versions: Vec<Version> = get_json(&api::versions_url(&project.id))?.unwrap_or_default();
        Ok(Some(api::news(&project, &versions)))
    }

    fn icon_candidates(&self, source_game_id: &str) -> Vec<ImageCandidate> {
        self.icons(source_game_id)
    }

    /// The instance's square icon: a stand-in until a real cover is found.
    fn cover_candidates(&self, source_game_id: &str) -> Vec<ImageCandidate> {
        self.icons(source_game_id)
    }

    fn covers_are_low_quality(&self, _source_game_id: &str) -> bool {
        true
    }

    /// The modpack's gallery on modrinth.com.
    fn background_candidates(&self, source_game_id: &str) -> Vec<ImageCandidate> {
        match self.project(source_game_id) {
            Ok(project) => project
                .map(|p| p.backgrounds())
                .unwrap_or_default()
                .into_iter()
                .map(ImageCandidate::Url)
                .collect(),
            Err(err) => {
                log::warn(format!("no Modrinth gallery for {source_game_id}: {err}"));
                Vec::new()
            }
        }
    }
}

export_provider!(ModrinthStore);

#[cfg(test)]
mod tests {
    use questkeep_plugin_sdk::model::{AddGameSection, AddGameTarget};

    use super::*;

    #[test]
    fn describes_itself() {
        let store = ModrinthStore::default();
        assert_eq!(store.id(), "modrinth");
        assert_eq!(store.name(), "Modrinth");
        assert!(store.icon_svg().starts_with("<svg"));
        assert!(store.icon_svg().contains("currentColor"));
        assert!(!store.has_account());
        assert!(store.covers_are_low_quality("x"));
        assert_eq!(store.settings().options[0].key, INCLUDE_HIDDEN);
        assert!(USER_AGENT.starts_with("questkeep-plugin-modrinth/0."));
    }

    #[test]
    fn natively_the_app_is_not_found() {
        // Native tests see no known folders.
        let store = ModrinthStore::default();
        assert!(!store.can_scan() && !store.is_installed());
        assert!(store.launcher().is_none());
        assert!(matches!(
            store.scan_installed(),
            Err(ProviderError::NotFound(_))
        ));
        assert!(store.icon_candidates("local:x").is_empty());
        assert_eq!(store.metadata("local:x"), Ok(None));
        // Without the program only the website option is left.
        let options = store.add_game_options();
        assert_eq!(options.len(), 1);
        assert_eq!(
            options[0].section,
            AddGameSection::Add,
            "no shop, no product keys"
        );
        assert_eq!(
            options[0].opens,
            AddGameTarget::Browser {
                url: MODPACKS_URL.into()
            }
        );
        store.configure(&serde_json::json!({ INCLUDE_HIDDEN: true }));
        assert!(store.include_hidden.get());
        assert!(store.found.borrow().is_none());
    }
}
