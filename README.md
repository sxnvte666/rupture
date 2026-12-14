> [!WARNING]
> "Rupture" is a fork of [Mako Client](https://github.com/makoclient/makoclient), it's a tweaked "my version" of the client. 98% of the development is AI made, use the original one, it will be a lot better.
> If you don't mind that this is "vibe-coded" you're free to use it ^^

<h1 align="center">R U P T U R E</h1>

<p align="center">
  <b>Mako Client, but red, sharper, and with the shop ripped out.</b><br>
  1.8.9 PvP client · pure Rust · no JVM, no ads, no coins<br><br>
  <a href="https://github.com/makoclient/makoclient">the real deal (Mako)</a> ·
  <a href="LICENSE">GPL-3.0</a>
</p>

<p align="center">
  <img src="docs/images/rupture/title.webp" alt="Rupture title screen" width="760">
</p>

## so what is this

Mako is a Minecraft 1.8.9 PvP client written from scratch in Rust. It's its own engine, not a mod stuck on top of Java. It boots fast, movement and combat match vanilla tick for tick, and it has a built-in singleplayer world and its own launcher. Honestly, it slaps.

Rupture is me taking it home and repainting it. Every engine bit is Mako's work. I just changed how it looks and threw out the stuff I don't want. You bring your own Minecraft install (game assets are never in this repo).

## what I changed

**🩸 The look.** Dark red everywhere: launcher, title screen, the Right Shift menu. Inter and Cormorant Garamond for in-game text, because it looks good.

**🧹 Less junk.**
- No store, no coins, no Mako capes or hats, no "Mako user" badge.
- No self-updater. A Mako update can't overwrite your fork, and the launcher never pings an update server.

**🧥 OptiFine capes.** People with an OptiFine cape show it. If they also have a real Minecraft cape, that one wins. Capes are cached for a day.

**💨 Motion Blur v2.** Completely rewritten, the way the good modern blur mods do it.
- *Velocity* (the default) works out from the depth buffer how each pixel moved since the last frame and smears along that path.
- Flicks streak, a still camera stays crisp, and your hand and HUD never get blurred.
- A streak is the same length at 60, 144 or 360 FPS.
- Miss the old smeary feel? Switch to *Classic*.

| Right Shift menu | Motion Blur v2, mid-flick |
| --- | --- |
| <img src="docs/images/rupture/mods-menu.webp" alt="Rupture mod menu" width="420"> | <img src="docs/images/rupture/motion-blur.webp" alt="Velocity motion blur during a fast turn" width="420"> |

**…and much more coming soon.** 👀

## read this before you get excited

- **No releases.** You build it yourself. Instructions are right below, it's two commands.
- **Some data still goes to Mako.** Crash reports, the daily player count and (if you agree to it) usage stats still go to Mako's servers. You can switch them all off in the launcher (Settings → Privacy → Turn all off).
- **Personal project.** No PRs, no support, no promises. If a bug isn't something I broke, report it to [Mako](https://github.com/makoclient/makoclient).

## build it

You need stable Rust (the version is pinned in `rust-toolchain.toml`). On Linux you also need the dev packages for `libxkbcommon`, `wayland`, ALSA, GTK 3, WebKitGTK 4.1 and OpenSSL. On Fedora:

```
sudo dnf install libxkbcommon-devel wayland-devel alsa-lib-devel gtk3-devel webkit2gtk4.1-devel openssl-devel
```

Build the game and the launcher, then start the launcher:

```
cargo build --release -p mako-client -p mako-launcher
./target/release/mako-launcher
```

Sign in with Microsoft and hit Play. The first run downloads the 1.8.9 files from Mojang. Want the launcher to start a different client build? Point `MAKO_CLIENT_PATH` at it.

Messing with the code:

```
cargo run -p mako-launcher                                   # launcher
cargo run -p mako-client                                     # client alone, offline
cargo run -p mako-client -- --screenshot out.png --scene title --size 1600x900
```

The layout, commands and gotchas are in [AGENTS.md](AGENTS.md). How the engine fits together is in [docs/03-architecture.md](docs/03-architecture.md).

## credits

All the hard stuff (the engine, physics, netcode and renderer) is [Mako Client](https://github.com/makoclient/makoclient) and [its contributors](https://github.com/makoclient/makoclient/graphs/contributors). Go star them. Rupture is a paint job and a few mods on top.

## license

[GPL-3.0](LICENSE), same as Mako. Third-party notices are in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

Not an official Minecraft product. Not approved by or associated with Mojang or Microsoft.
