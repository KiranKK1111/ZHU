/** Words for typing copied code: what one key types, the notices, and code selected in ZHU's page. */
import type { TypeUnit } from "@/app/state/prefs";
import type { TypingEvent, TypingStatus } from "@/types/shell";

/** "each key types the next character", for the unit chosen in Settings. */
export function unitPhrase(unit: TypeUnit): string {
  switch (unit) {
    case "word":
      return "each key types the next word";
    case "line":
      return "each key types the next line";
    case "all":
      return "the first key types all of it";
    default:
      return "each key types the next character";
  }
}

export function linesLabel(lines: number): string {
  return `${lines} ${lines === 1 ? "line" : "lines"}`;
}

/** What the chip in the title bar says. */
export function chipLabel(status: TypingStatus): string {
  const percent = status.total ? Math.min(100, Math.round((status.typed * 100) / status.total)) : 0;
  if (status.state === "lost") return "Where was it? Nothing typed";
  if (status.state === "paused") return `Paused · ${percent}%`;
  if (status.state === "typing") return `Typing${status.target ? ` into ${status.target}` : ""} · ${percent}%`;
  return `Code ready · ${linesLabel(status.lines)}`;
}

export interface NoticeText {
  kind: "info" | "success" | "error";
  title: string;
  description?: string;
}

/**
 * The toast for a notice from the shell, or null when none is wanted (cancelling by hand says
 * nothing: the chip going away says it). `typeKey` and `cancelKey` are the shortcuts as people read them.
 */
export function noticeText(event: TypingEvent, unit: TypeUnit, typeKey: string, cancelKey: string): NoticeText | null {
  const { notice, status } = event;
  if (!notice) return null;
  const app = notice.app ?? status.target;
  switch (notice.kind) {
    case "armed":
      return {
        kind: "info",
        title: status.source === "chat_tab" ? "Code from the chat is ready to type" : "Code ready to type",
        description: `${linesLabel(status.lines)}. Click in Notepad or a code editor and type anything: ${unitPhrase(unit)}. In a browser or another app, press ${typeKey} there first. Esc twice pauses, ${cancelKey} cancels.`,
      };
    case "here":
      return { kind: "info", title: `Typing goes into ${app ?? "that window"}`, description: `Type anything there: ${unitPhrase(unit)}. Esc twice pauses.` };
    case "done":
      return {
        kind: "success",
        title: "Code typed",
        description: `${app ? `All of it went into ${app}. ` : ""}Keys you are still pressing are ignored until you stop for a moment.`,
      };
    case "replaced":
      return { kind: "info", title: "Code no longer ready to type", description: "Something else was copied." };
    case "expired":
      return { kind: "info", title: "Code no longer ready to type", description: "It was not typed for a while. Copy it again to type it." };
    case "elevated":
      return {
        kind: "error",
        title: `Windows does not let ZHU type into ${app ?? "that program"}`,
        description: "It runs as administrator. Use a program that does not, or start ZHU as administrator too.",
      };
    case "click_editor":
      return { kind: "info", title: "Click where the code should go first", description: `Then press ${typeKey} there.` };
    case "nothing":
      return { kind: "info", title: "Nothing copied in ZHU to type", description: "Copy code in ZHU first, with the Copy button of a code block." };
    case "off":
      return { kind: "info", title: "Typing copied code is off", description: "Switch it on in Settings → Typing code." };
    case "lost":
      return {
        kind: "info",
        title: "ZHU cannot tell where the code goes on",
        description: `So it types nothing. Put the cursor at the end of the typed code, or delete all of it, and type on. Or press ${typeKey} to go on at the cursor.`,
      };
    case "blind":
      return {
        kind: "info",
        title: `ZHU cannot see what was deleted in ${app ?? "this editor"}`,
        description: `So it types nothing. Select everything (Ctrl+A) and delete it to start again, or put the cursor at the end of the typed code as it was and press ${typeKey}.`,
      };
    case "error":
      return { kind: "error", title: "Copied code cannot be typed", description: "ZHU could not watch the keyboard. Restart ZHU and try again." };
    default:
      return null;
  }
}

/**
 * Code selected inside one code block of ZHU's page (the code itself, not the bar above it), with
 * the block's language; null for any other selection, which is copied as text.
 */
export function codeSelection(selection: Selection | null): { text: string; language: string } | null {
  if (!selection || selection.isCollapsed || selection.rangeCount === 0) return null;
  const block = (node: Node | null) => {
    const el = node instanceof Element ? node : (node?.parentElement ?? null);
    return el?.closest(".zhu-md-code pre") ?? null;
  };
  const pre = block(selection.anchorNode);
  if (!pre || pre !== block(selection.focusNode)) return null;
  const text = selection.toString();
  if (!text.trim()) return null;
  return { text, language: pre.closest(".zhu-md-code")?.getAttribute("data-language") ?? "" };
}
