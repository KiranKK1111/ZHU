# Security and Privacy

## 1. Data stays local by default

| Data | Where | Leaves the machine? |
|---|---|---|
| Audio | Memory only, in bounded queues. Audio is never written to disk | Never |
| Transcripts, questions, notes | `%LOCALAPPDATA%\app.zhu.desktop\data\zhu.db` (SQLite, WAL) | When you send a message to a provider, and, **if you have chat website tabs open**, each detected question goes into those sites' message boxes |
| Screenshots | `%LOCALAPPDATA%\app.zhu.desktop\data\screenshots\` | The images you attach to a message to a provider, and, **if you have chat website tabs open**, each new capture is attached to the drafts there |
| Your resume and the job | Their text, in the database (`settings` table), and the resume file as you uploaded it, in `%LOCALAPPDATA%\app.zhu.desktop\data\resume\` (one file; replaced by the next upload, deleted with the resume). A scan or photo is read with Windows' own text recognition, on this computer. The job's file is not kept, only its text. The file is shown inside ZHU in a frame of its own page (`frame-src 'self' blob:`: only content the page itself made from the file it fetched), or opened in its own program (Word) at your request | Once, right after the upload, the whole text goes to the Custom chat's model (or the first connected one) to be condensed into a short profile, which is kept with it. While switched on, that profile (or the text, until there is one) and the job go to the AI model with every Custom chat message you send, and the whole text into the draft of the first question of each new chat on a chat website (the site sees a draft before you press Send). The switch on the card stops both. Removed with **Remove** (in the resume's preview, in the job) and by **Delete everything** |
| API keys | Windows Credential Manager (`ZHU / provider:<id>`) | Only to that provider's API endpoint (for a custom model: the endpoint URL you entered) |
| Chat-site sign-ins (cookies, site data) | `%LOCALAPPDATA%\app.zhu.desktop\webchat` (a separate WebView2 profile) | Used by the chat sites themselves, as in a browser. ZHU does not read them. Cleared by **Sign out of all chat sites** |
| Speech models | `%LOCALAPPDATA%\app.zhu.desktop\data\models\` | One-time download from Hugging Face; no data is uploaded. Parakeet uses a community ONNX export of NVIDIA's model (`istupakov/parakeet-tdt-0.6b-v2-onnx` / `-v3-onnx`, CC-BY-4.0). Files are only ever taken from the publishers the catalog names for a model, whatever a search turns up, and each file must match the SHA-256 Hugging Face lists for it. ONNX files are model graphs and weights that ONNX Runtime interprets; they contain no executable code |
| Logs | `%LOCALAPPDATA%\app.zhu.desktop\data\logs\engine.log` (rotating, 3 × 2 MB) | Never. Secrets are redacted, and transcript text is not logged |

* Transcription and question detection run **locally** (GPU or CPU). Audio is never uploaded.
* There is **no telemetry**. FastAPI's OpenTelemetry layer has no exporter, and `OTEL_SDK_DISABLED`, `FASTAPI_OTEL_AUTO_CONFIGURE=false`, and `HF_HUB_DISABLE_TELEMETRY=1` are set at engine start.
* An AI model you connected receives a question only when you press **Send** in the Custom chat. **Send to chat** on a question card, and automatic delivery while listening, only put the question into the message box. A screenshot goes to a model only when it is attached to a Custom chat message and you press Send.
* **Custom chat** (ZHU's own chat) sends a message, with the earlier turns of that conversation, to the provider of the selected model when you press Send. Conversations are stored in the local database. Two built-in providers (Kilo Gateway, Pollinations) answer without a key; they are contacted only after you press **Start without a key** or connect them, and their free models may log prompts. See CHAT.md.
* **Chat website tabs change this for the sites you open.** With a chat website open in a tab, ZHU places detected questions in the site's message box and attaches captured screenshots to the draft. A site can read its message box before you press Send, and most sites upload an attachment when it is added. Both deliveries can be switched off, and nothing is delivered when no chat tab is open. ZHU never presses Send and never signs in. See WEB_CHATS.md.

## 2. Recording controls and consent

* Audio capture starts only when you press **Start listening** in the title bar (or use the tray menu or the hotkey you configured). It stops when you pause, stop, or quit; the engine runs inside ZHU's process, so it cannot outlive it.
* While listening, the recording state is shown in text, not only by color: "● Live" or "Paused", with the time, in the title bar (also while Settings is open), next to Pause and Stop. When nothing is recorded the title bar offers **Start listening** instead. The tray tooltip says "Recording", "Recording paused" or "Not recording". The status is also announced through `aria-live`.
* You are responsible for obtaining the consent that applicable law and meeting rules require before you transcribe other participants. ZHU is intended for mock interviews, preparation, and meetings where transcription or assistance is permitted.

## 3. Local IPC hardening

The engine is an HTTP/WebSocket server bound to **127.0.0.1 only**.

| Threat | Mitigation |
|---|---|
| Another local process or user calls the API | A 256-bit random bearer token is generated for every start of the engine by the Rust shell and handed to the engine inside the process. It is never written to disk. Comparisons use `hmac.compare_digest` |
| A web page in a browser calls the API (CSRF) | The token is required, and CORS allows only `http://tauri.localhost`, `tauri://localhost`, and the Vite dev origin |
| DNS rebinding | Requests whose `Host` header is not `127.0.0.1:<port>`/`localhost:<port>` get 403. WebSocket upgrades check `Host` and `Origin` |
| Token leakage through URLs or logs | The WebSocket token travels in the `Sec-WebSocket-Protocol` header (`bearer.<token>`), never in a query string. Uvicorn access logs are disabled, and log records pass through a redacting filter |
| Orphaned engine keeps recording | The engine runs inside ZHU's own process, so it cannot outlive it. On quit it is stopped in order first (listening stops, the database closes) |
| Malicious input | All request bodies are validated by Pydantic with length limits. Screenshot and model paths are resolved server-side from IDs, never from client-supplied paths |

The webview's Tauri capability set is minimal: window controls, events, opening URLs, and autostart. Copying goes through ZHU's own clipboard command, which writes text only. There is **no file-system or shell access** from the UI. The content security policy limits connections to `ipc:` and `127.0.0.1`.

### Embedded chat websites

Chat website tabs show third-party websites inside the main window. They are isolated from ZHU:

| Threat | Mitigation |
|---|---|
| A chat page calls ZHU's commands (for example `engine_info`, which returns the engine token) | Tauri rejects IPC from non-local origins unless a capability names the origin; none does. The capability lists ZHU's webviews by label, so `chat-*` webviews never match. Verified in the running app: every command tried from a chat page was rejected |
| A chat page loads ZHU's own UI (which has IPC access) inside the tab | Chat tabs may navigate only to `https:` pages outside `*.localhost` |
| A chat page opens windows | A sign-in window (one the page gives a size or position, or an https sign-in page) opens as WebView2's own pop-up in the chat profile, without IPC. Any other https link meant for a new tab opens in the default browser, at most one a second. Every other scheme, ZHU's own UI, and blank windows without a size are refused |
| A chat page reads ZHU's data or the other profile | Separate WebView2 user-data folder; ordinary browser origin isolation; the local engine requires the token and rejects foreign origins |
| ZHU types a question into a credential field | Sign-in pages are detected (path, host, password field) and never written to; single-line inputs are used only through a site-specific hint |
| Script injection through question text or image data | Passed as JSON string literals; image data must match the base64 alphabet |
| A debugging port left open | Only debug builds honour `ZHU_WEBCHAT_DEBUG_PORT` |

## 4. Screen-capture exclusion ("privacy mode")

ZHU can leave its own windows out of screen captures with the documented Windows capture-exclusion API (`SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)`). Windows keeps drawing the windows on your display and omits them from what a screenshot, a recording or a screen share receives. It is used in two cases:

* **While ZHU is hidden** (the eye button, next section): for as long as the switch is on.
* **While ZHU takes a screenshot itself** (the capture button in the screenshots panel, or Ctrl+Shift+A): for about a fifth of a second, so the picture shows what you are working on and not ZHU. A timer ends it after 4 seconds in any case. The capture is silent: no notice appears, and the screenshot shows up in the panel on the right. If ZHU is not hidden, anyone watching a screen share could see it blink out for that moment.

Otherwise ZHU's windows appear in captures like those of any other app.

Limits of capture exclusion:

* It needs Windows 10 version 2004 or later. Older versions show a black rectangle in the capture where the window is.
* It covers what Windows composes for a capture. It does nothing about a camera or a second person looking at the screen, and remote-control tools that read the display in other ways are not guaranteed to honor it.
* It covers ZHU's two windows (main with its chat tabs, floating icon). Windows that belong to the system and are opened from ZHU, such as the tray menu and the file dialog for uploading a resume, are not covered. Neither is a chat site's sign-in window ("Continue with Google"), which appears in the taskbar and in captures while it is open.
* The tray icon is removed while ZHU is hidden, and comes back when it is shown again.

ZHU uses no process hiding, and it does not try to evade security tools: ZHU stays in Task Manager (one process, `zhu.exe`, which runs the engine inside it). The floating icon uses `skipTaskbar`, the standard behavior for a floating palette, and it remains an ordinary top-level window of the visible ZHU process.

### Hide from the taskbar, Alt+Tab and screen capture

The eye button in the title bar, and the same entry in the tray menu, hide ZHU and put it back. ZHU remembers it: if it was hidden when it closed, it opens hidden again. The shell keeps that, with the opacity of each mode, in `start-state.json` in ZHU's folder under `%LOCALAPPDATA%` (nothing else is in it), and makes the window a hidden one before it is first shown, so a starting ZHU never appears in the taskbar, the tray or a capture. While it is on:

* **ZHU is not in the taskbar, Alt+Tab or Task View.** Its two windows (main, floating icon) carry the Windows "tool window" style, which is the documented way to leave a window out of those lists.
* **ZHU is not in screen captures**, as described above. The windows stay on your own screen where they are.
* **ZHU is not in the system tray.** Its tray icon is removed and comes back when ZHU is shown again. A minimized ZHU comes back through the floating icon, or by starting ZHU again (which shows the window that is already running).
* **The main window stays on top of other windows.** With no taskbar button, no Alt+Tab entry and no tray icon, a window behind others would be hard to reach. If another program takes the "always on top" state away, ZHU sets it again at once. System surfaces that Windows always draws above applications (the Start menu, the lock screen, a permission prompt) still cover it, and so does another always-on-top window that you click afterwards.
* **The pointer freezes over ZHU** (Settings → App → **Freeze the pointer while hidden**, on by default). For that, ZHU installs a Windows low-level mouse hook while it is hidden, and removes it when it is shown again or the setting is switched off. The hook sees mouse movements, buttons and the wheel for the whole desktop, and acts on them only over ZHU's window: there it keeps them from moving the real pointer and from reaching other programs, and hands them to ZHU's own windows. When you leave ZHU it moves the real pointer to where ZHU's arrow is (gliding there in a fraction of a second); a click made during that moment is held back and made again at the arrow, so it reaches what you clicked on. It records nothing, stores nothing, and sees no keystrokes. ZHU's stand-in arrow is drawn from your own Windows pointer scheme (so it looks like your pointer, not like ZHU) and is left out of captures like its other windows.
* **The process is not hidden.** ZHU (`zhu.exe`) stays in Task Manager. The recording state is still shown in the title bar (§2). Hiding ZHU also sets its opacity to 80%; that changes only how ZHU looks on your screen.

The consent rules in §2 apply whether or not ZHU is hidden: other participants cannot see from a shared screen that ZHU is in use, so telling them is up to you.

### Typing copied code

Code copied in ZHU can be typed into an editor by the keys you press there (Settings → Typing code; the user manual explains it). For that:

* **ZHU knows which copies are its own.** Every copy in ZHU's page goes through the shell, which writes the clipboard and notes the number Windows gives that change. Only code copied in ZHU is ever typed: a code block's Copy button, Ctrl+C on code inside a code block, or a copy inside a chat website in ZHU that is clearly code. ZHU does not read the clipboard otherwise: it reads it only to check that armed code is still what the clipboard holds, and, while ZHU is in front with a chat website focused, to see whether what was copied there is code. Anything copied in other programs is never typed and never kept.
* **A keyboard hook, only while code is ready.** ZHU installs a Windows low-level keyboard hook when code becomes ready to type and removes it when typing ends, is cancelled or expires (three minutes unused, or a new copy). The hook sees which keys are pressed; it never records them, never stores them, and keeps none of what you type. In Notepad and known code editors (others only after the "Type the copied code" shortcut) it keeps the keys you press from reaching the program and types the next piece of the code instead, and for a moment after the code is complete it keeps the keys you are still pressing; shortcuts with Ctrl, Alt or the Windows key, Shift and the lock and media keys, and every key in other windows pass untouched. Keys typed by programs are ignored. The armed code is held in memory only. To know its place, ZHU looks at the editor it is typing into, and only that one, only while copied code is being typed: the text around the cursor, or in VS Code the line and column in its status bar. It keeps the text that stood there when typing began, in memory, until typing ends; none of it is stored or sent.
* **The mouse, only whether a button was pressed in the editor.** While the keyboard hook is installed, a mouse hook is too. It looks at one thing: a button going down, and which program window it went down in (a click in the editor may have moved the cursor, so the next key looks first). It does not record where the pointer is or what was clicked, keeps nothing, and holds nothing back from any program.
* **A picture of the editor's window, for editors that show nothing else.** Where an editor gives neither its text nor a line and column, ZHU takes a picture of that editor's window (that window only, never the whole screen, and never another program's) at the moments it has to find its place: when typing begins, and at the next key after a click, a selection or a shortcut that changes the text. Not while you simply type or pause. Windows' own text recognition reads the words in it, on this computer. The picture and the words are used for that moment and dropped; ZHU keeps only a few words that stood around the cursor when typing began, in memory, until typing ends. Nothing of it is written to disk, logged or sent anywhere.
* **Keys typed by ZHU are marked as typed by a program**, as Windows marks all such keys. Windows does not let ZHU type into programs that run as administrator, and ZHU does not try.

## 5. Credentials

* Keys are stored with `keyring` (WinVault backend → Windows Credential Manager), encrypted for the user account by DPAPI.
* The API never returns a key. The UI receives only `has_api_key` and a 4-character hint.
* **Remove key** (Settings → AI models → Manage) removes the Credential Manager entry. Removing a model you added also removes its key.
* ZHU never handles the passwords of chat websites: you type them into the provider's own page, and the session cookie stays in the chat profile.

## 6. Retention and deletion

* Nothing is deleted automatically. (The engine supports a retention period, `privacy.retention_days`; the app no longer has a control for it.)
* **Keep the full transcript** (Settings → Your data) can be turned off. Questions are then still detected live, but transcript segments are not written to the database.
* The questions and the transcript can be cleared with their **Clear** buttons, and screenshots and Custom chat conversations deleted where they are listed. Sessions have no screen of their own: **Delete everything** removes them. Deleting a session through the API (`DELETE /api/sessions/{id}`) cascades to its transcript, questions, revisions, relationships, provider interactions, and screenshot files.
* **Settings → Your data → Delete everything** (typed confirmation required) removes every session, transcript, question, screenshot, interaction, and Custom chat conversation, and then runs `VACUUM` on the database. Models, API keys, and chat-site sign-ins are kept. Remove those separately (chat sites: **Sign out of all chat sites**).

## 7. Known limitations

* The SQLite database is not encrypted at rest (SQLCipher is not bundled). It is protected by your Windows account's file permissions, like other per-user application data. Use BitLocker for at-rest encryption.
* Builds produced in this repository are unsigned until a code-signing certificate is configured (see INSTALLATION.md §5). Windows SmartScreen may warn on first run.
