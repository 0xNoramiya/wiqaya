# Wiqaya (وقاية)

**The Quran opens when you pause.**

Wiqaya makes room for the Quran in time spent at a screen. It comes in two versions, which share no code:

- **[Windows app](#windows-app)**: an island at the top edge of the screen that counts your time, and opens a passage to read, hear and reflect on. This is the one being developed.
- **[Chrome extension](#chrome-extension)**: the first version, which opens an ayah over a website once you reach your limit there. It was built for the Quran Foundation Hackathon 2026.

**Website, with a live demonstration:** <https://0xnoramiya.github.io/wiqaya/>

## Windows app

![Four pages of the app: the timer, an alarm beside a prayer, an ayah being memorised with every word covered, and a plan to finish the Quran by a date](app/preview.png)

### Try it

1. Download `wiqaya-windows.zip` from the [app release](https://github.com/0xNoramiya/wiqaya/releases/tag/app-v0.1.0) and unpack it anywhere.
2. Open `wiqaya.exe`. There is no installer. Windows warns about it because it isn't signed yet: choose **More info**, then **Run anyway**.
3. Move the mouse to the top edge of the screen and press **Read now**. Or keep working, and it opens by itself after 45 minutes at the PC. You can change that time.

It runs on Windows 11. Windows 10 should work but hasn't been tested. There is no Mac version yet.

### What it does

- **Waits for a pause.** When the time is up, it holds back while you are typing, for at most 3 minutes.
- **Reading.** Ayat with a translation, tafsir and recitation. Words light up as they are recited, and pressing one shows its meaning.
- **Reflection.** You write what stood out, and find it again in a journal and the next time you read the same ayat.
- **Memorising.** The same ayah returns with more of its words covered until you can recite it, and then after longer and longer gaps.
- **Alarms** at a set time or beside a prayer, such as 10 minutes after Fajr. They ring with sounds from nature. Prayer times are worked out on your PC, so please compare them with your mosque before you rely on them.
- **A plan** to finish the Quran by a date or an Eid. A missed day is spread over the days left.
- **Five looks**, three places to hang and four text sizes.

It is written in Rust and draws its own interface, with no browser inside. The program is one file of 4 MB, and uses next to no processor time while it waits.

### What isn't there yet

Signing in to Quran.com is built, but stays hidden until Quran Foundation approves the permissions it needs (`openid`, `note.create` and `note.publish`). After that come keeping reflections as notes on Quran.com, sharing them on QuranReflect, and reading a few reflections by others once you have written your own.

### Privacy

Reflections, settings, your city and your progress stay in `%LOCALAPPDATA%\Wiqaya`. The app contacts `api.quran.com` and `audio.qurancdn.com` for Quran content, and nothing else. There are no accounts, analytics or ads. The code holds no client secret.

### Build the app

You need [Rust](https://rustup.rs). On Linux or WSL, also run `rustup target add x86_64-pc-windows-gnu` and install `gcc-mingw-w64-x86-64`.

```bash
cd app
cargo test      # the logic, on any system
cargo win       # target/x86_64-pc-windows-gnu/release/wiqaya.exe
```

`app/core` holds the logic and its tests, and `app/wiqaya` the Windows program. [CLAUDE.md](CLAUDE.md) describes how they work.

### Credits

- Quran data provided by [Quran Foundation](https://quran.foundation). The app names the translator, the tafsir and the reciter wherever it shows their work.
- Cities from [GeoNames](https://www.geonames.org), under CC BY 4.0.
- Alegreya, Alegreya Sans, Amiri and Amiri Quran, under the SIL Open Font License.
- Page textures and alarm sounds were generated with Higgsfield. No Arabic or religious text was generated.

## Chrome extension

### Quick install (no build required)

For judges and anyone who just wants to try it:

1. Download `wiqaya-extension.zip` from the [v1.0.0 release](https://github.com/0xNoramiya/wiqaya/releases/tag/v1.0.0).
2. Unzip the file to any folder.
3. Open `chrome://extensions` in Chrome and toggle on **Developer mode** (top right).
4. Click **Load unpacked** and select the unzipped folder.
5. Pin Wiqaya to your toolbar — click the icon to add a site and set a time limit.

The released bundle is pre-built with valid Pre-Production Quran Foundation API credentials, so login, bookmarks, verse fetching, and streaks all work out of the box.

### How it works

1. **Add sites** — youtube.com, twitter.com, reddit.com, etc.
2. **Set time limits** — global or per-site (1–60 minutes)
3. **Browse normally** — Wiqaya tracks time with a live badge counter
4. **Threshold hit** — a full-page verse overlay fades in
5. **Engage** — read Arabic text, reveal translation, listen to recitation
6. **Continue** — after engaging, dismiss and get a grace period

### Features

- **Quran Verse Overlay** — Arabic in Uthmani script (Amiri font), tap-to-reveal translation, audio recitation with waveform visualizer, bookmark button
- **Time Tracking** — per-site limits, live badge counter, daily reset at midnight
- **Popup Dashboard** — verses read today/all-time, time per site, streak counter, live refresh
- **Site Management** — watch list, quick-add common sites, custom domains
- **Engagement Gating** — "Continue Browsing" only after 30s, translation reveal, or audio play
- **Bookmarks & Streaks** — save verses, track daily reading streaks, sync across devices via the User API
- **OAuth 2.0 + PKCE** — sign in to your Quran Foundation account from the extension popup; redirect URI is the project's GitHub Pages site
- **Dark / Light Theme** — warm mushaf-inspired light mode for the day, hushed dark mode for the night
- **Local-first privacy** — your watchlist and time data never leave your browser; only the Quran Foundation APIs are contacted

### Quran Foundation API usage

#### Content API (v4) — `apis.quran.foundation`, client-credentials grant

| Endpoint | Purpose |
|----------|---------|
| `GET /api/v4/verses/random` | Random verse with Uthmani script |
| `GET /api/v4/quran/translations/{id}` | Translation for a verse |
| `GET /api/v4/chapters` | Chapter names (cached locally after first fetch) |
| `GET /api/v4/recitations/{id}/by_ayah/{key}` | Audio recitation URL |

#### User API (v1) — `apis-prelive.quran.foundation`, OAuth2 Authorization Code + PKCE

| Endpoint | Purpose |
|----------|---------|
| `POST /auth/v1/bookmarks` | Save verse bookmark |
| `GET /auth/v1/bookmarks` | List bookmarks |
| `DELETE /auth/v1/bookmarks/{id}` | Remove bookmark |
| `POST /auth/v1/reading-sessions` | Log reading session |
| `POST /auth/v1/activity-days` | Log daily activity |
| `GET /auth/v1/streaks` | Reading streak data |

The User API uses Quran Foundation's custom `x-auth-token` / `x-client-id` header convention rather than `Authorization: Bearer`. The OAuth callback page lives at `https://0xnoramiya.github.io/wiqaya/callback.html` and forwards the auth code back to the extension via `chrome.runtime.sendMessage` (the extension ID is pinned via `manifest.json`'s `key` field, so it stays stable across machines).

### Build the extension

```bash
git clone https://github.com/0xNoramiya/wiqaya.git
cd wiqaya
npm install
```

Create `.env` from the example and fill in your Quran Foundation API credentials (Content API for verses, Pre-Production User API for OAuth):

```bash
cp .env.example .env
# Required:
#   VITE_QF_CONTENT_CLIENT_ID, VITE_QF_CONTENT_CLIENT_SECRET   (Content API)
#   VITE_QF_AUTH_CLIENT_ID,    VITE_QF_AUTH_CLIENT_SECRET      (User API, PKCE)
```

Build and load:

```bash
npm run build
```

1. Go to `chrome://extensions`
2. Enable **Developer mode**
3. Click **Load unpacked** → select the `dist/` folder

For development with hot reload:

```bash
npm run dev
```

Produce a distributable zip (`wiqaya-extension.zip` at repo root) for releases:

```bash
npm run package
```

### Demo video of the extension

**Watch on YouTube:** <https://youtu.be/lHm1ml_M68I>

A 2:45 narrated walk-through (1920×1080, ElevenLabs voiceover) built with the [HyperFrames](https://hyperframes.dev) framework. The source compositions live in `demo-video-hf/` (gitignored, regenerable locally). Seven scenes: the problem, the idea (with وقاية as a visual anchor), the four-step method, the verse experience, a 20-second slot for live screen-recording footage, the feature summary, and the closing verse.

To re-render locally:

```bash
cd demo-video-hf
ELEVENLABS_API_KEY=sk_... python3 generate-audio.py   # produces audio/scene-{1..7}.mp3
npx hyperframes render                                # produces wiqaya-demo.mp4
```

`SCRIPT.md` and `DESIGN.md` in that folder document the narration script and the visual identity rules.

### Tech stack

| Layer | Technology |
|-------|-----------|
| Extension | Chrome Manifest V3 (pinned key for stable extension ID) |
| Frontend | React 18 + TypeScript (strict) |
| Styling | Tailwind CSS v4 + custom CSS |
| Build | Vite 6 + @crxjs/vite-plugin |
| Content API | Quran Foundation Content API v4 |
| User API | Quran Foundation User API v1 (Pre-Production) |
| Auth | OAuth 2.0 Authorization Code + PKCE, callback on GitHub Pages |
| Overlay | Shadow DOM (style isolation, no CSS leakage) |
| Fonts | Amiri (Arabic), Cormorant Garamond (display), Inter (body) |
| Demo video | HyperFrames + ElevenLabs TTS (multilingual_v2) |

### Architecture

```
Background Service Worker
  ├── Time tracking            chrome.alarms (15s tick), chrome.tabs, chrome.idle
  ├── Content API client       client_credentials grant; caches token + chapters
  ├── User API client          PKCE login, x-auth-token / x-client-id headers,
  │                            refresh-token rotation, pendingAuth in storage.session
  └── External-message handler onMessageExternal listener for AUTH_CALLBACK from
                                the GitHub Pages redirect

Content Script  (Shadow DOM)
  └── React overlay            mounted into shadow root for full style isolation;
                                listens for TRIGGER_OVERLAY from background

Popup  (React)
  ├── Dashboard                live stats — verses today, time per site, streak
  ├── Sites                    add/edit watch list and per-site limits
  ├── Saved                    bookmarks pulled from User API
  └── Settings                 theme, translation, reciter, global time limit, login

Storage
  └── chrome.storage.local     single source of truth (WiqayaStorage in shared/types.ts);
                                tracker re-reads on every tick because MV3 service workers
                                are killed and rehydrated.
```

## License

MIT, see [LICENSE](LICENSE). Quran text, translations, tafsir and recitations belong to their own publishers.
