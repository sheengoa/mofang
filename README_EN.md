# MoFang 墨坊

**Turn scattered material into publishable content.**

PC content creation workbench · Windows / Linux
Website: [mofang.sheengo.ai](https://mofang.sheengo.ai) · [中文](./README.md)

## What is this

MoFang is a desktop workbench built for content creators, covering the full pipeline of "collect material → manage assets → create with AI". It is not just a clipboard tool, nor just an image-generation tool — it stitches capture, asset management, and AI production into a single workflow: everything you casually collect while browsing becomes instantly available when you create.

## Who is it for

| If you are | MoFang gives you |
|:---|:---|
| Short-video / e-commerce creator | A place to sink and organize assets, storyboard-driven production, batch image & video generation |
| Social media operator / copywriter | Instant capture and reuse of ideas and scripts, with version history to fall back on |
| Heavy clipper / hoarder | A local content library that "takes everything in, finds anything, keeps it all under control" |
| AI image / video tinkerer | A traceable chain of prompt → reference → output, with channels and proxies managed in one place |

## Workflow

```mermaid
flowchart LR
    subgraph collect["Collect"]
        A1["Clipboard history"]
        A2["Quick input"]
        A3["Files / images"]
    end
    subgraph manage["Manage"]
        B1["Resource library<br/>groups · annotations · versions · search"]
    end
    subgraph create["Create"]
        C1["Project canvas<br/>show → episode → scene → shot"]
        C2["Free canvas<br/>node-based image generation"]
    end
    subgraph output["Output"]
        D1["Finished works back to library"]
    end
    A1 --> B1
    A2 --> B1
    A3 --> B1
    B1 --> C1
    B1 --> C2
    C1 --> D1
    C2 --> D1
    D1 --> B1
```

Capture casually while browsing — copy a line of copy, save an image, drop a file; everything sinks into the resource library automatically. When creating, reference them on the canvas (project canvas for storyboard workflows, free canvas for spontaneous generation). AI outputs flow back into the library and become material for the next piece. When publishing, paste from the library or the radial menu in one click, or drag a whole group out natively.

## Screenshots

| Free canvas · node-based AI generation | Project canvas · storyboard management |
|:---:|:---:|
| ![Free canvas](assets/screenshots/free-canvas.png) | ![Project canvas](assets/screenshots/project-canvas.png) |
| **Clipboard · card-based history** | **Quick input · scenario phrases** |
| ![Clipboard](assets/screenshots/clipboard.png) | ![Quick input](assets/screenshots/quick-input.png) |
| **Resource library · content as files** | **Settings** |
| ![Resources](assets/screenshots/resources.png) | ![Settings](assets/screenshots/settings.png) |

## Core capabilities

### Clipboard manager

- Automatically records text and image copy history; FTS full-text search hits instantly even in long texts
- One-click paste to the cursor position; text / link records are directly editable
- Configurable retention period and history cap with automatic cleanup
- Privacy protection: pause capture with one click, exclude sensitive copies by source window / process

### Resource library

- Content is files: a dedicated library folder (customizable location) you can open with any file manager
- Multi-level groups + three entry points for moving content; missing target folders are created automatically, name conflicts cancel the whole move
- Find & replace in the body text (Ctrl+F), with history refill and find/replace swap
- Text annotations: select text to add multi-color highlights, with a list for locating and counting
- Version history: record, compare, and restore past versions of text and files
- Missing-file tracing: review, relink, or clean up external files that were moved or deleted
- Notes participate in search; images, audio, and video play inline
- Image text search: a local engine extracts text inside images in the background (Windows.Media.Ocr / tesseract, fully local, zero upload) so keywords visible in screenshots become searchable
- Tags: flat many-to-many tags complement hierarchical groups, with card/detail/batch entry points; tag names join every search path
- Restorable trash; whole-library backup export / import (data + assets)

### Quick input

- Organize common phrases and code snippets by scenario groups
- 10 placeholders including `{{date}}` `{{time}}` `{{datetime}}` `{{clipboard}}`, expanded at paste time; time tokens support relative offsets and Chinese formatting — `{{date+1d}}` tomorrow, `{{date-7d}}` a week ago, `{{date_cn}}` 2026年12月10日, `{{week}}` weekday, `{{time_s}}` with seconds ("More" in the editor lists all; invalid tokens are kept verbatim)
- Click to paste, no manual copying

### Project canvas (AI video production)

- Show → Episode → Scene → Shot four-layer structure, with an episode status machine (new / script / storyboard / generating / done)
- Global libraries reused across shows: characters (bio prompt + portrait), locations, props
- Asset linking: library files attach to episodes or shots (one file, one record); records follow renames and migrations automatically
- Generation tracing: an explicit prompt → image → video chain; every asset remembers what generated it
- Deleting project structures removes metadata only — asset files always stay in the library

### Free canvas (AI image generation)

- Infinite canvas + compile-time registered node base: text (prompt), image (generation), reference (library asset), note
- Connections mean references: drag to connect, lift & retarget, Shift+right-click to cut, drop on empty space to create a node and auto-connect
- AI generation: OpenAI-compatible + Gemini, fully relayed through Rust (keys never reach the frontend); cancellable, no automatic retries
- Channels & proxying: multiple channels with per-channel proxy and a global default proxy fallback
- Per-image streaming: concurrency capped at 4, each finished image fills its slot, completed images survive cancellation
- Outputs land in the library automatically; downstream references use the primary image; extract video frames (first / last / specified) as canvas references

### Radial menu

- A quick panel at the mouse cursor: Clipboard / Quick Input / Resources tabs
- Items paste on click, drag out natively on hold; the Resources tab supports whole-group operations — Shift+click to paste a group, hold to drag it out natively
- Number-key quick paste: press `1`-`9` right after summoning to paste the Nth list item — zero click from hotkey to paste; active while the search box is empty, digits type normally once you start searching
- Text-only groups merge into one paste; mixed content pastes as a file list

### System foundation

- Global hotkey, always-on-top display, optional hide-on-blur (launcher-style behavior)
- Light / Dark / Follow-system theme
- Bilingual UI (Simplified Chinese / English)
- Launch at startup, single-instance guard on Linux; automatic updates
- Crash records stay on-device (view the folder from Settings); anonymous error reporting is opt-in and off by default
- Built-in paste-environment diagnostics in Settings (Linux injection tooling and install hints)

### Browser collection (Chromium extension)

- Hover a video or image on any webpage and a "folder + save" badge appears: click to collect into the default group, or open the panel to pick quality and target group, with an optional "copy to clipboard after collecting"
- Right-click "Save to MoFang" covers text selections (.txt note), link bookmarks (.url), images and videos
- Format boundaries: direct media links and HLS/DASH manifests (lossless remux via ffmpeg) are collectible; blob:/MSE streams rely on the extension sniffing the real manifest URL (with blind spots); DRM-protected (Widevine etc.) content is technically impossible to collect and legally off-limits — the app offers no bypass
- Collection runs through a loopback service (127.0.0.1 + dedicated token); the extension pairs automatically on install (no pairing code) with live progress toasts and retry on failure
- Install: the extension folder ships inside the app, and **Settings → Collection → Browser Extension** walks you through it in three steps (copy the extensions-page address → enable Developer Mode → pick the extension folder in "Load unpacked", with a button that opens it) — it connects automatically while the desktop app is running, no pairing step needed, and the status flips to "Connected" on its own

### Screenshot & pins

- A hotkey (default `Ctrl+Shift+A`) freezes the current screen with crosshair + region selection and five actions: save to library (default group configurable), copy to clipboard, pin as a floating always-on-top image, extract text via local OCR, or translate (free engines)
- Annotate after selecting: rectangle / ellipse / arrow / pen with a single-button color palette (10 colors), two stroke widths, and undo/redo (Ctrl+Z) — markup applies to every action (WYSIWYG)
- In-place translation (WeChat-style): OCR line boxes locate text, free cloud engines translate it, and the translated text is painted back over the original blocks — copy the result as an image. Primary engine is the free Edge endpoint (no key needed, reachable from mainland China directly), with Google's free endpoint as fallback (needs a proxy; reads the `translate_proxy` / `ai_proxy` settings). Layout adapts per block; works great for UI / web / document screenshots — photo-grade backgrounds are not repaired (no inpainting)
- Pins can be dragged, zoomed with the wheel, and faded; hover reveals the pin toggle and close button
- Platform forms: Windows / Linux X11 select in-app; **Linux Wayland goes through the system screenshot portal** (xdg-desktop-portal — the selection is made in the system screenshot UI and the cropped image comes back), which is the correct posture under the compositor security model and slightly differs from X11
- Esc cancels; Enter runs the default action (configurable: save / copy / pin); double-click anywhere to copy right away — hands stay on the mouse

### Phone upload (LAN)

- Toggle it on in Settings, join the same Wi-Fi on your phone, scan the QR code (or type the URL) to reach the upload page: multi-select uploads with per-file progress and readable failures
- Uploads land in the "Phone Upload" group of the resource library; name conflicts get numbered suffixes and the resource page refreshes instantly
- Security trade-off: dedicated token + plain HTTP over LAN — the token keeps strangers on the same network from casually pushing files; regenerate the token any time (old one dies instantly), change the port, with built-in per-file size caps and concurrency limits

## Download

### System requirements

- Windows 10 or later, or Ubuntu 24.04 / compatible Linux distribution
- Linux requires Wayland (recommended) or X11 display server

> **Upgrade notice (0.1.9 and earlier)**: 0.1.10 rotated the update signing key, so older versions cannot auto-update — please download and install once from [Releases](https://github.com/sheengoa/mofang/releases); from 0.1.10 onward auto-update works normally.

### Windows

Download and run `MoFang_x64-setup.exe` (NSIS installer) or `MoFang_x64_zh-CN.msi` from [Releases](https://github.com/sheengoa/mofang/releases). Global shortcuts are registered by the app automatically.

> This is an open-source project without a code-signing certificate: if SmartScreen shows "Windows protected your PC" on first launch, click "More info → Run anyway". All installers are built from source by GitHub Actions and published on the Releases page.

### Linux

AppImage (recommended):

```bash
chmod +x MoFang.AppImage
./MoFang.AppImage
```

deb package:

```bash
sudo dpkg -i mofang_*.deb
```

## Quick start

1. Launch the app — it appears as a floating window; closing it keeps it alive in the tray
2. The Clipboard tab records your copy history automatically; click any record to paste
3. Set your library folder in "Library Settings", then drop files in — they are managed automatically
4. Create groups in Quick Input, store your phrases, click to paste
5. On the canvas, drop reference images, write prompts, wire nodes, generate — outputs land in the library
6. Ubuntu global shortcuts bind the `mofang-ctl` controller (ships with installers; deb installs it to `/usr/bin/mofang-ctl`, AppImage carries it under `usr/bin/` of the mount point) via "Settings → Keyboard → Custom Shortcuts":

   | Name | Command | Suggested Shortcut |
   |:---|:---|:---|
   | MoFang — Window | `mofang-ctl show` | `Ctrl+Shift+V` |
   | MoFang — Radial Menu | `mofang-ctl radial` | `Ctrl+Shift+B` |
   | MoFang — New Clipboard | `mofang-ctl new-clipboard` | `Ctrl+Shift+N` |

## Tech stack

| Layer | Technology |
|:---:|:---|
| Desktop framework | Tauri 2.x (Rust) |
| Frontend | React 19 + TypeScript |
| Build tool | Vite |
| UI styling | Pure CSS |
| State management | Zustand |
| Local storage | SQLite (rusqlite, bundled) |
| Internationalization | react-i18next (Simplified Chinese / English) |

### Language landscape & division of labor

The two-language core (TypeScript + Rust) is the inherent shape of the Tauri architecture — not something to "unify". Each language has a clear territory; place new code by the table:

| Language | Territory | Boundary |
|:---|:---|:---|
| TypeScript | all of `src/` | the only UI-layer language |
| Rust | the `src-tauri/` backend | the only backend / system-layer language; `src-tauri/src/bin/` also holds the `mofang-ctl` controller shipped with Linux installers and the X11 diagnostic `mofang-doctor` |
| CSS | `src/styles/` | the only styling language — deliberately no Tailwind / SCSS or other preprocessors |
| Node (ESM) | `scripts/*.mjs` | toolchain only: code generation, release, controller placement, Rust test entry |

New scripts default to Node (toolchain) or Rust (needs to ship with installers); GNU make / Batchfile / Shell / Python do not enter the repo.

## Development guide

### Prerequisites

- Node.js 22.22.2+ (22.x) / 24.15+ (24.x) (the floor follows the dependencies; both supported lines are covered by the CI matrix — `engines` in `package.json` is authoritative; Node 26 fails the test suite in practice, do not use it), pnpm (version pinned by the `packageManager` field), Rust 1.90+ (stable), Tauri CLI
- Linux system dependencies:

```bash
# Ubuntu 24.04
sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev \
  libayatana-appindicator3-dev libxdo-dev xdotool xclip
```

### Local development

```bash
git clone https://github.com/sheengoa/mofang.git
cd mofang

pnpm install

pnpm tauri dev     # development mode
pnpm tauri build   # production build

pnpm test:rust     # Rust lib tests (Windows embeds the manifest via RUSTFLAGS automatically, same as CI)
pnpm test:e2e      # Browser e2e (Playwright/Chromium; run `pnpm exec playwright install chromium` before the first run)
pnpm bundle:ctl    # Pre-step for any Linux cargo command: build & place the mofang-ctl controller (tauri-build validates the externalBin path; the bundler does not compile it)
pnpm fetch:ffmpeg  # Place ffmpeg for video frame extraction / speech transcription (pinned version + SHA-256 check; skip if ffmpeg is already on PATH)
pnpm bundle:extension  # Build the browser extension and mirror it into src-tauri/resources/extension/ (runs automatically before `tauri build` bundles; skip it unless debugging web collection — then load extension/dist/)
pnpm smoke         # Real-app smoke test: launch the release binary with an isolated data dir and verify it starts, creates the database and logs no panic (run `pnpm tauri build` first; the CI release build runs it automatically)
```

> Windows note: if Visual Studio lives outside the default location (missing SDK registry entries), or building from Git Bash fails with a `link.exe` conflict (the wrong `/usr/bin/link.exe` gets picked up), use a local launcher script that sets up the MSVC/SDK environment: put the real MSVC `bin\Hostx64\x64` first on `PATH` and point `INCLUDE`/`LIB` at the MSVC and Windows SDK include/lib directories.

### Canvas architecture & adding nodes

Source files in the canvas domain (free canvas + project canvas) are capped at 1000 lines (target 700-800), enforced by rule 27 in `src/testing/architectureGuard.test.ts`.

- Free canvas `src/pages/CanvasPage/`: `FreeCanvas.tsx` is the composition layer; `nodes/` is a compile-time registered node base (`NODE_DEFS: Record<CanvasNodeType, NodeDefinition>` declares ports/colors/sizes/menu groups, `NodeShell` provides unified chrome, content components dispatch on a single path), with `engine/` and `layers/` as gesture-engine and rendering sublayers.
- Project canvas `src/pages/ResourcePage/projectView/canvas/`: `ProjectCanvasShell.tsx` is the shell and composition layer, `projectProvider.ts` provides its context; `types/layout/colors` module layer, `engine/` data & gesture hooks (useCanvasData/useGroupOps/useCanvasView/usePorts/useNodeMetrics/useWorkflowSeed), `layers/` rendering components (SceneFrames/WiresLayer/NodeExtras/CanvasBars/Dialogs) and `DetailWindow.tsx` (detail window). Project node definitions live in `src/pages/CanvasPage/nodes/project/` — the project canvas is built on the free-canvas base.
- Adding a node (free canvas): 1) add the type to `CanvasNodeType` (store union type + Rust `NodeMeta` serde variant + two i18n entries); 2) write a self-contained def file under `nodes/` (ports, colors, default size, menu group; add `Component`/`onDoubleClick` when interaction is needed); 3) register one line in `nodes/registry.ts`. The type system guarantees registration completeness.

## Project structure

The full directory map, the "where does new code go" decision tables (one for TypeScript, one for Rust), dependency direction and the list of guard rules live in [ARCHITECTURE.md](ARCHITECTURE.md) — the single source of truth for the project's architecture; migration progress is at its end. The entry point for development sessions is `AGENTS.md`. Only the top-level layout, which does not change with refactoring, is listed here:

```
├── src/                    # Frontend: pages / components / stores / domain / hooks /
│                           #   styles / i18n / utils / types / dev (browser mock) / testing (guards)
├── src-tauri/              # Tauri backend (src/ holds the Rust sources, bin/ the standalone binaries shipped with the app)
├── extension/              # Chromium extension (browser collection)
├── e2e/                    # Playwright browser e2e (settings, global search, radial menu, resource library; runs on the dev mock)
├── config/media-types.json # Single source for extension lists
├── scripts/                # Node ESM toolchain: generators, build & release scripts, Rust test entry, real-app smoke test
├── packaging/              # Flatpak manifest
└── public/  assets/        # Static assets, README screenshots
```

Naming note: the in-app feature is called "Quick Input" (快捷输入); code and IPC commands keep the historical identifiers `quick_input` / `phrases` (e.g. `get_all_phrases`, the `phrases` table) as semantic equivalents. The on-disk library conventions (attachment folder `.copy-creator/attachments`, auto-naming prefix `copy-creator-{id}-`) are compatibility contracts for existing data and stay unchanged.

The extension list is a single configuration source: `config/media-types.json` together with `scripts/generate-media-types.mjs` generates TS / Rust code — after editing the config, run `pnpm gen:media-types` and commit the generated files.

## License

This project is licensed under the [MIT License](LICENSE).

The ffmpeg binary bundled with the installers is third-party software licensed under the [LGPL-3.0-or-later](https://www.gnu.org/licenses/lgpl-3.0.html) — an unmodified copy of an `lgpl` build by [FFmpeg-Builds](https://github.com/FFmpeg-Builds/FFmpeg-Builds), which omits GPL-only libraries. The app runs it as a separate program and does not link it into its own code. The license texts, the build origin and the location of the corresponding source are in [THIRD_PARTY_NOTICES.txt](src-tauri/resources/ffmpeg/THIRD_PARTY_NOTICES.txt), which ships with every installer. Recipients may replace the binary with another build, including a modified one.

Forked from [hu-qi-jia/copy-creator](https://github.com/hu-qi-jia/copy-creator) — thanks to the original author and contributors for their open-source work.
