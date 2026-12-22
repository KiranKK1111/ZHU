/** Contract with the Rust shell (apps/desktop/src-tauri). */

export type WindowKind = "main" | "bubble";

export interface EngineInfo {
  status: "starting" | "ready" | "failed";
  port: number | null;
  token: string | null;
  error: string | null;
  /** The engine did not stop when asked: only restarting ZHU can start it again. */
  stuck?: boolean;
}

export type HotkeyAction = "toggle_listening" | "capture_screen" | "copy_latest_question" | "type_code" | "cancel_typing";

export const HOTKEY_ACTIONS: HotkeyAction[] = ["toggle_listening", "capture_screen", "copy_latest_question", "type_code", "cancel_typing"];

export const DEFAULT_HOTKEYS: Record<HotkeyAction, string> = {
  toggle_listening: "CommandOrControl+Shift+L",
  capture_screen: "CommandOrControl+Shift+A",
  copy_latest_question: "CommandOrControl+Shift+C",
  type_code: "CommandOrControl+Alt+T",
  cancel_typing: "CommandOrControl+Alt+X",
};

export const HOTKEY_LABELS: Record<HotkeyAction, string> = {
  toggle_listening: "Start, pause or resume listening",
  capture_screen: "Screenshot of the whole screen",
  copy_latest_question: "Copy the latest question",
  type_code: "Type the copied code here (or go on after Esc)",
  cancel_typing: "Cancel typing the copied code",
};

// ------------------------------------------------------------------ typing copied code
/** What ZHU's page copies: a code block (its Copy button), a selection inside one, or text. */
export type CopyKind = "code_block" | "selection" | "text";

/** Copied code waiting to be typed into an editor (src-tauri/src/typeahead). */
export interface TypingStatus {
  /** "armed": ready, nothing typed yet. "lost": nothing is typed until ZHU knows its place in the code again. */
  state: "idle" | "armed" | "typing" | "paused" | "lost";
  /** Steps typed and in all (a step is a character, or a line break with its indentation). */
  typed: number;
  total: number;
  lines: number;
  chars: number;
  language: string | null;
  source: "code_block" | "selection" | "chat_tab" | "shortcut" | null;
  /** The program it types into, once known ("VS Code"). */
  target: string | null;
  enabled: boolean;
}

export type TypingNoticeKind = "armed" | "done" | "cancelled" | "replaced" | "expired" | "elevated" | "click_editor" | "nothing" | "off" | "here" | "lost" | "blind" | "error";

export interface TypingEvent {
  status: TypingStatus;
  notice: { kind: TypingNoticeKind; app: string | null } | null;
}

export type TrayAction = "toggle_listening" | "open_settings";

// ------------------------------------------------------------------ embedded web chat tabs
/** Area of the main window (CSS pixels) that a chat tab's webview covers. */
export interface WebChatBounds {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface WebChatTabSnapshot {
  id: string;
  url: string | null;
  loading: boolean;
}

export interface WebChatImage {
  id: string;
  name: string;
  mime: string;
  /** Base64 image bytes. */
  data: string;
}

/** The resume (and job) for the first message of a new chat; the page helper decides whether this chat needs it. */
export interface WebChatContext {
  /** "file": attached as a text file with a one-line note in the message; "text": in the message itself. */
  mode: "file" | "text";
  /** Add it even to a chat under way (the user pressed "Add resume"). */
  force: boolean;
  marker: string;
  file_name: string;
  text: string;
  note: string;
  question_heading: string;
  /** Path of the tab's own start page: a new chat on sites ZHU has no addresses for. */
  home: string;
}

export interface WebChatDeliverPayload {
  service: string;
  text: string | null;
  images: WebChatImage[];
  force: boolean;
  context?: WebChatContext | null;
}

/** Reported by the page helper. ZHU never presses Send, so "ok" means "the draft is ready". */
export interface WebChatDeliverResult {
  done: boolean;
  ok: boolean;
  /** Set when the delivery did not run: "sign_in" (a sign-in page is showing), "no_message_box", "timeout", "script_error". */
  reason?: string;
  message?: string;
  url?: string;
  /** What happened to the text. */
  text?: "replace" | "append" | "already_there" | "none" | "failed";
  text_method?: string | null;
  /** Number of images handed to the page, how, and whether a preview appeared. */
  images?: number;
  images_method?: "paste" | "file-input" | "drop" | "none" | null;
  images_confirmed?: boolean;
  /**
   * The resume: attached as a file, put in the message as text, already in the draft, not needed
   * (a chat under way, or it is already in this chat), or it could not be added. Absent when none was offered.
   */
  context?: "file" | "text" | "already_there" | "skipped" | "failed" | null;
  context_method?: "paste" | "file-input" | "drop" | "none" | null;
  context_confirmed?: boolean;
}

export interface WebChatEvent {
  id: string;
  kind: "loading" | "loaded" | "title";
  url: string | null;
  title: string | null;
}
