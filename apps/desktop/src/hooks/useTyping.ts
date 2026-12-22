import { useEffect } from "react";
import { usePrefs } from "@/app/state/prefs";
import { useTyping } from "@/app/state/typing";
import { toast, useToasts } from "@/app/state/ui";
import { copyText, inTauri, onShellEvent, shell } from "@/services/shell";
import type { TypingEvent } from "@/types/shell";
import { errorMessage } from "@/utils/format";
import { acceleratorLabel } from "@/utils/hotkeys";
import { codeSelection, noticeText } from "@/utils/typing";

/**
 * Typing copied code, on the main window's side (the shell does the typing, src-tauri/src/typeahead):
 * the settings go to the shell, its state comes back for the chip in the title bar and its notices
 * become toasts; Ctrl+C on code in a code block makes that code ready to type; and the shell is told
 * when this page has the keyboard (without it, with ZHU in front, a chat website in ZHU has it, and
 * code copied there can be typed too).
 */
export function useTypingIntegration() {
  const enabled = usePrefs((p) => p.typeCopiedCode);
  const unit = usePrefs((p) => p.typeUnit);
  const editor = usePrefs((p) => p.typeEditor);

  useEffect(() => {
    if (!inTauri) return;
    void shell.typingConfigure(enabled, unit, editor).catch(() => undefined);
  }, [enabled, unit, editor]);

  useEffect(() => {
    if (!inTauri) return;
    let cancelled = false;
    let off: (() => void) | undefined;
    void shell
      .typingStatus()
      .then((s) => !cancelled && useTyping.getState().set(s))
      .catch(() => undefined);
    void onShellEvent<TypingEvent>("zhu://typing", (event) => {
      useTyping.getState().set(event.status);
      const prefs = usePrefs.getState();
      const text = noticeText(event, prefs.typeUnit, acceleratorLabel(prefs.hotkeys.type_code), acceleratorLabel(prefs.hotkeys.cancel_typing));
      if (text) useToasts.getState().push(text);
    }).then((u) => (cancelled ? u() : (off = u)));

    const onCopy = (e: ClipboardEvent) => {
      if (!usePrefs.getState().typeCopiedCode) return;
      const code = codeSelection(window.getSelection());
      if (!code) return;
      // The shell writes the clipboard, so it knows this copy came from ZHU and is code. The page's
      // own copy carries the same text, so whichever of the two lands last, the clipboard holds it.
      e.clipboardData?.setData("text/plain", code.text);
      e.preventDefault();
      void copyText(code.text, { kind: "selection", language: code.language }).catch((err) => toast.error("Copy failed", errorMessage(err)));
    };
    const focus = () => void shell.typingPageFocus(true).catch(() => undefined);
    const blur = () => void shell.typingPageFocus(false).catch(() => undefined);
    document.addEventListener("copy", onCopy);
    window.addEventListener("focus", focus);
    window.addEventListener("blur", blur);
    void shell.typingPageFocus(document.hasFocus()).catch(() => undefined);
    return () => {
      cancelled = true;
      off?.();
      document.removeEventListener("copy", onCopy);
      window.removeEventListener("focus", focus);
      window.removeEventListener("blur", blur);
    };
  }, []);
}
