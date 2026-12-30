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

// `projects: null` = o registro não pôde ser lido (não confundir com lista lida e vazia).
// `removed` só é `true` quando a remoção apagou a linha, mesmo que a releitura tenha falhado.
export interface ProjectList {
  projects: ProjectView[] | null;
  notice: string | null;
  removed: boolean;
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

// Espelham `herald-analysis` (perfil, prévia, provedor) e `src-tauri/src/ai.rs`.
export type Basis = "confirmed" | "inferred" | "assumption";

export interface Statement {
  text: string;
  basis: Basis;
}

export interface ProductProfile {
  identity: {
    product_name: Statement;
    short_description: Statement;
    detailed_description: Statement;
    product_category: Statement;
  };
  problem_and_solution: {
    main_problem: Statement;
    proposed_solution: Statement;
    main_use_cases: Statement[];
  };
  features: {
    main_features: Statement[];
    secondary_features: Statement[];
    most_marketable_features: Statement[];
  };
  audience: {
    target_audience: Statement;
    customer_profiles: Statement[];
    user_pain_points: Statement[];
  };
  positioning: {
    differentiators: Statement[];
    evidenced_advantages: Statement[];
    suggested_positioning: Statement;
    marketing_angles: Statement[];
  };
  marketing_recommendations: {
    advertising_approaches: Statement[];
    content_themes: Statement[];
    features_to_promote_first: Statement[];
  };
}

export type ProviderKind = "openai" | "ollama";

export interface ProviderConfig {
  provider: ProviderKind;
  base_url: string;
  model: string;
}

export type KeyStorage = "keyring" | "session" | "none";

/** O provedor salvo, como o Rust o devolve: nunca a chave. */
export interface ProviderView extends ProviderConfig {
  /** `esquema://host[:porta]` que o Rust vai contatar, já interpretado. */
  origin: string;
  has_key: boolean;
  key_storage: KeyStorage;
  keyring_available: boolean;
}

export interface ApiKeyReply {
  storage: KeyStorage;
  notice: string | null;
}

export interface PreviewFile {
  path: string;
  size: number;
}

export interface Preview {
  files: PreviewFile[];
  token: string;
}

export function getProvider(): Promise<ProviderView | null> {
  return invoke<ProviderView | null>("get_provider");
}

export function saveProvider(config: ProviderConfig): Promise<void> {
  return invoke<void>("save_provider", { config });
}

// `expected` é o provedor que a tela mostrou: o Rust recusa se o salvo for outro.
export function setApiKey(key: string, expected: ProviderConfig): Promise<ApiKeyReply> {
  return invoke<ApiKeyReply>("set_api_key", { key, expected });
}

export function clearApiKey(expected: ProviderConfig): Promise<void> {
  return invoke<void>("clear_api_key", { expected });
}

export function previewProfile(id: number, limits: LimitsInput): Promise<Preview> {
  return invoke<Preview>("preview_profile", { id, limits });
}

// O `token` é obrigatório aqui: toda geração desta tela passa pela prévia.
export function generateProfile(
  id: number,
  limits: LimitsInput,
  token: string,
  expected: ProviderConfig,
): Promise<ProductProfile> {
  return invoke<ProductProfile>("generate_profile", { id, limits, token, expected });
}

export type SectionKey = keyof ProductProfile;

// Devolve só a seção pedida e não grava: a proposta aceita vai pelo `saveProfile`.
export function regenerateSection<S extends SectionKey>(
  id: number,
  section: S,
  limits: LimitsInput,
  token: string,
  expected: ProviderConfig,
): Promise<ProductProfile[S]> {
  return invoke<ProductProfile[S]>("regenerate_section", { id, section, limits, token, expected });
}

// Espelham `herald-analysis/src/marketing.rs`.
export type MarketingLanguage = "pt-BR" | "en";

export type MarketingStyle =
  | "technical"
  | "benefit"
  | "problem"
  | "direct_response"
  | "educational"
  | "minimalist";

export interface MarketingPack {
  headlines: string[];
  subheadlines: string[];
  short_descriptions: string[];
  long_descriptions: string[];
  ads: string[];
  captions: string[];
  calls_to_action: string[];
  features: string[];
  slogans: string[];
}

// `provider` e `profile` são o que a tela mostrou: o Rust recusa se o salvo for outro. Não grava.
export function generateMarketing(
  id: number,
  language: MarketingLanguage,
  style: MarketingStyle,
  provider: ProviderConfig,
  profile: ProductProfile,
): Promise<MarketingPack> {
  return invoke<MarketingPack>("generate_marketing", { id, language, style, provider, profile });
}

/** A recusa do Rust (`src-tauri/src/export.rs`): a tela a tira quando os textos ou o perfil mudam. */
export const EXPORT_SECRET =
  "o perfil tem um trecho que parece segredo (chave, token ou senha); nada foi gravado. Desmarque a caixa do perfil para exportar só os textos";

// A pasta é escolhida no seletor que o Rust abre: a tela não manda caminho. `null`: cancelado.
// `profile: null` exporta só os textos.
export function exportMarketing(
  productName: string,
  language: MarketingLanguage,
  style: MarketingStyle,
  pack: MarketingPack,
  profile: ProductProfile | null,
): Promise<string | null> {
  return invoke<string | null>("export_marketing", { productName, language, style, pack, profile });
}

// Espelham `src-tauri/src/capture.rs`. O caminho de saída é escolhido no seletor que o Rust abre:
// a janela não manda caminho. `path`, `text` e `warnings` já vêm escapados do Rust: são textos
// para mostrar, nunca caminhos para usar.
export interface CaptureInput {
  url: string;
  local_app: boolean;
  width: number;
  height: number;
  full_page: boolean;
}

export type CaptureReply =
  | { kind: "cancelled" }
  | { kind: "captured"; path: string; warnings: string[] }
  | { kind: "refused"; text: string; warnings: string[] };

export function capturePage(input: CaptureInput): Promise<CaptureReply> {
  return invoke<CaptureReply>("capture_page", { input });
}

export function loadProfile(id: number): Promise<ProductProfile | null> {
  return invoke<ProductProfile | null>("load_profile", { id });
}

// `expected` é o perfil que a edição leu: o Rust recusa se o salvo for outro.
export function saveProfile(id: number, profile: ProductProfile, expected: ProductProfile): Promise<void> {
  return invoke<void>("save_profile", { id, profile, expected });
}

/** O Rust recusa com texto puro; um erro do próprio front vem como `Error`. */
export function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}
