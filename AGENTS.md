# AGENTS.md

Guide for humans and coding agents working on the Questkeep plugin Modrinth (`modrinth`).

## Commands

| Task | Command |
|---|---|
| Format check / clippy / tests | `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` |
| Build `provider.wasm` (needs `rustup target add wasm32-wasip2`) | `pnpm build`, `./build.sh` or `./build.ps1` |
| Script tests (release tooling, zip, manifest rules) | `pnpm test` |
| Pack `dist/modrinth-<version>.zip` (checks `plugin.json`, prints sha256 and size) | `node scripts/pack.mjs` |
| Add a changeset (every user-visible PR) | `pnpm changeset add <major\|minor\|patch> "summary"` |
| Version, pending changesets, next version | `pnpm changeset status` |

CI (`.github/workflows/ci.yml`) and the release build run on `ubuntu-latest`.
Locally on Windows run cargo from PowerShell or cmd, not Git Bash (its `link` shadows MSVC's
`link.exe`); `build.ps1` is the Windows convenience script next to `build.sh`.
Never invoke `python` in scripts: on stock Windows it is a Microsoft Store stub that hangs.

## Layout

- `src/lib.rs`: the `Provider` (finding the app through the SDK: `known_folder`, the "Apps" list;
  database queries through `sqlite`, API requests through `http`; scan, categories, metadata,
  news, images, add-game options, launcher).
- `src/detect.rs`: where the Modrinth App is on Windows, Linux (also Flatpak) and macOS (program,
  data folder with `app.db`); pure logic over the paths the SDK gives, tested natively.
- `src/instances.rs`: the SQL for current (`instances`, `instance_links`, groups, hidden) and older
  (`profiles`) databases, turning query answers into games, the launch link
  (`modrinth://launch/instance/<id>`), icon files; no SDK calls, tested natively.
- `src/api.rs`: the Modrinth API answers (`/v2/project`, `/members`, `/version`,
  `/v3/organization`) and what Questkeep gets from them (metadata, news, images, plain text from
  the markdown/HTML bodies); no SDK calls, tested natively against recorded answers.
- `plugin.json`: manifest and permissions (`filesystem: "read"`, `registry: "read"`, `http:
  ["api.modrinth.com", "cdn.modrinth.com"]` (the second is the image host: Questkeep fetches image URLs only from declared hosts), `launcher.uriSchemes: ["modrinth"]`, `launcher.processNames: ["Modrinth App.exe"]` for "Close launcher after
  playing"). `scripts/manifest.mjs` checks it with the plugin host's rules. `icon.svg`: the
  plugin's icon (Settings > Plugins and the registry listing); `store-icon.svg`: the one-colour
  (`currentColor`) icon compiled in as `icon_svg()`. Both are drawn for this plugin (not Modrinth's
  logo: it has no free license).
- `Cargo.toml`: the SDK is a git dependency pinned to a Questkeep release tag (how to bump it, and how
  to build against a local Questkeep checkout, is explained there).
- `registry/meta.json` and `registry/min-app`: the registry listing and the lowest Questkeep
  version that runs the plugin. `scripts/`: `pack.mjs`, `manifest.mjs`, `zip.mjs`, `release/`
  (changesets, registry entry). `docs/RELEASING.md` describes the release.

## How the Modrinth App works (what the plugin relies on)

- Data folder `ModrinthApp` (formerly `com.modrinth.theseus`) with `app.db` (SQLite, WAL; the SDK
  reads a temporary copy when the app holds a lock). `settings.custom_dir` moves the app directory,
  and with it `profiles/<instance path>`.
- Current schema: `instances(id 'local:<uuid>', path, name, icon_path, install_stage,
  last_played [unix s], submitted_time_played + recent_time_played [s])`, `instance_links
  (instance_id, link_kind, modrinth_project_id)`, `instance_groups` +
  `instance_group_memberships`, `hidden_instances(instance_id)`. Only `install_stage =
  'installed'` is listed. Older versions: one `profiles` table keyed by `path`, `groups` as JSON,
  `linked_project_id`.
- `modrinth://launch/instance/<id>` (path segment percent-encoded) starts the instance: see
  `apps/app/src/api/shortcuts/mod.rs` and `packages/app-lib/src/api/handler.rs` in
  [modrinth/code](https://github.com/modrinth/code). The app starts Minecraft in the instance folder (`current_dir`, see
  `packages/app-lib/src/launcher/mod.rs`) with `--gameDir <folder>`; Questkeep tracks it with
  `TrackingMode::CommandLine` on that folder. Not by the name `javaw.exe`: the app runs it briefly
  for a Java check (`JavaInfo`) before every launch, and every Java program shares it.

## Conventions

- **Game ids are the app's instance ids** (`local:<uuid>`; the folder name for databases of old
  app versions). Never change them: a change turns existing games into new ones and loses their
  playtime, categories and launch profiles.
- Paths reported to Questkeep are paths below `/host` (`/host/c/Users/...`), never with a `..`
  part (it is not translated). Paths read from the app's database go through `host_path`.
- API requests send the `User-Agent` Modrinth asks for; only `api.modrinth.com` is declared.
  Image URLs (`cdn.modrinth.com`) are fetched by Questkeep itself.
- **Add game menu:** the options are `add` entries ("Add" submenu, quick access ids
  `add:modrinth/<option>`). The pinned SDK also has "Buy from" and "Activate on" sections
  (`AddGameOption::buy`, `::activate`, see `docs/superpowers/specs/2026-11-27-title-bar-menu-design.md`
  in Questkeep);
  Modrinth sells nothing and has no product keys, so the plugin needs neither. Option ids
  (`new-instance`, `browse-modpacks`) are stored in users' quick-access settings: never rename them.
- **Toolchain pins:** `mise.toml` pins exact versions; `.github/workflows/update-toolchain.yml`
  (calls `questkeep/workflows`) lists every pinned tool in its `tools` input with a version label.
  **When you add or remove a tool in `mise.toml`, update that list in the same change.**
- No `unwrap()`/`expect()` outside tests.
- Conventional Commits. Every user-visible change adds a changeset; docs/CI-only changes do not.
- The plugin `id` never changes. The plugin needs Questkeep 0.8.0 (`registry/min-app`): the add-game
  options that open the launcher or a web page are new there.
- Declare the minimum permissions. See
  [PLUGINS.md](https://github.com/questkeep/questkeep/blob/main/docs/PLUGINS.md) and the wiki's
  [Plugin Manifest Reference](https://github.com/questkeep/questkeep/wiki/Plugin-Manifest-Reference).
- Never commit `provider.wasm`, `dist/` or `target/`: they are build output.
