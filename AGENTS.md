# AGENTS.md

Source of truth for any coding agent in this repo. Tool-specific rules live elsewhere (`CLAUDE.md` for Claude Code) and must not repeat this file.

## Project

Mako Client: a PvP client for Minecraft: Java Edition 1.8.9, written from scratch in Rust (its own engine, not a mod). wgpu renderer, built-in singleplayer server, Tauri 2 launcher, Peakstone WASM mods. Work on 1.21.11 (protocol 774) is in progress in separate `*-v774` crates and `v774` modules. Game assets are read at run time from the player's own Minecraft install and are never committed (`*.jar` and `assets/minecraft/` are git-ignored).

Layout: `crates/` (Cargo workspace, `members = ["crates/*"]`), `launcher/` (the Tauri launcher's static HTML/JS front end, with no build step), `web/` (the public website, not the launcher), `tools/` (oracle mods, Grim anticheat harness, packaging and fixture scripts), `docs/` (architecture in `03-architecture.md`, decisions in `decisions.md`, tooling in `12-tooling.md`).

## Crate map

Internal deps come from each `Cargo.toml` and include dev-dependencies. Lower layers come first.

| Crate | Job | Uses |
| --- | --- | --- |
| `mako-world` | 1.8.9 world state: chunks, blocks, entities | – |
| `mako-mods` | Built-in mod list, settings, `mako:control` server channel | – |
| `mako-sysmem` | Process and system memory (the only crate with `unsafe`, Windows FFI) | – |
| `mako-assets` | Textures, models, lang, sounds from the player's install | – |
| `peakstone-host` | Vendored Peakstone WASM host (wasmi). Copied unchanged from upstream: do not edit | – |
| `mako-peakstone` | Peakstone catalog: sync, package verification, install | – |
| `mako-launcher-slint` | Slint launcher in progress; will replace the Tauri one | – |
| `mako-protocol` | Packet codec: 1.8.9 (top level) and 1.21.11 (`v774`) | world |
| `mako-world-v774` | 1.21.11 world, kept apart from `mako-world` | protocol |
| `mako-physics` | 1.8.9 movement and collision, Java float math | protocol, world |
| `mako-physics-v774` | 1.21.11 movement and combat | protocol, world-v774 |
| `mako-auth` | Microsoft/Xbox/Minecraft sign-in, session join | protocol |
| `mako-audio` | Sound list, Ogg decode, mixer, cpal output | assets |
| `mako-import` | Imports settings from other clients | mods |
| `mako-inventory` | Inventory clicks and crafting | protocol, world |
| `mako-render` | wgpu renderer, chunk meshing (1.8.9 and `v774`) | assets, physics, protocol, sysmem, world, world-v774 |
| `mako-particles` | Particle simulation and render batch | physics, protocol, render, world |
| `mako-integrated-server` | Singleplayer and test server, terrain generation, saves | physics(-v774), protocol, world(-v774) |
| `mako-client` | Game binary: window, input, game loop; ties it all together | nearly every crate above |
| `mako-launcher-core` | Launcher backend with no UI toolkit (accounts, updates, runner) | assets, auth, import, mods, peakstone, protocol, sysmem |
| `mako-launcher` | Tauri UI over `mako-launcher-core` | launcher-core, assets, auth, import, peakstone, sysmem |
| `mako-difftest` | Differential tests against the real 1.8.9 Java client | most engine crates |
| `mako-bench` | Render and world benchmarks | physics, protocol, render, world |

## Commands

Verified on this machine (Linux, rustc 1.98.1 stable):

```sh
cargo check --workspace --exclude mako-launcher                                  # passes, ~3.5 min cold
RUSTFLAGS="-D warnings" cargo clippy --workspace --exclude mako-launcher --all-targets   # passes (the CI lint, minus the launcher)
cargo fmt --all --check                                                          # passes
cargo test -p mako-protocol                                                      # passes (303 tests)
cargo test -p mako-client -p mako-auth -p mako-assets                            # passes (1871 + 61 + 106, 9 ignored)
MAKO_MINECRAFT_DIR="$HOME/.config/eu.makomc.launcher/minecraft" cargo test -p mako-difftest   # all pass (36, 2 ignored) with the launcher-downloaded jar
(cd launcher && node --test)                                                     # passes (62 tests, launcher JS)
cargo check -p mako-launcher                                                     # failed before WebKitGTK 4.1 was installed; not re-run since
```

For a change, prefer `cargo check -p <crate>`, `cargo clippy -p <crate> --all-targets` and `cargo test -p <crate>` over workspace-wide runs.

Not verified:
- `cargo test --workspace` (and its CI form, `cargo nextest run --workspace`): not run. Some tests read `~/.minecraft/versions/1.8.9/1.8.9.jar` (one launcher sign-in and Play downloads it). `mako-difftest` needs JDK 17+.
- `cargo deny check`, `cargo machete`: not run yet (the tools are installed).
- `cargo build -p mako-client -p mako-launcher`, `cargo run -p mako-client`: not run (the launcher can't build here; running needs a display and assets).

## Conventions

- Rust 2024 edition, resolver 3, MSRV 1.90 (`rust-version`). The toolchain is stable via `rust-toolchain.toml`. Run rustfmt with default settings (there is no `rustfmt.toml`).
- Workspace lints: `unsafe_code = "forbid"`; clippy `unwrap_used` and `expect_used` warn. CI runs with `-D warnings`, so they fail the build. `clippy.toml` allows unwrap/expect in tests. Outside tests, return errors (`thiserror` in libraries; `anyhow` only in the binaries, `mako-bench` and `mako-launcher-core`) instead of unwrapping. Where unavoidable, use a narrow `#[allow(clippy::unwrap_used)]`, as the code already does.
- Unit tests live in `#[cfg(test)] mod tests` next to the code. Integration tests go in `crates/<crate>/tests/`. Benches use `divan`.
- Shared dependency versions belong in `[workspace.dependencies]`, and crates use `dep.workspace = true`.
- Hot paths (per frame, per packet) must not allocate. Optimizations need a before/after number from `mako-bench` (`docs/12-tooling.md`).
- Physics, combat and packets must match 1.8.9 bit for bit. Behaviour changes are checked with `mako-difftest`.
- Comments are short and explain why. Docs and code are in plain English.

## Fork notes

- `origin` is the personal fork; it is the only remote configured. `upstream` = `makoclient/makoclient` is a read-only reference: never push or open PRs there. If needed, add it as a remote only after asking.
- Personal use only. Ignore `CONTRIBUTING.md`, the PR templates and upstream's review and disclosure rules. `docs/decisions.md` rules about commit/push routines are upstream's, not this fork's.
- The repo is public, so committed files must hold no usernames, absolute paths, emails, hostnames or tokens.

## Gotchas

- The committed `Cargo.lock` is stale: any cargo command adds `mako-world-v774` to `mako-difftest`'s entry. This is an internal path crate, not a new dependency. Restore it with `git checkout Cargo.lock` unless a lock change is intended, and expect `--locked` to fail.
- Linux build deps: GTK 3, WebKitGTK 4.1, libxkbcommon, Wayland, ALSA, OpenSSL, libudev, fontconfig (CI apt list in `.github/workflows/ci.yml`). Install with binary packages where the distro offers them: WebKitGTK takes hours to compile.
- `.githooks/commit-msg` rejects AI `Co-authored-by`/`Generated with` lines. It is inactive unless `core.hooksPath=.githooks` (currently unset).
- Tests that need the 1.8.9 jar look in `~/.minecraft` by default. The launcher downloads it to its own folder instead (`~/.config/eu.makomc.launcher/minecraft` on Linux), so point `MAKO_MINECRAFT_DIR` there.
- The default `dev` profile builds dependencies at `opt-level = 2`. Cold builds are slow, so check single crates.
- `mako-sysmem` and `mako-launcher-slint` override the workspace lints with `unsafe_code = "deny"` (Windows FFI; generated slint code). Everywhere else, `forbid` holds.
