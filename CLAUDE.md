@AGENTS.md

# Claude Code rules

- **Ponytail full is the standing mode.** `.claude/settings.json` enables the plugin and sets `PONYTAIL_DEFAULT_MODE=full`. If a session starts without it (or at another level), run `/ponytail full` before any work.
- **Handoff.** Before the context runs out or the work stops part way, run `/handoff`. It prints one paste-ready prompt and saves it under `.claude/handoffs/` (git-ignored). Paste it as the first message of the new session.
- **Ask first** before any `git commit`, `git push`, branch or remote change, and before adding or upgrading a dependency (any intended `Cargo.lock` change).
- **Never** open a pull request, and never push to or touch `upstream` (makoclient/makoclient). This fork is personal.
- **One source of truth.** Project facts (commands, crates, conventions, gotchas) go in `AGENTS.md` first. This file holds only Claude Code rules and never repeats `AGENTS.md`.
- Committed files are public: no usernames, absolute paths, emails, hostnames or tokens. `.claude/settings.local.json` stays untracked.
