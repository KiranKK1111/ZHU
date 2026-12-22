/** Copied code waiting to be typed into an editor, as the shell reports it (src-tauri/src/typeahead). */
import { create } from "zustand";
import type { TypingStatus } from "@/types/shell";

export const IDLE_TYPING: TypingStatus = {
  state: "idle",
  typed: 0,
  total: 0,
  lines: 0,
  chars: 0,
  language: null,
  source: null,
  target: null,
  enabled: true,
};

interface TypingStore {
  status: TypingStatus;
  set: (status: TypingStatus) => void;
}

export const useTyping = create<TypingStore>((set) => ({
  status: IDLE_TYPING,
  set: (status) => set({ status }),
}));
