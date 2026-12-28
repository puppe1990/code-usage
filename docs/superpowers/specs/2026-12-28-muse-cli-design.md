# Muse CLI usage card

## Goal

Add the **Muse CLI** (`muse-cli`, the muse.ai personal agent / Omega) as a fifth harness in Code Usage.
The card shows the account plan and the subscription usage percentage with its reset countdown; when
starred, the menu bar shows `W <percent>%`.

`muse-cli` keeps no local token or cost records, so there is no **Custo** row for this harness — only
the plan usage from the same source the muse.ai **Settings → Usage** screen reads.

## Data source

The CLI stores the muse.ai browser session as a Netscape cookie file at
`~/.config/muse-cli/cookies.txt` (written by `muse-cli auth export`, mode `0600`). The usage endpoint
is an undocumented Next.js server action:

1. `GET https://muse.ai/settings` with the cookie header; read `data-dpl-id="dpl_…"` from the HTML
   (`X-Deployment-Id` must match the live deployment).
2. `POST https://muse.ai/settings` (`Accept: text/x-component`, `Content-Type: text/plain;charset=UTF-8`)
   with body `[{"includeAgreement":true}]`, the cookies and the browser-only anti-CSRF headers:
   - `Next-Action: 40c985ea28ddf1a46e03882544f090568fddef8571` (`fetchSubscriptionAction`)
   - `Next-Router-State-Tree: <fixed encoded tree for /settings>`
   - `X-Deployment-Id: <dpl_… from step 1>`
   - `Origin: https://muse.ai`, `Referer: https://muse.ai/settings`
   - `Sec-Fetch-Site: same-origin`, `Sec-Fetch-Mode: cors`, `Sec-Fetch-Dest: empty`
3. The Flight response has two lines; line `1:` is:
   `{"success":true,"subscription":{…}}`. Map:
   - `tier.name` → `plan` (`Muse Free`)
   - `usage.percentUsed` → `percent_used` (`30`)
   - `usage.resetsAt` (Unix seconds) → `resets_at`
   - `usage.state`, `usage.quotaStatus`
   - `statusSubtitle` (`Weekly limit resets on Jan 2`)
   - `topupBalance`, `topupTotal`, `topupRowLabel` (optional extra tokens)

The action id, router tree and response shape are undocumented (`alpha`-like): parse defensively, keep
the last valid cache value on failure, and hide the block if nothing was ever fetched. Paths and URLs
are overridable with `CODE_USAGE_MUSE_COOKIES`, `CODE_USAGE_MUSE_URL` for fixtures/tests.

## Architecture

- `src-tauri/src/usage/muse.rs` — pure helpers for reading the Netscape cookie file (unexpired
  `muse.ai` / `.muse.ai` cookies only), extracting `data-dpl-id`, building the POST, parsing the
  Flight response into `MuseLimits`, a `LimitsCache<MuseLimits>` with the shared 5-minute TTL, and a
  small last-error string for the empty-card notice (`rode muse-cli auth export` on 401/403).
- `usage/mod.rs` — `Provider::Muse` (`display_name` "Muse"), `MuseLimits`, `ProviderUsage.muse`,
  `ProviderLimits.muse`; `muse_usage(now)` returns `NotFound(cookies path)` when the cookie file is
  missing, otherwise a `ProviderUsage` with empty local windows and the cached limits.
- `refresh.rs` — call `muse::refresh_cache()` with Command Code and OpenCode Go; republish when the
  Muse limits or its error state changed.
- `preferences.rs` — `Favorite::Muse`, appended to `DEFAULT_ORDER` / `ALL`, label "Muse"; existing
  saved orders are completed with Muse at the end by `complete_order`.
- `accounts/` / `commands.rs` — no account switcher for Muse (`list_accounts` / `switch_account`
  return a clear "Muse não tem troca de conta" error); the cookie file is managed by `muse-cli auth
export`.
- Panel (`src/types.ts`, `src/render.ts`, `src/main.ts`): `ProviderId`/`FavoriteId` include `"muse"`,
  label "Muse", tab "Muse", order/hidden toggles, `planLabel` uses `muse.plan`, `museSection` renders
  the weekly percentage bar and reset countdown (plus top-up tokens when > 0). Cards for Muse omit
  the **Custo** toggle and local rows. Missing data shows the status/error notice.
- Tray (`tray_title.rs`, `tray.rs`): `muse_values` returns `W <percent>%` when usage exists and `–`
  otherwise; the mark comes from `src-tauri/icons/muse.svg` (Muse squiggle) regenerated through
  `scripts/generate-icons.mjs` into `muse.png`. No hand-edited PNG.

## Error handling

- Cookie file missing → standard `not found` notice with its path.
- Cookies expired / HTTP 401 or 403 / action changed → if a last valid value exists keep showing it;
  otherwise show the short error notice pointing at `muse-cli auth export`.
- Network failure → same fallback; the app keeps working for the other harnesses.

## Tests

- Rust fixtures under `src-tauri/tests/fixtures/muse/`: `cookies.txt`, `settings.html` with
  `data-dpl-id`, `subscription.txt` captured Flight response.
- `muse.rs`: cookie header filters expired/foreign cookies; deployment id extraction; parse fixture
  (plan, percent, reset UTC); error on `success:false`/missing subscription; `test_server` request
  test asserting GET then POST path/headers/body; missing cookie file → `NotFound`.
- `tray_title.rs`: `W 30%` and `–` fallback for Muse.
- `preferences.rs`: default order ends with Muse; old saved order is completed with Muse.
- `render.test.ts` / `preferences` / `main` tests: Muse card shows plan + weekly percentage + reset
  and has no `Custo`; types compile.
- README updated with the source row and limitations; `AGENTS.md` layout mentions `muse.rs`.

## Out of scope

- Token/cost accounting (muse-cli does not record it locally).
- Account switching for muse.ai (single cookie export, no switcher store).
- Muse Code (the Meta `muse` coding CLI) — separate product; not part of this spec.
