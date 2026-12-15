# What Mako Client sends

Text approved by the founder on 2026-11-24.

Checked against the code on 2026-11-23 (`main` at `5c63150a`); hosts in the code and delta updates checked again on 2026-11-24. If we change what we collect, we change this list first.

## Our pledge

- No ads. Not in the website, the launcher or the game.
- We do not sell or share player data.
- No third-party trackers or analytics in the website, the launcher or the client.
- We never receive your Microsoft, Xbox or Minecraft tokens. They go only to Microsoft, Xbox and Mojang. The refresh token stays in your operating system keychain; the access token stays in memory.
- Everything below is the full list. A request that is not listed here is a bug. Tell us.

Builds made for development (the `dev` feature or a debug build) send no crash reports, daily player count, usage statistics or benchmark results, and do not check for updates or beta access. Quick setup results (row 5), Mako cosmetics and coins (rows 7 and 7d) and the cape catalog (row 7c) are the exceptions: development builds send them too.

Crash reports are the only diagnostic data sent without a question: they are automatic, with an off switch in the launcher. Rows 6, 7 and 7d also run without a question, because sign-in, capes and coins need them.

## What goes to our own servers

All hosts are under `makoclient.com`. Each Worker is documented in `services/<name>/README.md` in the private `Jan1k1/mako-backend` repo.

| # | What | Host | What is sent | When | Your choice | Code |
| --- | --- | --- | --- | --- | --- | --- |
| 6 | Beta access check | `account.makoclient.com` (`/v1/config`, `/v1/login/start`, `/v1/login/finish`, `/v1/me`) | A random server ID from us, your Minecraft name, and a short-lived token that we give you. Mojang confirms to us that you joined that server ID. Your Microsoft or Minecraft token is not sent to us. We store your UUID, last known name, first and last login. | After every sign-in (also when the launcher restores a saved sign-in at start, and when you switch account) and when you press recheck. Not in Dev builds. | **No switch.** It is needed for the beta gate and runs even while the gate is off. Only your player name and UUID reach us. The Worker `mako-account` is live since 2026-11-21. | `crates/mako-launcher/src/account.rs:419`, `:530`, `:608`, `crates/mako-launcher/src/beta.rs:197`, `crates/mako-auth/src/backend.rs:94`, `:103`, `:130`, `services/account-worker/README.md` |
| 7 | Mako cosmetics | `account.makoclient.com` (`/v1/login/start`, `/v1/login/finish`, `/v1/me`, `/v1/me/equipped`, `/v1/cosmetics/lookup`) | The game signs in like row 6 (your Minecraft name and a random server ID; Mojang confirms the join). Then: the cape and the hat you wear, and the UUIDs of the other players it sees, at most 64 per request. No names, no server address. The answer says which of them use Mako (for the icon before their name) and which cape and hat they wear. We store which cape and hat you wear; lookups are not stored. | While the game runs with a signed-in account: your owned items every 5 minutes, your cape and hat when they change, lookups for players not checked in the last 5 minutes. Not in benchmark runs. Development builds send it too when you are signed in. | **No switch** in the game. Servers can turn Mako cosmetics off, then no lookups are sent for their players. | `crates/mako-client/src/app.rs:969`, `:6688`, `crates/mako-client/src/cosmetics_sync.rs:70`, `:107`, `:116`, `:125`, `crates/mako-auth/src/backend.rs:153`, `:176` |
| 7b | Claim code | `account.makoclient.com` (`/v1/me/redeem`) | The code you type, with your backend token. We store only a hash of each code and, per use, your UUID and the time, so a code works once per player. A code can also give coins; the coins are one ledger row (row 7d). | Only when you press Claim on the Store page. | You choose. | `crates/mako-auth/src/backend.rs`, `crates/mako-client/src/mod_menu.rs` (`claim_code`), `services/account-worker/README.md` |
| 7c | Cape catalog | `updates.makoclient.com` (`/cosmetics/catalog.json`, `/cosmetics/files/<sha256>.png`, `/cosmetics/files/<sha256>.json`) | A plain download request with the user agent `MakoClient/<version>`. No account data, no player name, no UUID, no install ID. Only files that are not already in the local cache (`<config dir>/cosmetics/`) are downloaded. The files are cape pictures, 3D model files (geometry JSON and texture PNG of hats and other model cosmetics) and the Store's collection banners and creator avatars and banners, all from this host. Creator links (YouTube, TikTok, Twitch, Discord) in the catalog are never fetched by the game; they are only shown. | Once at every game start, in the background. Not in benchmark or smoke runs. Development builds fetch it too. | **No switch.** It only downloads the list of capes and their pictures. Without it (offline) the game uses the cached list or the capes built into the client. | `crates/mako-client/src/cape_catalog.rs` (`fetch`), `crates/mako-client/src/app.rs` (`App::new`), `tools/updates-worker/worker.js` |
| 7d | Mako Coins | `account.makoclient.com` (`/v1/me/coins/daily`, `/v1/me/coins/playtime`, `/v1/me/buy`, `/v1/me/coins`) | Your backend token (row 6) and: for the daily reward nothing else; for play time, a whole number of minutes (1 to 60) you played since the last report; when you buy something, the item name; for the coin status, nothing else. The answers are your coin balance and the reward. We store one ledger row for every change of your balance (UUID, amount, reason, time), your daily streak and how many play minutes were counted today. No IP address, no user agent, no server name, no world. | The daily reward when the game starts and then every 6 hours while it runs. Play time every 10 minutes you are in a world, and once more when you quit (the game waits at most 3 seconds). The coin status after a daily reward or a purchase. Only with a signed-in account. Not in benchmark runs. | **No switch** in the game. The coins are free. A player who does not want them can ignore them. | `crates/mako-auth/src/backend.rs` (`backend_daily`, `backend_playtime`, `backend_buy`, `backend_coins`), `crates/mako-client/src/cosmetics_sync.rs`, `crates/mako-client/src/coins.rs`, `services/account-worker/README.md` |
| 8 | Screenshot publish | `shots.makoclient.com` | The PNG only. | Only when you press Publish. | **Not active yet.** Nothing is sent today. The upload address is not set in the client, so the button says "Coming soon". | `crates/mako-client/src/screenshot_upload.rs:11`, `:30` |
| 9 | Discord giveaways | `discord-bot.makoclient.com` | Discord sends your Discord ID, name and roles when you press a bot button or use a command. We store only the Discord ID of giveaway entries, until a week after the giveaway ends. The beta waitlist was closed and its rows deleted on 2026-11-29. | Only when you press a button or use a command. | You choose. | `services/discord-worker/README.md` in the private `Jan1k1/mako-backend` repo |
| 10 | Website visit | `makoclient.com` | A normal page request. Cloudflare sees your IP address, like any web host. The site has no scripts from other hosts, no cookies, no analytics. | When you open the site. The beta page also loads `checkout.json` from the same site. | You choose. | `web/beta.html:217`, `tools/site-worker/wrangler.jsonc` |
| 12 | Payment | Stripe (`buy.stripe.com`, the live link set in `web/checkout.json` since 2026-11-27) | Your Minecraft name as payment reference. Stripe handles card data and your email for the receipt. We never see your card. If you answer Where did you find us? on the checkout page, Stripe keeps the answer with the payment. | Only when you pay. | You choose. | `web/beta.html:210`, `services/account-worker/README.md` |

What our servers do not keep, according to their READMEs: no IP address, no user agent, no player name (except rows 6, 7 and 12), no chat, no server address. The IP address is used in memory only, as the key for a rate limit.

Request logs (Cloudflare Workers Logs) are off for the account, bench and Discord Workers (`observability.enabled` is `false` in their `wrangler.jsonc` since they were first deployed). The telemetry Worker has them off since it was deployed again on 2026-11-24 (the same deployment added Quick setup results, row 5). The shots Worker is not deployed (checked on 2026-11-24). The website and update hosts serve static files only and have no `observability` setting. The update host also serves the cape catalog and cape pictures from an R2 bucket (row 7c); it reads files and stores nothing about the request.

## What goes to Microsoft, Xbox and Mojang

These go straight from your computer to the company. We are not in the middle.

| # | What | Host | What is sent | When | Your choice | Code |
| --- | --- | --- | --- | --- | --- | --- |
| 13 | Microsoft sign-in | `login.microsoftonline.com` (and `microsoft.com/link` for the device code) | Our app ID, the login code from your browser, and later the refresh token to get a new access token. | When you sign in, and when the launcher renews a saved sign-in. | Signing in is needed to play online. | `crates/mako-auth/src/microsoft.rs:61`, `:86`, `:115`, `:167`, `crates/mako-auth/src/browser.rs:32`, `crates/mako-auth/src/lib.rs:50` |
| 14 | Xbox Live | `user.auth.xboxlive.com`, `xsts.auth.xboxlive.com` | The Microsoft access token, then the Xbox token. | During sign-in and renewal. | Same as row 13. | `crates/mako-auth/src/xbox.rs:59`, `:84` |
| 15 | Minecraft services | `api.minecraftservices.com` | The Xbox token, then the Minecraft access token: login, ownership check, profile (name, UUID, skin). | During sign-in and renewal. | Same as row 13. | `crates/mako-auth/src/minecraft.rs:77`, `:102`, `:147` |
| 16 | Join a server | `sessionserver.mojang.com` (`/session/minecraft/join`) | Minecraft access token, your profile ID and the server hash. | When you join an online-mode server, and as part of rows 6 and 7. | You choose which server you join. | `crates/mako-client/src/net.rs:140`, `crates/mako-auth/src/session.rs:75` |
| 17 | Skins and capes | `textures.minecraft.net`, `sessionserver.mojang.com` (`/session/minecraft/profile/<uuid>`) | The texture address (from a server or from your profile); your own UUID to read your own profile. | When a player skin or cape is needed, when your own skin is shown, and for your head picture in the launcher. | None. | `crates/mako-auth/src/skin.rs:33`, `:46`, `crates/mako-client/src/skins.rs:156`, `:320`, `crates/mako-launcher/src/account.rs:328` |
| 18 | Game files | `piston-meta.mojang.com`, `piston-data.mojang.com`, `launchermeta.mojang.com`, `launcher.mojang.com`, `resources.download.minecraft.net` | A download request. User agent `MakoLauncher/<version>`. No account data. | Only when the launcher has to download Minecraft 1.8.9 files because no install is found. | None. | `crates/mako-launcher/src/download.rs:16`, `:306` |

## What goes to Modrinth

Resource packs in the game's Download packs screen come from Modrinth's public API. The launcher's and the client's own Rust code send these requests; the launcher page never contacts Modrinth.

| # | What | Host | What is sent | When | Your choice | Code |
| --- | --- | --- | --- | --- | --- | --- |
| 18c | In-game resource pack browser | `api.modrinth.com` (`/v2/search`, `/v2/project/<id>/version`), `cdn.modrinth.com` | The search words you type, the sort order and page, the pack you install and the game version (for example 1.8.9). User agent `makoclient/<version> (resource pack browser)`. No account data, no name, no install ID, no token. Modrinth sees your IP address, like any web host. | Only while the Download packs screen is open: when it opens, when you search, sort or page, and when you press Install. | You choose. Nothing is sent unless you press Download packs in the resource pack menu. | `crates/mako-client/src/modrinth.rs`, `crates/mako-client/src/pack_browser.rs` |

## What goes to servers you choose

| # | What | Host | What is sent | When | Your choice | Code |
| --- | --- | --- | --- | --- | --- | --- |
| 19 | Server list refresh | Each server in your list | A normal Minecraft status ping. | When the server list opens or you press Refresh. | Remove a server from the list. | `crates/mako-client/src/menu.rs:368`, `crates/mako-protocol/src/status.rs:129` |
| 20 | Playing | The server you join | The Minecraft protocol: your name, movement, chat and so on. | When you join. | You choose the server. | `crates/mako-client/src/net.rs:143` |
| 21 | Server resource pack | The address that the server gives | A plain download request. The server sees your IP address. | After you accept the server's resource pack prompt. | You can decline. | `crates/mako-client/src/packs.rs:38`, `crates/mako-client/src/app.rs:3435` |
| 22 | Links in chat | The link you click | Nothing from us. The game asks first, then opens your default browser. | Only after you confirm. | You choose. | `crates/mako-client/src/links.rs:31`, `crates/mako-client/src/app.rs:3807` |
| 23 | LAN games | Local network only (multicast `224.0.2.60:4445`) | The game only listens. It does not send. | While the multiplayer menu is open (not checked in detail). | None. | `crates/mako-client/src/lan.rs:112` |

## What is written on your computer and not sent

- Launcher settings: the launcher config folder, `preferences.json`.
- Refresh token: your operating system keychain (`crates/mako-launcher-core/src/keychain.rs`).
- Client log: `client.log` in the launcher log folder.
- Crash report file for you to read: `crash-reports` in the `mako-client` config folder.
- Benchmark result files: the `mako-client` config folder.
- Performance recording (off by default): `perf` folder in the `mako-client` config folder, one `.jsonl` file per run. It holds frame timings and counters only. It has no server address, no chat, no player names and no account data. It stays on your computer and is never sent. Nothing reads it except you and `tools/perf-report.py`. How to use it: [performance-recording.md](performance-recording.md).
