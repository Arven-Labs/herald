import { invoke } from "@tauri-apps/api/core";
import type { LimitsInput } from "./limits";

// Espelha `Kind`, `ImportReply`, `ProjectView` e `ProjectList` de `src-tauri/src/lib.rs` e
// `src-tauri/src/projects.rs`.
export type ReplyKind =
  | "listing"
  | "cancelled"
  | "busy"
  | "invalid_limits"
  | "root_unreadable"
  | "too_large"
  | "project_not_found"
  | "unavailable";

// `notice` é um aviso fixo sobre o registro de projetos (teto cheio, registro indisponível): a
// listagem saiu, mas o projeto pode não ter sido gravado.
export interface ImportReply {
  kind: ReplyKind;
  text: string;
  notice: string | null;
}

// Nome e raiz já escapados no Rust: texto para mostrar, nunca caminho para usar.
export interface ProjectView {
  id: number;
  name: string;
  root: string;
}

export interface ProjectList {
  projects: ProjectView[];
  notice: string | null;
}

// A janela não manda caminho: o seletor abre no Rust e os projetos se abrem pelo id.
export function importFolder(limits: LimitsInput): Promise<ImportReply> {
  return invoke<ImportReply>("import_folder", { limits });
}

export function listProjects(): Promise<ProjectList> {
  return invoke<ProjectList>("list_projects");
}

export function openProject(id: number, limits: LimitsInput): Promise<ImportReply> {
  return invoke<ImportReply>("open_project", { id, limits });
}

export function removeProject(id: number): Promise<ProjectList> {
  return invoke<ProjectList>("remove_project", { id });
}
