/** Typing copied code: what the page copies and says. The typing itself is the shell's (src-tauri/src/typeahead, tested there). */
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const copied: { text: string; opts: unknown }[] = [];
const cancel = vi.fn(async () => undefined);
vi.mock("@/services/shell", () => ({
  inTauri: true,
  shell: { typingCancel: () => cancel() },
  broadcast: async () => undefined,
  onShellEvent: async () => () => undefined,
  copyText: async (text: string, opts: unknown) => {
    copied.push({ text, opts });
    return true;
  },
  openExternal: async () => undefined,
}));

import { DEFAULT_PREFS, usePrefs } from "@/app/state/prefs";
import { IDLE_TYPING, useTyping } from "@/app/state/typing";
import { TypingChip } from "@/components/layout/TypingChip";
import { TooltipProvider } from "@/components/primitives/Tooltip";
import { Markdown } from "@/features/chat/Markdown";
import type { TypingEvent, TypingStatus } from "@/types/shell";
import { chipLabel, codeSelection, noticeText } from "@/utils/typing";

const ready: TypingStatus = { ...IDLE_TYPING, state: "armed", total: 40, lines: 3, chars: 38, language: "python", source: "code_block" };

beforeEach(() => {
  copied.length = 0;
  cancel.mockClear();
  usePrefs.setState({ ...DEFAULT_PREFS });
  useTyping.setState({ status: IDLE_TYPING });
});
afterEach(cleanup);

describe("a code block's Copy button", () => {
  it("copies the code as code, ready to type; Shift+click copies it as text", () => {
    render(<Markdown text={"Here:\n\n```python\nprint(1)\nprint(2)\n```"} />);
    fireEvent.click(screen.getByRole("button", { name: "Copy code" }));
    expect(copied).toEqual([{ text: "print(1)\nprint(2)", opts: { kind: "code_block", language: "python" } }]);
    fireEvent.click(screen.getByRole("button", { name: "Copy code" }), { shiftKey: true });
    expect(copied[1]).toEqual({ text: "print(1)\nprint(2)", opts: { kind: "text", language: "python" } });
  });
});

describe("a selection in ZHU's page", () => {
  const select = (node: Node, start: number, endNode: Node, end: number) => {
    const sel = window.getSelection()!;
    sel.removeAllRanges();
    const range = document.createRange();
    range.setStart(node, start);
    range.setEnd(endNode, end);
    sel.addRange(range);
    return sel;
  };

  it("is code inside one code block, and text anywhere else", () => {
    const { container } = render(<Markdown text={"Some words.\n\n```js\nlet a = 1;\n```\n\nMore words."} />);
    const code = container.querySelector(".zhu-md-code pre")!;
    const codeText = document.createTreeWalker(code, NodeFilter.SHOW_TEXT).nextNode() as Text | null;
    expect(codeText).not.toBeNull();
    expect(codeSelection(select(codeText!, 0, codeText!, codeText!.length))).toEqual({ text: codeText!.data, language: "js" });
    // From the words before into the code: text.
    const words = container.querySelector("p")!.firstChild!;
    expect(codeSelection(select(words, 0, codeText!, 2))).toBeNull();
    // The bar above the code (its language and Copy button) is not code.
    const bar = container.querySelector(".zhu-md-code-bar span")!.firstChild!;
    expect(codeSelection(select(bar, 0, bar, 2))).toBeNull();
    expect(codeSelection(null)).toBeNull();
  });
});

describe("the chip in the title bar", () => {
  const show = () => render(<TooltipProvider><TypingChip /></TooltipProvider>);

  it("is not there while no code waits", () => {
    show();
    expect(screen.queryByRole("status")).toBeNull();
  });

  it("says how far typing got, and ✕ cancels", () => {
    useTyping.setState({ status: ready });
    show();
    expect(screen.getByRole("status").textContent).toContain("Code ready · 3 lines");
    fireEvent.click(screen.getByRole("button", { name: "Cancel typing the copied code" }));
    expect(cancel).toHaveBeenCalledTimes(1);
  });

  it("labels", () => {
    expect(chipLabel({ ...ready, state: "typing", typed: 10, target: "VS Code" })).toBe("Typing into VS Code · 25%");
    expect(chipLabel({ ...ready, state: "paused", typed: 40 })).toBe("Paused · 100%");
    expect(chipLabel({ ...ready, state: "lost", typed: 10 })).toBe("Where was it? Nothing typed");
    expect(chipLabel({ ...ready, lines: 1 })).toBe("Code ready · 1 line");
  });
});

describe("notices", () => {
  const event = (kind: NonNullable<TypingEvent["notice"]>["kind"], status: TypingStatus = ready, app: string | null = null): TypingEvent => ({ status, notice: { kind, app } });

  it("say what to do, with the shortcuts as set", () => {
    const armed = noticeText(event("armed"), "word", "Ctrl+Alt+T", "Ctrl+Alt+X")!;
    expect(armed.title).toBe("Code ready to type");
    expect(armed.description).toContain("each key types the next word");
    expect(armed.description).toContain("press Ctrl+Alt+T there first");
    expect(noticeText(event("armed", { ...ready, source: "chat_tab" }), "char", "T", "X")!.title).toBe("Code from the chat is ready to type");
    expect(noticeText(event("done", ready, "Notepad"), "char", "T", "X")).toEqual({
      kind: "success",
      title: "Code typed",
      description: "All of it went into Notepad. Keys you are still pressing are ignored until you stop for a moment.",
    });
    expect(noticeText(event("elevated", ready, "Visual Studio"), "char", "T", "X")!.kind).toBe("error");
    expect(noticeText(event("lost"), "char", "Ctrl+Alt+T", "X")!.description).toContain("press Ctrl+Alt+T to go on at the cursor");
    expect(noticeText(event("blind", ready, "PyCharm"), "char", "T", "X")!.title).toBe("ZHU cannot see what was deleted in PyCharm");
    expect(noticeText(event("replaced"), "char", "T", "X")!.description).toBe("Something else was copied.");
  });

  it("say nothing when cancelled by hand, or for a plain update", () => {
    expect(noticeText(event("cancelled"), "char", "T", "X")).toBeNull();
    expect(noticeText({ status: ready, notice: null }, "char", "T", "X")).toBeNull();
  });
});

describe("preferences", () => {
  it("type copied code by default, a character per key, and keep only known choices", async () => {
    expect(DEFAULT_PREFS.typeCopiedCode).toBe(true);
    expect(DEFAULT_PREFS.typeUnit).toBe("char");
    expect(DEFAULT_PREFS.typeEditor).toBe("auto");
    expect(DEFAULT_PREFS.hotkeys.type_code).toBe("CommandOrControl+Alt+T");
    expect(DEFAULT_PREFS.hotkeys.cancel_typing).toBe("CommandOrControl+Alt+X");
    usePrefs.getState().applyRemote({ ...DEFAULT_PREFS, typeUnit: "sentence" as never, typeEditor: "code" });
    expect(usePrefs.getState().typeUnit).toBe("char");
    expect(usePrefs.getState().typeEditor).toBe("code");
  });
});
