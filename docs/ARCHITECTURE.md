# ZHU — Architecture

This document is the single source of truth for module boundaries and data contracts.
It covers Phase 1 of the master prompt ("Architecture and feasibility").

## 1. Measured development environment (2026-11-17)

| Item | Value | How measured |
|---|---|---|
| OS | Windows 11 Pro 10.0.26200, x64 | `ver` |
| GPU | NVIDIA GeForce RTX 5060 Laptop GPU, 8151 MiB | `nvidia-smi` |
| NVIDIA driver | 581.34 | `nvidia-smi` |
| CUDA toolkit (nvcc) | not installed — not required (CUDA runtime comes from pip wheels) | `nvcc` |
| MSVC | Build Tools 2022, 14.44.35207 | `vswhere` |
| Windows SDK | 10.0.26100.0 | filesystem |
| WebView2 runtime | 157.0.4341.46 | filesystem |
| Node.js | 18.20.5 / npm 10.8.2 | `node --version` |
| Python | 3.13.0 x64 | `python --version` |
| Rust | not present at start; installed via `winget install Rustlang.Rustup` | — |
| RAM | 16 GB | `/proc/meminfo` |

Node 18 constrains front-end tooling: Vite 6 and Tailwind CSS 3.4 are used, because Tailwind 4 and Vite 7 require Node ≥ 20.

## 2. Feasibility matrix

| Capability | Classification | Notes |
|---|---|---|
| Tauri 2 shell, windows, tray, global hotkeys, autostart, single instance | Fully supported | Official Tauri 2 plugins. |
| Custom title bar with Windows Snap | Platform limitation | `decorations:false` + drag region keeps drag-to-edge snap, Win+Arrow, and double-click-maximize. The Windows 11 *Snap Layouts flyout* on hovering the maximize button is **not** available with custom chrome. |
| Window opacity | Native Windows integration | `opacity.rs` makes ZHU's windows layered with one alpha value (`SetLayeredWindowAttributes`), so the transparency covers whole windows, the chat tabs' separate web views included. A hook keeps the layered style when the window library rewrites the extended style. 40–100% in the title bar; hiding ZHU starts it at 80%. |
| Hide from the taskbar and Alt+Tab | Native Windows integration | Tauri's `skipTaskbar` only deletes the taskbar tab and leaves a window in Alt+Tab, so `bars.rs` sets the tool-window style on both windows (main, floating icon). It also keeps that style when the window library rewrites the extended style (show, hide, maximize, always on top), and parks a minimized window off screen, where Windows would otherwise leave a title-bar stub on the desktop. While hidden, the main window is always on top (nothing else could bring it back from behind other windows; the same hook sets that state again if something removes it). The windows stay visible on the user's screen and are left out of captures (the last row of this table); see `docs/SECURITY_PRIVACY.md` §4. The switch is remembered (`start_state.rs`, `start-state.json`, with each mode's opacity): the main window is created invisible and, if ZHU closed hidden, made a hidden window (tool window, capture exclusion, opacity) before it is first shown. |
| Microphone capture | Fully supported | WASAPI through PyAudioWPatch. |
| System audio (loopback) capture | Native Windows integration | WASAPI loopback through PyAudioWPatch. Per-application capture (`AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK`, Win10 2004+) is **not** implemented; see §8. |
| Local STT on GPU | Requires hardware benchmarking | faster-whisper / CTranslate2 with CUDA 12 + cuDNN 9 pip wheels. RTX 50 (Blackwell, sm_120) support is verified by `engine/benchmarks/stt_benchmark.py`; results are in `docs/BENCHMARKS.md`. |
| CPU fallback | Fully supported | CTranslate2 int8 on CPU, or Parakeet INT8 on ONNX Runtime. |
| NVIDIA Parakeet TDT 0.6B (v2, v3) | Fully supported, benchmarked | ONNX export run on ONNX Runtime without PyTorch or NeMo: DirectML (FP32) on the GPU, INT8 on the CPU. CUDA was rejected because onnxruntime-gpu ≥ 1.27 targets CUDA 13 and the CUDA provider would push the installer past 2 GB; see BENCHMARKS.md. |
| Silero VAD | Fully supported | ONNX model bundled with faster-whisper and run through onnxruntime on CPU, without PyTorch. |
| Question detection | Fully supported | Deterministic rule-based pipeline on the CPU. No second model is loaded onto the GPU. |
| Screenshot: monitor, all monitors, active window | Native Windows integration | GDI BitBlt through `mss`; active-window bounds come from `DwmGetWindowAttribute(DWMWA_EXTENDED_FRAME_BOUNDS)`. Windows Graphics Capture was evaluated, but it needs a WinRT projection and a consent prompt per item, and it offers nothing extra for user-initiated still captures. DRM-protected content shows as black, which is expected and not bypassed. |
| Image clipboard | Native Windows integration | `CF_DIB` through Win32 `SetClipboardData` (ctypes). |
| Google Gemini, Groq, OpenRouter | Supported; not tested with real keys | OpenAI-compatible APIs with a no-payment tier (checked 2026-11-20). The model is chosen from the provider's own list on Connect. See `docs/PROVIDERS.md`. |
| OpenAI (ChatGPT models), Anthropic (Claude), DeepSeek, xAI (Grok) | Requires provider access | Official REST APIs. **They need a paid API key**: a consumer ChatGPT, Claude, Grok, or DeepSeek chat subscription does not include API access. |
| Custom models | Fully supported | Any number of user-defined OpenAI-compatible endpoints (local servers, gateways, other vendors); API key optional. Tested against a real local server. |
| Meta AI | Website only | There is no generally available public consumer API. Use it as an AI chat tab, or in the browser with the copy workflow. |
| AI chat tabs (embedded provider websites) | Supported; depends on each website | Provider sites cannot be framed (`X-Frame-Options` / CSP `frame-ancestors`), so each tab is a native child webview of the main window (Tauri `unstable` multi-webview) with a shared profile. ZHU fills the message box and attaches screenshots; it never signs in or submits. Sites change without notice, and some refuse sign-in in embedded browsers. Tested signed-out only; see `docs/WEB_CHATS.md`. |
| Credentials | Fully supported | Windows Credential Manager through `keyring`. Credentials are never written to SQLite or to logs. |
| Frozen pointer while hidden | Native Windows integration | A screen share draws the real pointer even over a window it leaves out. While ZHU is hidden (and the preference is on), `pointer_freeze.rs` installs a low-level mouse hook on a thread of its own: over ZHU's content it swallows mouse input, so the real pointer stands still where it entered, and a stand-in thread moves a click-through arrow window that is left out of captures (it shows the arrow cursor of the user's Windows pointer scheme, read from the scheme's file at the size Windows shows it there), and posts the movements, clicks, double-clicks, wheel turns and drags to the window under the arrow. What freezes is the whole page, title bar included, and none of the resize border (the 5 px strip along the top and the frame outside the other edges), so the real pointer is on the border when the arrow reaches it and Windows resizes as usual. Dragging the title bar: the page asks Windows for its drag (`WM_NCLBUTTONDOWN`, `HTCAPTION`), which would follow the standing pointer; a subclass of the main window takes that request and the stand-in moves the window with the arrow instead. Leaving, the real pointer glides from where it stood to the arrow (smoothstep, 0.1–0.3 s, on a timer of the hook's thread); a press on the way is held back and sent again with `SendInput` at the arrow once the hook has returned (Windows would start a drag of a window edge from the old place). The real pointer never rests on the page: it glides off to the nearest edge (ZHU hidden with the pointer over it, the window dragged over it). It lets go by itself when the stand-in stops answering, another window covers ZHU, or pen, touch or another program moves the pointer; showing ZHU again glides it to the arrow first. The decisions are a pure state machine with unit tests. |
| Typing copied code | Native Windows integration | `typeahead/` in the shell. Every copy in ZHU's page goes through the `clipboard_copy` command, which writes the clipboard and notes its sequence number (`GetClipboardSequenceNumber`): a code block's Copy button and Ctrl+C inside a code block arm the code, any other copy is text. A copy inside a chat website in ZHU is a sequence-number change while ZHU is in front and its page has no focus; it arms only if a strict classifier (`classify.rs`) says it is code. While code is armed, a low-level keyboard hook on its own thread takes the user's plain keys in Notepad or a known code editor (others after a shortcut), and a worker thread types the next step instead with `SendInput`: each character as the key that makes it in the keyboard layout of the window in front (`VkKeyScanExW`, checked with `ToUnicodeEx`, Shift and Caps Lock as needed), so editors take it as real typing; only a character the layout has no plain key for goes as a Unicode packet, alone (Windows 11 Notepad mixes up packets that come quickly). From the key that typed the last piece, the user's keys are kept from the editor until they pause for 1.5 s. The session (`session.rs`) goes by its own record of the keys: all of the user's plain keys are taken, so only its own typing and the shortcuts it lets through reach the editor, and a pause, Backspace (taken back step by step), Ctrl+A with Delete, saving or switching windows need no look at the editor at all. Only after what the keys cannot tell (a mouse button pressed in the editor's window, seen by a `WH_MOUSE_LL` hook that runs beside the keyboard hook; a selection; a shortcut that changes the text or moves the cursor) the next key first looks at the editor (`place.rs`, pure and unit-tested): the text around the cursor (an Edit or RichEdit box by `WM_GETTEXT` and `EM_GETSEL`, a Scintilla box such as Notepad++'s by `WM_GETTEXT` and `SCI_GETSELECTIONSTART`/`END`, else UI Automation's text pattern once it was seen to show what was typed), or, in VS Code and its relatives, the line and column of the status bar item `status.editor.selection` through UI Automation; whether code is left after the cursor there is seen in a picture of the window. The place follows from that, the code, and the page as it was when typing began; if it does not, nothing is typed (`lost`). An editor that shows neither is seen in a picture of its window (`screen.rs`, pure and unit-tested): `PrintWindow` with `PW_RENDERFULLCONTENT` (so ZHU's own window over it does not matter), the words read by `Windows.Media.Ocr`, the text cursor from `GetGUIThreadInfo` or the `OBJID_CARET` accessible object (Chromium and Electron report it) and otherwise found in the pixels as the thin upright line that blinks. Words are only used to tell which line of the code stands in which row; the cursor's column is measured from the width of a letter, with an error bound, and whether anything stands in a place is asked of the pixels. A hole in the middle is not filled from a picture (`lost`). Without a picture too, ZHU's own count is all there is. Per editor profile (`plan.rs`, with a simulated meddling editor as its test) a code editor is given nothing it reacts to: Enter is only pressed on an empty line (the line under the one being typed is made beforehand, and a line break of the code is Right from the line's end onto it), whatever the editor put on a new line is removed (`0`, Shift+Home twice, Backspace), auto-closers after the cursor are removed at each line's end (Shift+End, a space, Backspace), a closing bracket that begins a line is typed behind a `0` that is then taken away (so the editor neither indents nor re-formats the block), and completion lists are closed with Esc; the JetBrains IDEs get their own variant (`Profile::Jet`): no Esc and no Backspace in ZHU's own sequences (Delete on a selection instead), and every key that is not a character goes alone with 20 ms before the next (mod.rs, `type_keys`), without the letting go of a Shift that is not held: IntelliJ works out what such a key does in the background and gives it up when the next key event arrives first, so a burst loses keys there (one line break in ten in measurements, none when paced). Its line break is Right, Enter, Up (the IDE takes its own spaces along to the new line; only the line that will be the code's last is emptied when it is made). A piece gone inside a line (`Place::Inline`: the rest of the cursor's line is not in its place, but something is drawn after the cursor) is put back by taking the rest of that line away and typing the line again (`Session::fill_line`), after which the page is looked at as after an edit, so that lines gone under it are found too. Rows of words are taken from the editor's own text area when another panel has words at the same height (`row_at`); with only a few lines of the code in sight, the distance between rows is taken from lines next to each other, which have the least room for a hole between them (`runs`). A line taken away whole just above an empty line of the code leaves the cursor on that empty line, which has no letters: it is known by the lines of the code right under it (`hole`). The empty line for a missing line is made above the line that follows without pressing Enter right before that line's spaces, which some editors would take away (`lay_above` in `plan.rs`). After the user may have taken away the empty line under the code (a selection deleted with the mouse), it is looked for before one more is made (`Probe`: Right from the end of the code, then the status bar's line and column and End, or a picture, say whether an empty line is under it). Each editor window keeps its own place in the code (`There`), taken up again when the user comes back to it; a new window whose text is read to the letter gets only what it does not hold yet. A UI Automation focus in a helper process (WebView2, as in FlowOra) counts as the program's own while its window is in front; but the text a browser page tells (without its empty lines, and with the cursor's own line empty wherever the cursor is) is not gone by: such a window is seen in its picture. There the letters read before the cursor correct a column measured one off. Whole lines gone above the cursor's line are seen in the picture too (the line stands there from its first column, the lines before an earlier one stand right above, or the page's first line number does) and are typed in again above it (`Session::fill`, plan.rs `arrive` and `leave`); in an editor seen by line and column the picture only has to say that the rest of the code follows the cursor. A hidden ZHU's windows pass the keyboard on when Windows hands it to them only because they are on top (bars.rs, `pass_on`: the window that had it is gone, and it was not a click). Any later clipboard change disarms; injected keys are ignored; programs running as administrator are refused (UIPI would drop the keys). The planner, classifier and state machine are pure and unit-tested. |
| Capture-exclusion "privacy mode" | Native Windows integration | Part of the hide switch: while ZHU is hidden, `bars.rs` sets the display affinity "exclude from capture" on all three windows (Tauri `set_content_protected`), and for the moment of a screenshot ZHU takes itself. Windows 10 2004 or later. See `docs/SECURITY_PRIVACY.md` §4 for the limits. |
| Installer `ZHU-Setup.exe` | Fully supported (built and tested) | Tauri NSIS bundler with a PyInstaller one-folder engine as a resource: 880 MB. The CUDA libraries are compressed once at build time and unpacked by the installer (see INSTALLATION.md §3). NSIS has a ~2 GB data limit, so only the CUDA DLLs proven necessary are bundled (see packaging/zhu-engine.spec). Model weights download once on first run. |
| Code signing | Requires a certificate | A plan is in `docs/INSTALLATION.md`. Builds produced here are unsigned. |

## 3. Process model

```text
┌─────────────────────────────── zhu.exe: one process ───────────────────────────────┐
│  Rust (Tauri 2)                                                                     │
│    Window manager: main · floating icon · opacity                                   │
│    Tray · global shortcuts · autostart · single-instance · window state             │
│    EngineSupervisor (engine.rs): owns the token, starts / restarts / stops          │
│      the engine; embedded.rs loads the Python runtime when the engine first starts  │
│        │ thread "zhu-engine" runs embedded.run(token, data_dir, report)            │
│        ▼                                                                            │
│  Python 3.13, loaded at run time                     WebView2 windows (React)       │
│    FastAPI + WebSocket on 127.0.0.1:<random>  ◄────  REST: Authorization: Bearer    │
│    audio → VAD → STT → question engine        ────►  WS: subprotocol bearer.<tok>   │
│    storage (SQLite) · capture · providers                                           │
└─────────────────────────────────────────────────────────────────────────────────────┘
```

* **One process.** The engine runs inside `zhu.exe`, on a thread of its own. `zhu.exe` is not linked against Python: `embedded.rs` loads the runtime (`zhu-engine\_internal\python313.dll` in an installation; the Python of `engine\.venv` in a development build) the first time the engine starts, and looks up its functions by name. A missing or incomplete runtime is an error the window shows, with Restart; there is no other way of running the engine.
* **The window outlives the engine.** An error in the engine's Python code ends its run, never the app: `zhu_engine/embedded.py` catches everything, `SystemExit` included, and reports it. The supervisor restarts the engine after a failure, up to three times in a row; after that, and while it restarts, the window stays on screen with a notice and a **Restart engine** button. **Restart engine** is also in Settings → App and in the tray menu.
* **What one process cannot contain:** a crash inside a native library (speech recognition, graphics) ends the whole app. If ZHU ended that way within a minute of starting its engine, the next start does not start the engine by itself; the window says so and offers to start it. This keeps a crash at start from repeating every time ZHU opens.
* **Restarting in place.** The interpreter is started once and kept. Each start of the engine is a new run inside it that closes what it opened (database, log files, the server's socket). An engine that does not stop when asked cannot be replaced in the same process; the window then offers **Restart ZHU**.
* `zhu-engine.exe` is still installed: the installer runs it once to unpack the NVIDIA libraries (§3, INSTALLATION.md), and the build smoke-tests it. The app never starts it.

* The engine is the **single source of truth** for session, transcript, question, screenshot, and provider state. The main window subscribes to its WebSocket stream and replays missed events after a reconnect, so it cannot drift from the engine.
* UI-only preferences (theme, window opacity, the questions column's layout, the chat tabs) live in the front-end preference store. They are broadcast between windows with Tauri events.

### Local IPC hardening

* The engine binds only to `127.0.0.1`. The port is chosen by the OS (port 0) and reported to the shell when the server is up (in-process; the stand-alone `python -m zhu_engine` prints `ZHU_ENGINE_READY port=<n>`).
* A 256-bit random token is generated by the Rust supervisor for every start and handed to the engine in-process; it is never written to disk. Every HTTP route requires `Authorization: Bearer`. The WebSocket requires the `bearer.<token>` subprotocol, so the token never appears in URLs or access logs. Comparisons use `hmac.compare_digest`.
* CORS allows only `http://tauri.localhost`, `tauri://localhost`, and the Vite dev origin. A malicious web page cannot read responses, and it cannot authenticate because it does not know the token.
* The `Host` header must be `127.0.0.1:<port>` or `localhost:<port>`, which blocks DNS rebinding.
* The engine ends with ZHU: it runs inside its process. On quit the supervisor first stops it in order (listening stops, the database closes), bounded at a few seconds.

## 4. Repository layout

```text
ZHU/
├── apps/desktop/                  Tauri 2 + React desktop application
│   ├── src/                       React front end (one bundle, two window roots: main, floating icon)
│   │   ├── app/                   window roots, routing (the chats and Settings), state stores, providers
│   │   ├── components/            primitives · layout · transcription · questions · capture · setup
│   │   ├── features/              webchat (the main screen: questions beside the chat tabs) · chat (Custom chat) · settings · sidepanel
│   │   ├── hooks/ services/ styles/ types/ utils/
│   └── src-tauri/                 Rust shell (windows, tray, hotkeys, the in-process engine, web chat tabs + page helper)
├── engine/                        Python processing engine
│   ├── zhu_engine/
│   │   ├── api/                   FastAPI app, auth, WebSocket hub, routes
│   │   ├── audio/                 device enumeration, WASAPI capture, preprocessing, resampling
│   │   ├── vad/                   Silero VAD (onnxruntime) + streaming segmenter
│   │   ├── stt/                   faster-whisper and Parakeet (ONNX Runtime) back ends, model ladder, transcriber
│   │   ├── questions/             the Question Detection Engine (see docs/QUESTION_ENGINE.md)
│   │   ├── capture/               screenshots, thumbnails, clipboard
│   │   ├── providers/             ProviderAdapter + OpenAI/Anthropic/DeepSeek/xAI/Meta + user-defined custom endpoints
│   │   ├── storage/               SQLite database + migrations + repositories
│   │   └── system/                GPU telemetry, paths, logging with redaction, parent watchdog
│   ├── tests/                     pytest suite (unit + integration)
│   ├── evaluation/                labelled question-detection dataset + evaluator
│   └── benchmarks/                STT and question-engine benchmarks
├── packaging/                     PyInstaller spec, build scripts
└── docs/                          documentation deliverables
```

## 5. Data contracts

The canonical definitions are the Pydantic models in `engine/zhu_engine/api/schemas.py` and `engine/zhu_engine/questions/types.py`. They are mirrored in `apps/desktop/src/types/engine.ts`. A summary follows.

### 5.1 WebSocket envelope

```json
{ "seq": 412, "event_type": "question.updated", "session_id": "…", "ts_ms": 1763350000000, "data": { … } }
```

* `seq` increases strictly within one engine process. A client sends `{"type":"hello","last_seq":N}` on connect, and the server replays the buffered events after N from a bounded ring of 2,000 events. Clients drop any event with `seq <= last_seen`, which makes processing idempotent.
* `engine_instance` is also sent in `hello.ack`. When it changes (the engine restarted), clients refetch their REST state.

| event_type | data |
|---|---|
| `transcript.partial` / `transcript.final` | `TranscriptSegment` |
| `question.created` / `updated` / `completed` / `revised` / `discarded` / `error` | `Question` |
| `listening.status` | `ListeningStatus` |
| `audio.level` | `{source, rms_db}` (throttled to 10 Hz) |
| `gpu.stats` | `GpuStats` (every 2 s while listening) |
| `screenshot.created` / `screenshot.deleted` | `Screenshot` / `{id}` |
| `session.created` / `session.updated` / `session.deleted` | `Session` |
| `provider.started` / `provider.delta` / `provider.completed` / `provider.error` | `{request_id, interaction_id, provider_id, text?, error?}` |
| `model.download` | `{model, state, message}` |

### 5.2 REST surface

All routes are under `http://127.0.0.1:<port>/api`.

| Method & path | Purpose |
|---|---|
| `GET /health` | liveness + version |
| `GET /system/gpu` · `GET /system/diagnostics` | GPU telemetry, versions, model status |
| `GET/PUT /settings` | engine settings (validated by Pydantic) |
| `GET /audio/devices` | WASAPI input + loopback devices |
| `GET/POST /sessions` · `GET/PATCH/DELETE /sessions/{id}` · `POST /sessions/{id}/end` · `GET /sessions/{id}/export?format=md|json` | session management |
| `GET /sessions/{id}/transcript` · `PATCH /transcript/{id}` | transcript + manual correction (raw text preserved) |
| `POST /listening/{start,pause,resume,stop}` · `GET /listening/status` | explicit recording controls |
| `GET /sessions/{id}/questions` · `POST /questions` · `PATCH /questions/{id}` · `POST /questions/{id}/save` · `POST /questions/merge` · `POST /questions/{id}/split` · `DELETE /questions/{id}` | question management |
| `GET /capture/monitors` · `POST /capture` · `POST /capture/frozen` · `POST /capture/frozen/{id}/crop` | screenshots |
| `GET /screenshots` · `GET /screenshots/{id}/{image,thumbnail}` · `POST /screenshots/{id}/copy` · `DELETE /screenshots/{id}` | gallery |
| `GET /providers` · `PUT /providers/{id}/config` · `DELETE /providers/{id}/credential` · `POST /providers/{id}/test` · `GET /providers/{id}/models` · `POST /providers/{id}/submit` · `POST /requests/{id}/cancel` · `GET /sessions/{id}/interactions` | providers |
| `GET/PUT /vocabulary` | user technical vocabulary |
| `POST /data/purge` | delete all local data |

## 6. Module dependency diagram

```text
                 api ───────────────┐
        ┌─────────┼────────┬────────┼─────────┐
        ▼         ▼        ▼        ▼         ▼
     session   capture  providers storage   system
     service      │        │        ▲         ▲
        │         └────────┴────────┤         │
        ▼                           │         │
  audio → vad → stt ──► questions ──┘         │
        └──────────────────┴──────────────────┘ (gpu telemetry, paths, logging)
```

`questions` has **no** dependency on audio, STT, storage, or the API. It consumes `TranscriptSegment` values and returns `QuestionEvent` values, so it is testable in isolation. `SessionService` (in `zhu_engine/session.py`) is the composition root: it wires audio → VAD → STT → questions → storage → WebSocket hub.

## 7. Threading model (engine)

* asyncio event loop: HTTP, WebSocket, provider streaming (httpx async), question engine ticks.
* One capture thread per audio source (PyAudio callback → bounded `queue.Queue(maxsize=…)`; when the queue is full the *oldest* block is dropped and counted).
* One VAD/segmenter thread per source.
* **One** STT worker thread that owns the single WhisperModel and serializes GPU work. Its job queue is bounded, and a partial-decode job is coalesced (replaced) when a newer partial for the same segment arrives.
* Results are passed back to the loop with `loop.call_soon_threadsafe`.

## 8. Known limitations (honest list)

1. Whisper is not a native streaming model. ZHU gets partial results by re-decoding the growing speech segment at an interval and finalizing at VAD end-of-speech. A partial can therefore change between revisions, and the UI shows it as provisional.
2. Per-process audio capture is not implemented. ZHU captures the default render endpoint loopback, which contains every application's audio.
3. Speaker diarization is not implemented. Speakers are labeled by **audio source** only (microphone / system audio, with user-configurable labels), and `speaker` is `"unknown"`.
4. Snap Layouts flyout: see the feasibility matrix.
5. Builds are unsigned until a code-signing certificate is supplied.
