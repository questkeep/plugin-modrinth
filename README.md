# Modrinth

Lists your [Modrinth App](https://modrinth.com/app) instances (Minecraft modpacks and your own
instances) in [Questkeep](https://github.com/questkeep/questkeep), one game per instance, and starts
them through the Modrinth App.

A Questkeep plugin: store. Needs Questkeep 0.8.0 or newer.

## What it does

- **Games:** every installed instance of the Modrinth App, with its name, folder, icon, running time
  and last played date (the app's own playtime is merged with Questkeep's). Instances you hid in the
  app are left out unless you tick **Include hidden instances** (Settings, Stores, Modrinth).
- **Play:** Questkeep opens the app's launch link for the instance (`modrinth://launch/instance/…`,
  the same link the app's "Create shortcut" writes), so the app starts Minecraft with your account
  and settings. The session is the Java process that runs in the
  instance's folder, so other Java programs (or a second instance) don't count.
- **Details from modrinth.com** for modpack instances: description, authors, categories, loader,
  license, links (Modrinth page, source, issues, wiki, Discord, donations), the icon and the gallery
  as background, and the latest versions with their changelogs as news.
- **Categories:** the app's instance groups (Favorites and your own) become Questkeep categories.
- **Add game menu:** **New Modrinth instance** opens the app, where its "+" button creates one;
  **Modpack from Modrinth** opens the modpacks on modrinth.com, whose Install button hands the pack
  to the app. Either way Questkeep watches for the new instance and adds it by itself.
- **Open launcher** starts the Modrinth App, and **Close launcher after playing** can close it again
  (Windows).

Where it looks: the app's data folder (`%APPDATA%\ModrinthApp`, `~/.local/share/ModrinthApp`, the
Flatpak's, or `~/Library/Application Support/ModrinthApp`; also the older `com.modrinth.theseus`)
and the app directory you chose in the app's settings.

### Permissions

- `filesystem: "read"` and `registry: "read"`: to find the app and read its database and instance
  folders (read-only).
- `http: ["api.modrinth.com", "cdn.modrinth.com"]`: the modpacks' details, and the host of their icons and
  gallery images. Nothing about you or your PC is sent.
- `launcher.uriSchemes: ["modrinth"]`: to start an instance through the app's `modrinth://` link.
- `launcher.processNames: ["Modrinth App.exe"]`: to close the app after playing, when you ask for it.

## Install

- **From the plugin browser** (once the plugin is listed in the registry): Questkeep, Settings,
  Plugins, Browse plugins…, search for "Modrinth", Install.
- **From a zip:** download `modrinth-<version>.zip` from the
  [releases](https://github.com/questkeep/plugin-modrinth/releases), then Settings, Plugins, "Install
  from file…".

## Develop

Needs [Node.js](https://nodejs.org) 26 or newer, [Rust](https://rustup.rs) and
`rustup target add wasm32-wasip2` (or just `mise install`).

- `pnpm build` writes `provider.wasm` next to `plugin.json`.
- In Questkeep: Settings, Plugins, **Install from folder…**, choose this folder, and turn on
  **Reload on change** in the plugin's row; build again after each change.
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` check the Rust
  code; `pnpm test` the release tooling and the manifest rules. `node scripts/pack.mjs` writes
  `dist/modrinth-<version>.zip`, exactly what a release contains.

More in [`AGENTS.md`](AGENTS.md).

## Changes and releases

Every user-visible change adds a changeset (`pnpm changeset add minor "What changed."`).
**Actions, Release** turns the pending ones into a version, the zip and a GitHub release.
See [`docs/RELEASING.md`](docs/RELEASING.md), which also covers listing the plugin in the
[registry](https://github.com/questkeep/plugins).

## License

MIT, see [`LICENSE`](LICENSE) and [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md). This plugin is
not affiliated with or endorsed by Modrinth.
