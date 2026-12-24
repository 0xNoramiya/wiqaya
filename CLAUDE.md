# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Commands

```bash
npm install          # install deps
npm run dev          # vite dev server with HMR (extension reloads via @crxjs)
npm run build        # production build → dist/ (load unpacked in chrome://extensions)
npm run package      # wipes dist/, rebuilds, zips it to wiqaya-extension.zip for a GitHub release
```

After `npm run build`, load the extension by going to `chrome://extensions`, enabling Developer mode, and selecting the `dist/` folder.

The extension has no test runner, linter, or formatter. `npm test` is a placeholder that exits with an error, so changes are verified by building and exercising the unpacked extension.

`vite build` does not type-check, and `npx tsc --noEmit -p tsconfig.json` currently fails with 100+ errors because `tsconfig.json` sets no `types` (TypeScript 6 no longer picks up `@types/*` automatically). To get useful output, run:

```bash
npx tsc --noEmit -p tsconfig.json --types chrome,vite/client
```

That leaves 23 existing errors, mostly untyped `chrome.storage.local.get` results in the popup. Compare against that baseline rather than expecting zero.

The icon of the extension, the website and the Windows app is drawn from `scripts/icon.svg`, and from `scripts/icon-small.svg` for 32 pixels and less. After changing either one:

```bash
uv run --with cairosvg --with pillow scripts/generate-icons.py
```

### Environment

A build without `.env` succeeds but cannot fetch verses or log in. `.env.example` is outdated: it lists only the legacy names plus `VITE_QF_ENV`, which nothing reads. The variables the code uses (`src/shared/constants.ts`) are:

- `VITE_QF_CONTENT_CLIENT_ID` / `_SECRET` (falls back to `VITE_QF_CLIENT_ID` / `_SECRET`)
- `VITE_QF_AUTH_CLIENT_ID` / `_SECRET` (no fallback)

Vite inlines all of these, secrets included, into the service worker bundle. Anyone with `dist/` or the release zip can read them.

## Architecture

Wiqaya is a **Chrome Manifest V3 extension** with three execution contexts wired together by `chrome.runtime` messaging:

1. **Background service worker** (`src/background/index.ts`) owns time tracking, all Quran Foundation API calls, and auth. MV3 service workers are killed and rehydrated, so **all state must be persisted to `chrome.storage.local`**. Never assume in-memory state survives between alarm ticks.
2. **Content script** (`src/content/index.tsx`, injected on `<all_urls>`) listens for `TRIGGER_OVERLAY` and mounts the React overlay (`src/overlay/App.tsx`) inside a **Shadow DOM**. CSS is imported with `?inline` and injected as a `<style>` element into the shadow root so styles don't leak in either direction.
3. **Popup** (`src/popup/`) is the toolbar UI with four tabs (Dashboard, Sites, Saved, Settings). It reads and writes settings in `chrome.storage.local` directly and messages the background for auth, bookmarks, and streaks.

### Time-tracking flow

`src/background/tracker.ts` is the heart of the extension:

- A `chrome.alarms` named `wiqaya-tick` fires every 15s (`TICK_PERIOD_MINUTES = 0.25`). Each tick re-reads storage, finds the active tab, adds one tick of time to the canonical tracked-domain key, and updates the badge.
- Domains match by exact hostname or as a suffix (`.example.com`); `www.` is stripped for both stored and observed hostnames.
- Per-site `timeLimitMinutes > 0` overrides `globalTimeLimitMinutes`. When the threshold is crossed, the SW sends `TRIGGER_OVERLAY` to the active tab.
- The in-memory `isOverlayShowing` flag prevents re-triggering. It is one global flag, not per tab. It clears on `DISMISS_OVERLAY`, when the active tab moves to an untracked site, or when the SW restarts. It does not clear on page reload or when switching to another tracked site.
- `applyGracePeriod` (called on overlay dismiss) **subtracts** `GRACE_PERIOD_MINUTES` from the stored time so the user gets that many extra minutes before the overlay re-fires.
- Daily reset is date-string based: every tick checks `lastTrackedDate` against `todayString()` and zeros out `siteTimeEntries` and `versesReadToday` on rollover. Don't substitute timestamp arithmetic; the explicit `YYYY-MM-DD` comparison handles DST and clock changes correctly.
- Idle does **not** pause accumulation, despite the comment in `startTracking` and the README. The `chrome.idle` listener only clears the badge, and `onTick` never checks idle state.

### Overlay engagement

"Continue Browsing" appears only after 30s, a translation reveal, or audio play. Clicking it sends `LOG_SESSION` and then `DISMISS_OVERLAY`. `LOG_SESSION` makes best-effort User API calls, then always increments the local verse counts, so counts work while logged out. If the verse fails to load, the overlay offers only "Try Again", with no way to dismiss it.

### Storage and shared types

`src/shared/types.ts` defines `WiqayaStorage`, the typed shape of `chrome.storage.local`. `src/shared/storage.ts` exposes `getStorage(keys)` / `setStorage(partial)` and fills missing keys from its `DEFAULTS` table. **Add new persisted state by extending `WiqayaStorage` and `DEFAULTS` together.** Two keys live outside that type: `chaptersCache` (local, `api.ts`) and `pendingAuth` (`chrome.storage.session`, `auth.ts`).

Only the background uses these helpers. The popup and overlay call `chrome.storage.local.get` directly with their own inline fallbacks, so **a changed default must be updated in both places**. They already disagree: `globalTimeLimitMinutes` defaults to 1 in `DEFAULTS` but 15 in `Sites.tsx` and `Settings.tsx`.

Cross-context messages are typed as the `WiqayaMessage` discriminated union in `types.ts`. Extend that union when adding a message type and handle it in the listener in `src/background/index.ts`. The typed wrappers in `src/shared/messaging.ts` exist but nothing imports them; call sites use `chrome.runtime.sendMessage` directly.

### Quran Foundation API integration

There are two **separate** OAuth2 clients on different environments. Both APIs expect `x-auth-token` and `x-client-id` headers, **not** `Authorization: Bearer`.

- **Content API** (`src/background/api.ts`; `apis.quran.foundation`, production) uses the `client_credentials` grant. The token and chapters list are cached in storage.
- **User API** (`src/background/auth.ts`; `apis-prelive.quran.foundation`, pre-production) uses Authorization Code + PKCE with refresh tokens. All calls go through `userFetch`, which refreshes the token when needed. Failures are logged and surface as `[]`, `false`, or `null` rather than exceptions, so check the service worker console when bookmarks or streaks look empty.

Audio URLs returned by `/recitations/{id}/by_ayah/{key}` are **relative paths** (e.g. `Alafasy/mp3/002255.mp3`); `api.ts` prepends `https://audio.qurancdn.com/` when the URL doesn't start with `http`. Translation responses contain HTML; `api.ts` strips tags before returning.

### Login flow

1. `startLogin` stores the PKCE verifier and state in `chrome.storage.session`, then opens the authorization page in a new tab.
2. The provider redirects to `https://0xnoramiya.github.io/wiqaya/callback.html`, which is `docs/callback.html` in this repo.
3. That page calls `chrome.runtime.sendMessage(EXT_ID, { type: 'AUTH_CALLBACK', code, state })`.
4. The `onMessageExternal` listener in `src/background/index.ts` calls `completeLogin`, which checks the state and exchanges the code for tokens.

These must stay in sync, or login breaks:

- `key` in `manifest.json` pins the extension ID, and `EXT_ID` in `docs/callback.html` must equal the ID derived from it.
- `REDIRECT_URI` in `auth.ts` must match the hosted page, and `externally_connectable` in `manifest.json` must cover its origin.

`public/callback.html` is an unused older version that still gets copied into `dist/`. Edit `docs/callback.html` instead.

### Website

`docs/` is served by GitHub Pages from `main`, so pushing changes there publishes them immediately. That includes the two callback pages, which released builds depend on.

- The home page is about the Windows app. Its panels copy the app's own layout, colours and wording, so when a page in `pages.rs` or a colour in `gfx.rs` changes, change `docs/style.css`, `docs/island.js` and `docs/index.html` too.
- The demonstration is drawn by `render(t)` in `docs/island.js`, from the time alone, with no CSS transitions. In the browser console, `wiqayaDemo(12.6)` stops it at one moment.
- No ayah is written in the page. It loads them from `api.quran.com` when it opens, and shows covered words when it can't.
- `docs/fonts/` are the app's fonts, cut down with `pyftsubset`.

### Build details

- Vite 6 + `@crxjs/vite-plugin` reads `manifest.json` directly and produces an MV3 build in `dist/`.
- Tailwind CSS v4 via `@tailwindcss/vite` (no `tailwind.config.js`; class scanning happens automatically).
- The version number is hardcoded in `package.json`, `manifest.json`, and the footer of `src/popup/App.tsx`.

## Windows app (`app/`)

A native Windows app in Rust that is meant to replace the extension. It shares no code with it. An island at the top edge of the screen counts time at the PC, and opens a passage of the Quran when the time is up. The user then reads (ayat, translation, tafsir, recitation) and writes a reflection. It replaces site tracking with a timer and alarms, at set times or beside a prayer. A break is for reading, for memorising, or for each in turn.

```bash
cd app
cargo test                  # core logic, runs on Linux
cargo test settles          # a single test, by name
cargo wcheck                # type-check the Windows program from Linux
cargo win                   # release build: target/x86_64-pc-windows-gnu/release/wiqaya.exe
```

Building from Linux or WSL needs `rustup target add x86_64-pc-windows-gnu` and the `gcc-mingw-w64-x86-64` package.

- `core/` has everything that needs no window: timer, alarms, prayer times, memorising, plans, word timings, search, springs, text editing, journal, settings, sign-in rules, API parsing. Put logic here, with tests.
- `wiqaya/` is the Windows program. The UI is drawn by hand with Direct2D and DirectWrite, with no web view or UI framework. `pages.rs` draws and `app.rs` decides. Drawing a page also records its click targets (`Hit`), so there is no separate layout step.
- The window has a fixed size and never moves. The island animates inside it, and `fit_region` limits clicks to the island's shape. If that breaks, the app swallows clicks meant for the windows behind it.
- At rest the only thing running is a 5-second tick. Frames are drawn only while something moves or changes, so don't add timers that run at rest.
- It never takes the keyboard when it opens by itself, only after a click or a menu choice.
- `Settings` in `core/src/settings.rs` loads files from older and newer versions. Give a new enum field `#[serde(deserialize_with = "or_default")]`, or an unknown value resets every setting.
- Colours come from the theme: `ui.ink` in pages, `gfx::palette` for a theme's page and `gfx::closed` for the closed island, which is black in every theme. Keep text at a contrast of 4.5 or more on `page` and `lift`. The page textures in `assets/themes/` are evened out so that this also holds on their darkest and lightest grain.
- An alarm compares the minute on the wall clock on every tick (`alarm::Watch`). It works with the timer off, rings when missed by less than 30 minutes, and cannot wake a sleeping PC.
- Alarm sounds are nature sounds on purpose, since many Muslims avoid bells and music.
- When the timer ends, the page waits until nobody has typed or moved the mouse for 5 seconds, for at most 3 minutes (`timer::wait_for_a_pause`). Alarms do not wait.
- `prayer.rs` works prayer times out on the PC. The extra minutes in each schedule of `METHODS` were measured against the times the authorities publish, so don't "correct" them from a formula. `Calendar` in `Sky` holds the two things only Windows knows: the clock's distance from UTC on a day, and whether that day is in Ramadan.
- `assets/cities.txt` is from GeoNames (CC BY 4.0), which has to stay credited on the Prayer times page.
- `progress.json` holds what is being memorised and today's share of a plan. `Settings` holds only choices.
- A passage is split into words by `words::split`. The word timings and meanings from the API are used only when they have the same number of words, because some ayat are counted differently.
- While a recitation plays, a timer wakes the app at the next word only (`follow_words`).
- On pages where `Page::searches()` is true the keyboard writes into `m.search`, otherwise into the reflection in `m.editor`. Use `field()` in `app.rs`.
- Windows can call the window procedure from inside our own calls. `with()` in `main.rs` skips the app in that case, so never hold the app while something modal runs, such as the tray menu.

To check changes on Windows (`.exe` files run directly from WSL):

- `WIQAYA_SECONDS=10` runs a short timer that also counts with nobody at the PC. `WIQAYA_DIR` moves the settings, journal and cache out of the real profile. From WSL, pass both with `WSLENV=WIQAYA_SECONDS:WIQAYA_DIR/p`.
- A build with `--features shots` accepts `--shots <dir>`, which draws every page with real content into 990x1020 premultiplied BGRA files. That build also mutes all sound. Give it its own `--target-dir` to keep it apart from the release build. It also reads `idle.txt` in the data folder, if there is one, as the milliseconds since the last key press, so a script can pretend that someone is typing.
- Setting `WIQAYA_API_SAMPLES` to a folder of saved API responses enables the ignored core test when run with `cargo test -- --include-ignored`.

Quran content comes from the public `api.quran.com/api/v4` and is cached for 7 days, the longest the Quran Foundation terms allow. Never commit Quran, translation or tafsir text, never type it from memory, and always credit the source shown. Client secrets must never go into the app.

### Signing in to Quran.com

The app is a public OAuth client: Authorization Code with PKCE and no secret. Quran Foundation wants an `https` redirect address, so the browser goes through a page of ours:

1. `account.rs` listens on a free port on `127.0.0.1` and opens the authorization page. The port is the first part of `state`.
2. The provider redirects to `docs/app-callback.html` (GitHub Pages), which passes the answer on to `127.0.0.1` at that port.
3. The app checks `state`, exchanges the code, and stores the tokens encrypted with DPAPI in `%LOCALAPPDATA%\Wiqaya\account.dat`.

`CLIENT_ID` in `core/src/signin.rs` is empty until an app is registered, and the sign-in row stays hidden until then. The page's address must be registered exactly as `PAGE` in the same file. The extension's `docs/callback.html` is separate, and its client has a secret, so it cannot be reused here.

In a `--features shots` build, setting `WIQAYA_PRETEND` signs in against `http://127.0.0.1:8765` instead, and writes the address it would open to `opened.txt` in the data folder.

### Releasing the app

A normal build has the paths of the PC it was built on inside it. For a release, run this in `app/`, then zip the exe with the font licences from `assets/fonts` as `wiqaya-windows.zip`:

```bash
RUSTFLAGS="--remap-path-prefix=$PWD=wiqaya --remap-path-prefix=$HOME=build" cargo win --target-dir target/share
```

App releases use tags like `app-v0.1.0` and must be marked as pre-releases, because `releases/latest` has to keep pointing at the extension. The website links to the zip by its tag.

## Conventions specific to this codebase

- When you read time-tracking state, **always** rehydrate from `chrome.storage.local` inside the alarm handler. Module-level variables in `tracker.ts` are best-effort caches and may be stale or zeroed after an SW restart.
- Use the `findTrackedSite(domain, trackedSites)` helper rather than direct `===` comparisons; it handles `www.` stripping and subdomain matching consistently.
- Store dates as **local-time** `YYYY-MM-DD` strings via `todayString()` in `tracker.ts` when the semantic is "which calendar day". Don't use `toISOString()`, which gives the UTC day. `Dashboard.tsx` and `logActivityDay` in `auth.ts` still do this, so they are a day off for part of each day outside UTC.
- Async responses from the background must `return true` from the `onMessage` listener to keep the channel open.
- The overlay must remain in a Shadow DOM. Add overlay styles to `src/content/overlay.css` using the existing `wiqaya-*` classes; don't reach into the host page's `<head>`.
- Both UIs support dark and light themes through a `wiqaya-light` class on their root element. The popup's light mode works by overriding specific Tailwind classes in `src/popup/popup.css` (e.g. `.wiqaya-light .bg-slate-800`) plus inline `isLight` styles, so a new Tailwind color class needs a matching override there.
