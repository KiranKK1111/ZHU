import { Keyboard, X } from "lucide-react";
import { usePrefs } from "@/app/state/prefs";
import { useTyping } from "@/app/state/typing";
import { toast } from "@/app/state/ui";
import { IconButton } from "@/components/primitives/Button";
import { Tip } from "@/components/primitives/Tooltip";
import { shell } from "@/services/shell";
import { errorMessage } from "@/utils/format";
import { acceleratorLabel } from "@/utils/hotkeys";
import { chipLabel, unitPhrase } from "@/utils/typing";

/**
 * Copied code that is ready to type, in the title bar while there is some: how far typing got,
 * and ✕ to cancel it. Nothing when no code is waiting.
 */
export function TypingChip() {
  const status = useTyping((s) => s.status);
  const unit = usePrefs((p) => p.typeUnit);
  const typeKey = usePrefs((p) => acceleratorLabel(p.hotkeys.type_code));
  const cancelKey = usePrefs((p) => acceleratorLabel(p.hotkeys.cancel_typing));
  if (status.state === "idle") return null;
  const tip =
    status.state === "lost"
      ? `ZHU cannot tell where the code goes on, so it types nothing. Put the cursor at the end of the typed code, or delete all of it, and type on. ${typeKey} goes on at the cursor, Esc gives you the keyboard back.`
      : status.state === "paused"
      ? `Paused. Press ${typeKey} in your editor to go on.`
      : status.state === "typing"
        ? `Type anything in ${status.target ?? "your editor"}: ${unitPhrase(unit)}. Every key types the code, arrows and Delete too. Delete what you like and type on: ZHU finds its place again. Esc twice pauses.`
        : `Click in Notepad or a code editor and type anything: ${unitPhrase(unit)}. In a browser or another app, press ${typeKey} there first.`;
  return (
    <div role="status" className="flex h-7 max-w-[260px] items-center gap-1 rounded-full bg-accent-soft pl-2.5 pr-0.5 text-caption font-medium text-accent">
      <Tip label={tip}>
        <span className="flex min-w-0 items-center gap-1.5">
          <Keyboard className="h-3.5 w-3.5 shrink-0" aria-hidden />
          <span className="truncate">{chipLabel(status)}</span>
        </span>
      </Tip>
      <IconButton
        label="Cancel typing the copied code"
        shortcut={cancelKey}
        size="sm"
        variant="subtle"
        className="!h-6 !w-6 rounded-full"
        onClick={() => void shell.typingCancel().catch((err) => toast.error("Could not cancel", errorMessage(err)))}
      >
        <X className="h-3.5 w-3.5" />
      </IconButton>
    </div>
  );
}
