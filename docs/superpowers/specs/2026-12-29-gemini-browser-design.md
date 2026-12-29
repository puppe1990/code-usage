# Gemini browser usage card

## Goal

Add **Gemini** (the signed-in gemini.google.com session in Brave) as a sixth harness in Code Usage.
The card shows the short ~5h compute meter from `CheckGeminiQuota` (`qpEbW`) and the official
`/usage` weekly bar from `jSf9Qc`; when starred, the menu bar shows `5h <percent>%` and, when the
weekly hop returns, `5h <percent>% · W <percent>%`.

Gemini records no local tokens or cost, so there is no **Custo** row — only the web quota.

## Data source

Code Usage does **not** reimplement Brave cookies, `at`, or batchexecute. It runs the Python already
shipped in `puppe1990/gemini-webapi-mcp`:

```
uv run --directory <mcp> python -m gemini_webapi_mcp.quota
```

(or the console script `gemini-usage`, or `CODE_USAGE_GEMINI_CMD`).

Stdout is one JSON object, the same shape as the MCP tool `gemini_usage`:

- `percent_used`, `used`, `remaining`, `limit`
- `resets_at` (ISO-8601 UTC), `resets_at_unix`
- `window` (`short` | `weekly`)
- `weekly` (object from `jSf9Qc` kind 2, or null when that hop fails)

The CLI retries RPC 7 once after recreating the client. It never prints cookies, `SID`, `HSID`,
`SAPISID`, `OSID`, `at`, or `PSID`. Exit 0 on success; non-zero with a short stderr line.

Command resolution, in order:

1. `CODE_USAGE_GEMINI_CMD` — whitespace-split argv (tests and overrides)
2. `uv run --directory $CODE_USAGE_GEMINI_MCP python -m gemini_webapi_mcp.quota`
3. `gemini-usage` on `PATH`
4. `uv run --directory ~/Desktop/Projetos/ferramentas/gemini-webapi-mcp python -m gemini_webapi_mcp.quota`

Timeout 30s. Cache 5 minutes; keep the last valid value on failure.

## Architecture

- MCP: `collect_quota` + `_run` / `main` in `quota.py`; `[project.scripts] gemini-usage`.
- `src-tauri/src/usage/gemini.rs` — argv, subprocess, JSON parse, `LimitsCache`, last-error.
- `usage/mod.rs` — `Provider::Gemini` ("Gemini"), `GeminiLimits`, `gemini_usage(now)`.
- `refresh.rs` — `gemini::refresh_cache()` with Muse / Command Code / OpenCode Go.
- `preferences.rs` — `Favorite::Gemini` appended to `DEFAULT_ORDER` / `ALL`; `complete_order` fills it.
- `accounts/` — no switcher (`Gemini não tem troca de conta — logue no Brave em gemini.google.com`).
- Panel: `ProviderId` `"gemini"`, label/tab "Gemini", plan `Gemini web`. With weekly: heading
  `<n>% do período semanal` + 5h `window-row`. Without weekly: `<n>% da janela de 5h`.
  No Custo, no badge.
- Tray: `5h <percent>%` or `5h <percent>% · W <percent>%` or `–`; mark
  `src-tauri/icons/gemini.svg` → `gemini.png` via `scripts/generate-icons.mjs`.

## Error handling

- MCP dir / command missing → `not found` with the resolved path.
- Auth / RPC / timeout → keep last cache; otherwise notice
  `logue no Brave em gemini.google.com`.
- Subprocess stderr is sanitized (cookie-like strings dropped).
- Other harnesses keep working.

## Tests

- MCP: `collect_quota` retries code 7; `_run` prints JSON; error omits secrets.
- Rust: parse fixture JSON; fake `CODE_USAGE_GEMINI_CMD` script; timeout; missing command;
  `tray_title` `5h 16%` and `5h 16% · W 5%`; old saved order completed with Gemini.
- `render.test.ts`: Gemini card has plan + 5h bar, weekly heading + 5h row, no Custo; types compile.

## Out of scope

- Gemini API-key quota.
- Account switching.
- Copying `quota.py` into Code Usage (AGPL stays in the Python process).
- Rebuilding `/Applications/Code Usage.app` until asked.
