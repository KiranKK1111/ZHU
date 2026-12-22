/**
 * Thin wrapper over the Rust shell commands and events. Every function degrades
 * gracefully outside Tauri (plain-browser development), so the UI never crashes
 * there, though shell-only features are unavailable.
 */
import { invoke } from "@tauri-apps/api/core";
import { emit, listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { CopyKind, EngineInfo, HotkeyAction, TypingStatus, WebChatBounds, WebChatDeliverPayload, WebChatDeliverResult, WebChatTabSnapshot, WindowKind } from "@/types/shell";

export const inTauri: boolean = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export function windowKind(): WindowKind {
  if (inTauri) {
    try {
      const label = getCurrentWindow().label;
      if (label === "bubble" || label === "main") return label;
    } catch {
      /* fall through to query parameter */
    }
  }
  const q = new URLSearchParams(window.location.search).get("window");
  return q === "bubble" ? "bubble" : "main";
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (!inTauri) throw new Error(`"${cmd}" is only available in the ZHU desktop app`);
  return invoke<T>(cmd, args);
}

export const shell = {
  engineInfo: () => call<EngineInfo>("engine_info"),
  restartEngine: () => call<EngineInfo>("restart_engine"),
  /** Start ZHU again (the way out when the engine is stuck). */
  restartApp: () => call<void>("restart_app"),
  showMain: () => call<void>("show_main"),
  /** Take ZHU out of the taskbar, Alt+Tab and screen captures, or put it back (see bars.rs). Off at every start. */
  setHiddenFromBars: (hidden: boolean) => call<void>("set_hidden_from_bars", { hidden }),
  hiddenFromBars: () => call<boolean>("hidden_from_bars"),
  /** The opacity ZHU had while hidden, kept from when it last closed (none before the first time). */
  hiddenOpacity: () => call<number | null>("hidden_opacity"),
  /** How see-through every ZHU window is, 0 to 1 (Windows' own transparency: covers the chat tabs too). */
  setWindowOpacity: (opacity: number) => call<void>("set_window_opacity", { opacity }),
  setTrayState: (recording: boolean, paused: boolean) => call<void>("set_tray_state", { recording, paused }),
  /** Leave ZHU's own windows out of a capture that is about to be taken (see lib.rs). */
  captureShield: (on: boolean) => call<void>("capture_shield", { on }),
  setMinimizeBubble: (enabled: boolean) => call<void>("set_minimize_bubble", { enabled }),
  bubbleAlive: () => call<void>("bubble_alive"),
  recordingState: () => call<{ recording: boolean; paused: boolean }>("recording_state"),
  setCloseToTray: (enabled: boolean) => call<void>("set_close_to_tray", { enabled }),
  setFreezePointer: (enabled: boolean) => call<void>("set_freeze_pointer", { enabled }),
  setHotkeys: (map: Record<HotkeyAction, string>) => call<Record<HotkeyAction, string | null>>("set_hotkeys", { map }),
  exportFile: (defaultName: string, contents: string) => call<string | null>("export_file", { defaultName, contents }),
  // Embedded web chat tabs (child webviews of the main window).
  webchatOpen: (id: string, url: string) => call<boolean>("webchat_open", { id, url }),
  webchatShow: (id: string, bounds: WebChatBounds) => call<void>("webchat_show", { id, bounds }),
  webchatHide: () => call<void>("webchat_hide"),
  webchatClose: (id: string) => call<void>("webchat_close", { id }),
  webchatTabs: () => call<WebChatTabSnapshot[]>("webchat_tabs"),
  webchatClearData: () => call<void>("webchat_clear_data"),
  webchatDeliver: (id: string, payload: WebChatDeliverPayload) => call<WebChatDeliverResult>("webchat_deliver", { id, payload }),
  // Typing copied code into an editor (src-tauri/src/typeahead).
  typingConfigure: (enabled: boolean, unit: string, editor: string) => call<void>("typing_configure", { enabled, unit, editor }),
  typingStatus: () => call<TypingStatus>("typing_status"),
  typingCancel: () => call<void>("typing_cancel"),
  /** ZHU's page has the keyboard, or lost it (with ZHU in front, a chat website in ZHU then has it). */
  typingPageFocus: (focused: boolean) => call<void>("typing_page_focus", { focused }),
};

export async function onShellEvent<T>(name: string, handler: (payload: T) => void): Promise<UnlistenFn> {
  if (!inTauri) return () => undefined;
  return listen<T>(name, (e) => handler(e.payload));
}

export async function broadcast<T>(name: string, payload: T): Promise<void> {
  if (!inTauri) return;
  try {
    await emit(name, payload);
  } catch {
    /* another window may be closing; not fatal */
  }
}

/**
 * Copy text. In the app every copy goes through the shell, which notes that ZHU wrote the
 * clipboard and what it was: code copied from a code block becomes ready to type into an editor
 * (see src-tauri/src/typeahead); any other copy is text. Resolves true when code is ready to type.
 */
export async function copyText(text: string, opts: { kind?: CopyKind; language?: string | null } = {}): Promise<boolean> {
  if (inTauri) return invoke<boolean>("clipboard_copy", { text, kind: opts.kind ?? "text", language: opts.language || null });
  await navigator.clipboard.writeText(text);
  return false;
}

export async function openExternal(url: string): Promise<void> {
  if (!/^https?:\/\//i.test(url)) throw new Error("Only http(s) links can be opened");
  if (inTauri) {
    const { openUrl } = await import("@tauri-apps/plugin-opener");
    await openUrl(url);
    return;
  }
  window.open(url, "_blank", "noopener,noreferrer");
}

export const autostart = {
  async isEnabled(): Promise<boolean | null> {
    if (!inTauri) return null;
    const m = await import("@tauri-apps/plugin-autostart");
    return m.isEnabled();
  },
  async set(enabled: boolean): Promise<void> {
    const m = await import("@tauri-apps/plugin-autostart");
    if (enabled) await m.enable();
    else await m.disable();
  },
};

/** Download text through the native save dialog, or a browser download outside Tauri. */
export async function saveTextFile(defaultName: string, contents: string): Promise<string | null> {
  if (inTauri) return shell.exportFile(defaultName, contents);
  const blob = new Blob([contents], { type: "text/plain;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = defaultName;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
  return defaultName;
}
