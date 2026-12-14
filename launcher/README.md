# Mako launcher

Native desktop launcher built with Tauri 2. Static HTML/CSS/JavaScript; no frontend build step, remote resources or trackers.

## Run

From the repository root:

```sh
cargo build -p mako-client -p mako-launcher
cargo run -p mako-launcher
```

The launcher starts the `mako-client` executable beside itself. Set `MAKO_CLIENT_PATH` to an absolute executable path to use a different local build. The launcher never invokes a shell or downloads executables.

Linux requires GTK 3 and WebKitGTK 4.1 development packages:

```sh
sudo dnf install gtk3-devel webkit2gtk4.1-devel
```

Ubuntu CI uses `libgtk-3-dev libwebkit2gtk-4.1-dev`. Windows requires the MSVC build tools and WebView2 runtime, and macOS uses the system WebKit runtime. Run Cargo from PowerShell on Windows.

For a browser-only visual preview: `node tools/serve.mjs launcher 4322`. Launch controls are disabled, the status line says "Browser preview" and preview preferences are temporary.

## This build

- Play: the PLAY button opens the game main menu; Singleplayer and the version picker sit under it. Only Minecraft 1.8.9 is available; Minecraft 1.21.11 is listed as "Coming soon" and cannot be picked. Saved servers can be added, edited, removed and joined from the Servers page; they are the game's own server list.
- Mods: the Peakstone catalog (search, install, update, remove) and your own `.mpk` files. Every build reads the staging catalog until peakstone.app serves the API.
- Packs: resource packs for 1.8.9 from Modrinth (search, sort, install, remove). The launcher's Rust side makes every request; see `docs/launcher.md`.
- Settings: toggles and update channels save on change. The Dev player name saves on Enter or when the field loses focus. The checker-texture switch exists only in the Dev build; normal builds ignore a saved `checker` value and never pass `--checker`.
- Quick setup (#333): offered once after the privacy question on first start, and as **Optimize** in Settings → Video. The dialog offers three modes (Max performance, Balanced, Power saver; the last choice is remembered). A progress dialog runs the full-screen benchmark per graphics API (input is ignored, Esc cancels), applies the best result for the mode and shows it with Undo. **Not working?** in Settings restores the previous settings. A battery warning appears when a laptop runs on battery. Settings → Video also has a manual Graphics API picker (Automatic by default). Browser preview: add `?battery` to see the warning.
- Session: prevent duplicate client launches, detect exit status, stop a running client and launch again.
- Client log: the latest 16 KB of client output, reloaded every second while the log is open.
- Instance Settings: checker textures in the Dev build.
- The launcher window hides while the game runs and comes back when the game exits, also after a crash. After a crash it shows "The game crashed" with Open report and Copy report (browser preview: `?session=crashed`, add `&sharing` for the sent text).
- Beta gate: when the account Worker says `beta_gate` is on and the account has no `beta`, Play is replaced by a short note and Check again (browser preview: `?account=signed-in&beta=locked`, also `beta=checking` and `&offline`). Off by default. See [docs/launcher.md](../docs/launcher.md#beta-gate-2026-11-19).
- Closing the launcher leaves the client running. Stopping a client from the launcher terminates that process.

Preferences are stored in Tauri's per-user application config directory under `eu.makomc.launcher/preferences.json`. Client output is written to `client.log` in Tauri's application log directory. Invalid preferences fall back to defaults with a visible warning; the original file is retained until the user saves changes.

Microsoft sign-in opens the default browser. The **Via link** button offers device-code sign-in. Launch needs a signed-in account that owns Java Edition, and the Dev build (`--features dev`) skips that requirement for testing. See [docs/launcher.md](../docs/launcher.md#microsoft-sign-in-and-the-owner-gate-2026-11-12). Version downloads, mods and cosmetics are not implemented in the launcher. Game versions (`crates/mako-launcher/src/versions.rs`) and mods (`crates/mako-launcher/src/mods.rs`) are lists in Rust; the version picker renders the version list, so a new version is a new list entry.

Artwork and icons are our own. Tektur (brand font) and Poppins (body) are self-hosted with their OFL notices in `assets/fonts/`.

## Updates

Rupture has no self-updater: it was removed so a Mako update can never replace the fork. Update by pulling and rebuilding.

## Native UI verification

Install `tauri-driver` (`cargo install tauri-driver --locked`) and make `WebKitWebDriver` available on Linux. With the debug client and launcher built, run:

```sh
python tools/test-launcher.py --backend x11
python tools/test-launcher.py --backend wayland --screenshots .local/launcher-qa-wayland
```

The test uses temporary application data. It drives the real webview, loads an old preferences file that still has saved servers, checks the version picker and the Mods page, rejects invalid settings, versions and mods, checks persistence across restart, launches the game through Launch, rejects duplicate launches, opens the client log, verifies unexpected process exits and stops the game. It never modifies your launcher settings or contacts a server. Screenshots are saved in `.local/`.

The files in `assets/peakstone/` are the official Peakstone art from peakstone.app: Peakstone art (c) the Mako maintainer, used with permission. All other art is our own pixel art, drawn by `tools/render-launcher-art.mjs` with Node's `zlib` only. `assets/ocean.png` (the Servers header strip) is a 480x270 night ocean scaled up 8x. The Play hero shows one picture from `HEROES` in `heroes.js` (default `ocean`). `assets/isle.png` (a floating island with a lighthouse and a waterfall), `assets/dusk.png` (a blue-hour sea with a setting sun) and `assets/storm.png` (lightning over a rough sea) and `assets/peaks.png` are 240x135 scenes scaled up 4x for the news cards, the Mods header strip and the changelog. Regenerate them all with `node tools/render-launcher-art.mjs` (optional argument: output folder); the output is the same on every run. `app.js` sizes each picture to a whole number of device pixels per art pixel and frames it on the focus point in its `data-focus` attribute (art pixels), so it stays crisp at any size; keep the sizes in its `ART` table in sync with the generator. Icons are original inline SVG geometry. The design rules are in `docs/11-ui-design.md`.

The window has no system title bar. The top bar is the drag region (double-click toggles maximize) and carries our own minimize, maximize and close buttons; `capabilities/main.json` allows only these window actions next to the launcher commands. The window stays resizable from its edges.

## Install in GNOME / Linux applications

```sh
python tools/install-launcher.py
```

This builds the current workspace and installs stripped copies of both executables in `~/.local/lib/mako-client`. It registers **Mako Launcher** in the current user's applications menu with the Mako icon. No sudo is needed. Search for Mako Client in GNOME Activities; pin it to the dash if wanted.

Run the command again after updating the source to refresh both the launcher and game. Use `--release` for an optimized release build. Installed copies remain usable when the repository's build folder is cleaned. The launcher uses its GTK application ID so GNOME associates the window with the correct application and icon.

Use `--minecraft-dir /path/to/install` to point the desktop entry to an existing 1.8.9 asset installation. The directory must contain `versions/1.8.9/1.8.9.jar`.

The desktop entry and icon are stored under `${XDG_DATA_HOME:-~/.local/share}/applications/eu.makomc.launcher.desktop` and `icons/hicolor/256x256/apps/eu.makomc.launcher.png`. Removing the desktop entry hides the app; `~/.local/lib/mako-client` contains only the installed executables. Preferences remain in the separate per-user launcher config directory.

Verify an installed build with `python tools/test-launcher.py --executable ~/.local/lib/mako-client/mako-launcher --backend wayland` (or `--backend x11`).
