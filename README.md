# Code Usage

[![Frontend](https://github.com/puppe1990/code-usage/actions/workflows/frontend.yml/badge.svg)](https://github.com/puppe1990/code-usage/actions/workflows/frontend.yml)
[![Rust](https://github.com/puppe1990/code-usage/actions/workflows/rust.yml/badge.svg)](https://github.com/puppe1990/code-usage/actions/workflows/rust.yml)

A macOS menu bar app that shows your usage for **Command Code**, **Grok**, **OpenCode**, **Codex**, **Muse CLI** and **Gemini** (the signed-in gemini.google.com session) in one place.

<img src="docs/panel.png" alt="Panel with the usage cards for Command Code, Grok and OpenCode" width="348">

<img src="docs/tray.png" alt="Menu bar title with the Command Code mark and the 5h / weekly / monthly windows" width="382">

- **Menu bar title:** **one** harness at a time — the ★ in the panel is a single choice (default: Command Code; clicking the active star clears it and leaves only the icon). The chosen harness shows the plan windows it has, each labelled: `5h` for the rolling/five-hour window, `W` for the weekly one and `M` for the monthly one, in that order — Grok gives `W 100%`, Command Code `5h 12% · W 5% · M 46%` (its billing period is monthly, so `M` is the plan percentage shown in the dashboard), OpenCode Go `5h 20% · W 25% · M 12%` and Codex `5h 18% · W 5% · M 12%` (its windows are labelled by the length the CLI reports, so the free plan shows a single `M 100%`; `M` also comes from the workspace monthly credit cap when the CLI sends `individual_limit`) Muse CLI `W 30%` (its single weekly subscription window) and Gemini `5h 16% · W 5%` (the short ~5h compute meter plus the weekly `/usage` bar from gemini.google.com). When a harness has no window data (limits unavailable, no subscription) the title falls back to today's cost — Codex, Muse and Gemini, which record no price locally, render `–` — and missing data renders as `–`
- **Menu bar mark:** the selected harness also picks the icon — each harness shows its own mark (Command Code, Grok, OpenCode, Codex, Muse, Gemini) and the icon-only state keeps the gauge; the panel card headers repeat the same marks
- **Click the icon:** a panel with one card per harness — the plan limits (the Grok weekly window; the Command Code weekly window as the main bar, with the plan, renewal, 5-hour/monthly windows, requests and credit balance below; the OpenCode Go 5h / weekly / monthly windows; the Codex weekly window as the main bar, with the 5-hour and monthly windows below; the Muse CLI weekly subscription window; the Gemini weekly `/usage` bar with the 5h window below) are always visible, and the **Custo** row at the bottom of each card reveals that harness' today / 7 days / 30 days totals with tokens (input, output, cache). Muse and Gemini have no local cost or token data, so those cards carry only the plan and usage bar.
- **Which account:** a round badge next to each harness name carries the account that CLI is logged in with — hover it for the name (`matheuspuppe1whs · GOAT`, `you@example.com · SuperGrok`, `OpenCode Go`, `you@gmail.com · plus`); Muse and Gemini have no badge (Muse is the CLI's cookie export; Gemini is the Brave session on gemini.google.com).
- **Switch account:** clicking that badge opens the logins saved for the harness (the very stores the [`agent-account-switchers`](https://github.com/puppe1990/agent-account-switchers) CLIs keep) and picking one points the CLI at it; `ccs save <nome>` / `ocgs save <nome>` / `grok-accounts` / `codex-auth login` remain the way to add them
- **Local by default:** costs and tokens come only from the files each CLI already writes to disk. The only network calls read your plan limits (Command Code, OpenCode Go, Muse CLI and Gemini) using credentials the CLIs themselves store — see below.

## Data sources

| Provider                   | Source                                                                                                                                   | What is read                                                                                                                                                                                                                                        |
| -------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Command Code               | `~/.commandcode/projects/<slug>/<session>.jsonl`                                                                                         | assistant message lines with `usage.costUsd` and tokens                                                                                                                                                                                             |
| Command Code (plan limits) | `api.commandcode.ai` — `/alpha/usage/summary`, `/alpha/billing/credits`, `/alpha/billing/subscriptions`                                  | plan, percentage used, period requests, credit balance and the 5-hour/weekly windows (the same endpoints the CLI's `/usage` uses, authenticated with the `apiKey` from `~/.commandcode/auth.json`)                                                  |
| Grok                       | `~/.grok/logs/unified.jsonl`                                                                                                             | `billing: fetched credits config` events (period percentage) and `shell.turn.inference_done` (tokens)                                                                                                                                               |
| OpenCode                   | `~/.local/share/opencode/opencode.db` (SQLite, read-only)                                                                                | v2 `session_message` (`type='assistant'`) or v1 `message`; JSON payload with `cost` and `tokens`                                                                                                                                                    |
| OpenCode Go (plan limits)  | `opencode.ai/zen/go/v1/usage`                                                                                                            | the `usage.rolling` / `usage.weekly` / `usage.monthly` windows (percentage and reset instant), authenticated with the live key in `opencode.db` (`credential`, `opencode-go` / `opencode`) and `auth.json` as fallback                              |
| Codex                      | `~/.codex/sessions/<yyyy>/<mm>/<dd>/rollout-*.jsonl`                                                                                     | `token_count` events: the tokens of each turn (input, cached, output, reasoning) plus the plan windows the CLI last saw (`primary` / `secondary` / `individual_limit` with their percentage, length and reset)                                      |
| Muse CLI (plan usage)      | `~/.config/muse-cli/cookies.txt` + `muse.ai/settings` (`fetchSubscriptionAction` server action)                                          | the Muse plan name, weekly `usage.percentUsed` and `usage.resetsAt`, quota state and optional top-up token balance (the same figures as muse.ai Settings → Usage; no local tokens/cost)                                                             |
| Gemini (web quota)         | `uv run --directory <mcp> python -m gemini_webapi_mcp.quota` (or `gemini-usage` / `CODE_USAGE_GEMINI_CMD`)                               | the short ~5h compute meter (`percent_used`, `used`, `remaining`, `limit`, `resets_at`) from gemini.google.com `CheckGeminiQuota` (`qpEbW`) plus the weekly `/usage` bar (`weekly`, `jSf9Qc` kind 2); no local tokens/cost                          |
| Account (panel badge)      | `~/.commandcode/auth.json`, `~/.grok/auth.json`, `~/.local/share/opencode/auth.json`, `~/.codex/auth.json`                               | the logged in `userName`, the newest credential `email`, the OpenCode credential name and the `email` claim of the Codex `id_token`, shown on the round badge of each card                                                                          |
| Accounts (switch menu)     | `~/.commandcode/ccs-accounts.json`, `~/.grok/accounts/*.json`, `~/.local/share/opencode/account.json`, `~/.codex/accounts/registry.json` | the logins saved per harness and which one is live; switching rewrites the four `auth.json` above atomically (mode `0600`) — and for Codex the `active_account_key` of its registry — the same way `ccs` / `ocgs` / `switcher-ui` / `codex-auth` do |

Paths can be overridden with environment variables: `CODE_USAGE_CC_ROOT`, `CODE_USAGE_GROK_LOG`, `CODE_USAGE_GROK_AUTH`, `CODE_USAGE_OPENCODE_DB`, `CODE_USAGE_CC_AUTH`, `CODE_USAGE_CC_API_BASE`, `CODE_USAGE_OPENCODE_AUTH`, `CODE_USAGE_OPENCODE_GO_URL`, `CODE_USAGE_CODEX_HOME`, `CODE_USAGE_MUSE_COOKIES`, `CODE_USAGE_MUSE_URL`, `CODE_USAGE_GEMINI_CMD`, `CODE_USAGE_GEMINI_MCP`.

## Limitations (by design of each CLI)

- **Command Code (plan limits)** uses the CLI's internal API — it is an `alpha` endpoint with no public contract and can change without notice. Limits are fetched at most every 5 minutes; if the request fails the app keeps the last known values (or simply hides that block) and keeps working with local data.
- **OpenCode Go (plan limits)** reads the usage endpoint the OpenCode clients use (undocumented, may change). Same 5-minute cache and same graceful fallback as above; without a usable key in `opencode.db` or `auth.json` the block is simply not shown.
- **Grok** only refreshes the percentage when the CLI runs; the panel shows "updated X ago" based on the latest event. The weekly window always belongs to the account that is live: billing lines carry no account, so each one is tied to the CLI process that wrote it (the same session logs a `user_id`), and a fetch that omits the percentage keeps the last number **that same account** reported. Without any `user_id` in the log the newest line wins, as before.
- **OpenCode** does not compute a cost for every message (messages without `cost` count as $0, but their tokens still count).
- **OpenCode (account)** stores no email or profile locally, so its badge shows the credential behind the plan (`OpenCode Go`, or `OpenCode Zen` without the Go key) instead of an account name.
- **Codex** records no price (a ChatGPT plan is billed by subscription), so its card shows tokens and the plan windows instead of a cost. Those percentages refresh when the CLI runs — they come from the rollout file, with no extra request — and each window is labelled by the length the CLI reports, so a free plan shows a single monthly one. Turns are read from each event's `last_token_usage` (the delta), so a session total is never counted twice.
- **Muse CLI** reads the usage from the same undocumented Next.js server action behind muse.ai **Settings → Usage**, authenticated with the cookies exported by `muse-cli auth export` (`~/.config/muse-cli/cookies.txt`). The action id and deployment can change; limits are cached for 5 minutes and the last valid value is kept on failure. Without a valid value the card shows a short error pointing at `muse-cli auth export`. It records no local tokens or cost, so the card has no **Custo** row, and Muse has no account switcher.
- **Gemini** shells out to the Python already shipped in [`gemini-webapi-mcp`](https://github.com/puppe1990/gemini-webapi-mcp) (`uv run --directory ~/Desktop/Projetos/ferramentas/gemini-webapi-mcp python -m gemini_webapi_mcp.quota`, or `gemini-usage` on `PATH`, or `CODE_USAGE_GEMINI_CMD`). That process reads the Brave cookie jar, `CheckGeminiQuota` (`qpEbW`) and the `/usage` weekly hop (`jSf9Qc`); Code Usage never copies cookies into the app. Limits are cached for 5 minutes and the last valid value is kept on failure. Without a valid value the card asks you to log in at gemini.google.com in Brave. It records no local tokens or cost, so the card has no **Custo** row, and Gemini has no account switcher.
- **Grok session protection:** switching saves the current credentials first, including renewed tokens, and selecting the active account keeps the live session untouched. A current login without a saved profile is saved automatically before leaving it. The background refresh also saves changed credentials every 60 seconds while Code Usage is running. Missing sessions never erase the last saved profile. Invalid credentials and expired tokens without a refresh token are refused; revoked sessions still require `grok-accounts login`.
- **Switching accounts** writes the same credential files the CLIs use — both sides see the change, and nothing is written when the account does not exist. Command Code, OpenCode and Codex apply the switch on the next launch; Grok reloads its credential file automatically, and the Grok card shows no weekly window until that account logs a config again. Switching the Command Code account replaces the live `auth.json`, so run `ccs save <nome>` first if the current login is not in the ledger yet. Switching the Codex account copies the saved `auth.json` over the live one and marks it in the `codex-auth` registry. The plan limits cached for the account that just left are dropped and fetched again.

## Behavior

- The tray title refreshes every **60s** and the panel receives each new snapshot through an event.
- The ★ stars are saved to `~/Library/Application Support/code-usage/preferences.json` (override with `CODE_USAGE_CONFIG`). With no star selected the menu bar shows the icon only.
- **abrir ao iniciar o Mac** registers the app as a login item (`tauri-plugin-autostart`, a LaunchAgent) and shows whatever the system currently has — it is the same switch as System Settings → General → Login Items.
- Clicking the icon toggles the panel; it is positioned right below the icon and hides when it loses focus (Esc also closes it).
- The icon has no native menu: on macOS a menu attached to the status item would open on any click and block the popover, so **Refresh** and **Quit** live inside the panel.
- The whole snapshot is recomputed on every cycle: Command Code reads the transcripts (~90 files), Grok reads the CLI log, OpenCode runs a read-only `SELECT` on `session_message` (v2) or `message` (v1), Codex reads the rollout files of the last 31 days, Muse uses its 5-minute cached subscription usage and Gemini uses its 5-minute cached web quota.
- If a CLI is not installed, its card shows "not found" and the tray title shows `–` in that slot.

## Development

```bash
npm install          # the repo ships .npmrc with include=dev so devDependencies are always installed
npm run tauri dev    # app running in the menu bar (vite on port 1421)
cargo test           # Rust tests (parsers, time windows, tray title) — run inside src-tauri/
cargo test -- --ignored --nocapture   # smoke test against the real data on this machine
npm test             # frontend tests (Vitest)
```

Port 1421 is used for dev because 1420 is taken by another local project. The window needs the `core:default` capability in `src-tauri/capabilities/default.json` to use `listen`/`invoke`.

## Quality (prettier, tests and CI)

Nothing runs "always": both the pre-commit hook and CI only execute what the diff touches.

- `npm run format` formats everything with prettier (`npm run format:check` only verifies).
- **pre-commit** in `.githooks/pre-commit`, installed automatically by `npm install` (a `prepare` script sets `core.hooksPath`):
  - `prettier --check` only on the files in the commit;
  - frontend tests (vitest) only when something under `src/` or in the build configs changes;
  - `cargo test --release` only when `src-tauri/**` changes.
  - To skip everything: `SKIP_PRECOMMIT=1 git commit ...` (or `git commit --no-verify`).
- **CI** is split into two path-filtered workflows:
  - `.github/workflows/frontend.yml` (ubuntu): prettier, `tsc --noEmit` and vitest — triggers on changes to `src/**` or the build configs;
  - `.github/workflows/rust.yml` (macOS, with cargo caching): `cargo fmt --all --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` — triggers only on changes to `src-tauri/**`.
  - In other words: a README-only change runs no CI, and a frontend change never pays for the ~1-6 min Rust job.

To regenerate the icons (drawn in `scripts/generate-icons.mjs`, which rasterizes each harness mark from its SVG in `src-tauri/icons/` through `scripts/svg-mark.mjs`):

```bash
node scripts/generate-icons.mjs
npm run tauri -- icon src-tauri/icons/source.png
```

## Build and install

```bash
npm run tauri build
cp -R "src-tauri/target/release/bundle/macos/Code Usage.app" /Applications/
```

The app runs with no Dock icon (`ActivationPolicy::Accessory`); to quit, use the **Sair** button in the panel footer. To launch it at login, tick **abrir ao iniciar o Mac** in the panel.

## Architecture

- `src-tauri/src/usage/` — pure, testable parsers (`commandcode.rs`, `grok.rs`, `opencode.rs`, `codex.rs`), plan limits (`commandcode_api.rs`, `opencode_go.rs`, `muse.rs`, `gemini.rs`), time windows (`window.rs`) and tray title formatting (`tray_title.rs`)
- `src-tauri/src/accounts/` — one module per harness reading the switcher stores (`ccs`, `ocgs`, `grok-accounts`, `codex-auth`)
- `src-tauri/src/tray.rs` — menu bar mark (the gauge, or the mark of the selected harness) and popover positioning
- `src-tauri/src/refresh.rs` — 60s recompute loop plus the event sent to the panel
- `src/` — the panel in plain TypeScript (Vite), with formatting helpers covered by Vitest
