# Third-party notices

## Audio libraries

`mako-audio` uses cpal (Apache-2.0) for audio output and lewton (MIT OR Apache-2.0) for Ogg Vorbis decoding, plus crossbeam-queue (MIT OR Apache-2.0). No sound files are shipped; all sounds are read at runtime from the player's own Minecraft install. The Slint launcher reuses the same crate to play the click, hover and launch sounds that a `.makotheme` brings with it; the launcher ships no sounds either.

## Poppins

The self-hosted Poppins font files are distributed under the SIL Open Font License 1.1. The full notice is retained alongside the fonts in `web/assets/fonts/OFL.txt`. `tools/cape-frames.py` draws cape text with `crates/mako-render/assets/fonts/Poppins-SemiBold.ttf` (notice in `OFL.txt` beside it).

## Launcher fonts

The launcher UI uses Slint, under GPL-3.0-only (the license of this workspace). The launcher (`crates/mako-launcher/ui/fonts/`) bundles static instances of Inter, Space Grotesk, JetBrains Mono and Cormorant Garamond, each under the SIL Open Font License 1.1 with no Reserved Font Name. They were cut with fontTools from the Fontsource Latin variable fonts at the weights the launcher uses. Each family's notice is retained beside the files (`Inter-OFL.txt`, `SpaceGrotesk-OFL.txt`, `JetBrainsMono-OFL.txt`, `CormorantGaramond-OFL.txt`).

The launcher artwork, logo and icons are our own.

## GitHub mark

The website's GitHub icon is the mark from Primer Octicons (copyright GitHub Inc., MIT License, https://github.com/primer/octicons), used only to link to our GitHub repository as GitHub's logo guidelines allow.

## Distribution logos

The Linux distribution logos on the download page (`web/download.html`) come from Simple Icons 16.39.0 (https://simpleicons.org, CC0-1.0). The logos are trademarks of their owners and are shown only to say which systems Mako runs on. The Windows mark on that page is our own drawing of four squares.

The Rust logo on the home page is from the same Simple Icons release (CC0-1.0); Rust and the Rust logo are trademarks of the Rust Foundation, shown only to say Mako is written in Rust. The Discord logo in the website's navigation is from the same release (CC0-1.0) and links to our Discord server; it is a trademark of Discord Inc.

## minecraft-data

Packet ids and field layouts for the 1.21.11 (protocol 774) codecs in `mako-protocol::v774` are checked against minecraft-data `pc/1.21.11/protocol.json` (MIT License, https://github.com/PrismarineJS/minecraft-data). The file is data-only reference material read outside the repository. One table is incorporated: the entity hitbox widths and heights in `crates/mako-world-v774/src/sizes.rs` come from minecraft-data `pc/1.21.11/entities.json` (Copyright (c) 2015 PrismarineJS, MIT License). No minecraft-data code is incorporated. Field semantics that the data leaves ambiguous are cross-checked against the public Minecraft Wiki protocol documentation.
