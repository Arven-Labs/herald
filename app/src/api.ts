import { invoke } from "@tauri-apps/api/core";
import type { LimitsInput } from "./limits";

// Espelha `Kind` e `ImportReply` de `src-tauri/src/lib.rs`.
export type ReplyKind =
  | "listing"
  | "cancelled"
  | "busy"
  | "invalid_limits"
  | "root_unreadable"
  | "too_large";

export interface ImportReply {
  kind: ReplyKind;
  text: string;
}

// O único comando que a janela pode chamar. A janela não manda caminho: o seletor abre no Rust.
export function importFolder(limits: LimitsInput): Promise<ImportReply> {
  return invoke<ImportReply>("import_folder", { limits });
}
