// Seções, campos e origens do perfil, e as opções dos textos, como a tela os mostra. O teste
// `config.rs` lê os objetos abaixo, linha a linha, e exige o mesmo conjunto que o Rust serializa: uma chave por linha, com este
// recuo, e o objeto fecha em `};`.
import type {
  Basis,
  MarketingLanguage,
  MarketingPack,
  MarketingStyle,
  ProductProfile,
  Statement,
} from "./api";

type FieldLabels = { [S in keyof ProductProfile]: Record<keyof ProductProfile[S], string> };

export const BASIS_LABELS: Record<Basis, string> = {
  confirmed: "confirmado",
  inferred: "inferido",
  assumption: "suposição",
};

export const SECTION_LABELS: Record<keyof ProductProfile, string> = {
  identity: "Identidade",
  problem_and_solution: "Problema e solução",
  features: "Funcionalidades",
  audience: "Público",
  positioning: "Posicionamento",
  marketing_recommendations: "Recomendações de marketing",
};

export const FIELD_LABELS: FieldLabels = {
  identity: {
    product_name: "Nome do produto",
    short_description: "Descrição curta",
    detailed_description: "Descrição detalhada",
    product_category: "Categoria",
  },
  problem_and_solution: {
    main_problem: "Problema principal",
    proposed_solution: "Solução proposta",
    main_use_cases: "Casos de uso",
  },
  features: {
    main_features: "Principais",
    secondary_features: "Secundárias",
    most_marketable_features: "Com mais apelo comercial",
  },
  audience: {
    target_audience: "Público-alvo",
    customer_profiles: "Perfis de cliente",
    user_pain_points: "Dores do usuário",
  },
  positioning: {
    differentiators: "Diferenciais",
    evidenced_advantages: "Vantagens com evidência",
    suggested_positioning: "Posicionamento sugerido",
    marketing_angles: "Ângulos de marketing",
  },
  marketing_recommendations: {
    advertising_approaches: "Formas de divulgação",
    content_themes: "Temas de conteúdo",
    features_to_promote_first: "Funcionalidades a divulgar primeiro",
  },
};

export const LANGUAGE_LABELS: Record<MarketingLanguage, string> = {
  "pt-BR": "Português (Brasil)",
  en: "English",
};

export const STYLE_LABELS: Record<MarketingStyle, string> = {
  technical: "Técnico",
  benefit: "Benefício",
  problem: "Problema",
  direct_response: "Resposta direta",
  educational: "Educativo",
  minimalist: "Minimalista",
};

export const PACK_LABELS: Record<keyof MarketingPack, string> = {
  headlines: "Títulos",
  subheadlines: "Subtítulos",
  short_descriptions: "Descrições curtas",
  long_descriptions: "Descrições longas",
  ads: "Anúncios",
  captions: "Legendas",
  calls_to_action: "Chamadas para ação",
  features: "Funcionalidades",
  slogans: "Slogans",
};

/** Igualdade pelo conteúdo: a ordem das chaves muda entre uma releitura e uma seção regenerada. */
export function sameContent(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (typeof a !== "object" || typeof b !== "object" || a === null || b === null) return false;
  const left = a as Record<string, unknown>;
  const right = b as Record<string, unknown>;
  const keys = Object.keys(left);
  return keys.length === Object.keys(right).length && keys.every((key) => sameContent(left[key], right[key]));
}

// O `str::trim()` do Rust usa Unicode White_Space: inclui U+0085 e não inclui U+FEFF, ao
// contrário do `trim()` do JS. Espelhar o Rust evita mandar campo que ele recusaria.
const RUST_WHITESPACE = /^\p{White_Space}*$/u;

/** O mesmo texto que o Rust devolve para a primeira afirmação inválida, na ordem do perfil. */
export function profileInvalidText(profile: ProductProfile): string | null {
  for (const section of Object.keys(FIELD_LABELS) as (keyof ProductProfile)[]) {
    const fields = profile[section] as Record<string, Statement | Statement[]>;
    const labels = FIELD_LABELS[section] as Record<string, string>;
    for (const field of Object.keys(labels)) {
      const at = `${section}.${field}`;
      const value = fields[field]!;
      if (Array.isArray(value)) {
        for (const [index, statement] of value.entries()) {
          if (RUST_WHITESPACE.test(statement.text)) {
            return `perfil inválido (${at}[${index}]): texto vazio`;
          }
          if (statement.text.includes("\0")) {
            return `perfil inválido (${at}[${index}]): contém caractere inválido`;
          }
        }
      } else {
        if (RUST_WHITESPACE.test(value.text)) return `perfil inválido (${at}): texto vazio`;
        if (value.text.includes("\0")) return `perfil inválido (${at}): contém caractere inválido`;
      }
    }
  }
  return null;
}

export const MAX_PROFILE_BYTES = 1024 * 1024;
const PROFILE_TOO_LARGE = "perfil acima do teto de 1 MiB (1048576 bytes); reduza o texto";

/** Bytes UTF-8 de um texto, sem depender de `TextEncoder` no jsdom dos testes. */
function utf8Length(text: string): number {
  let bytes = 0;
  for (const char of text) {
    const code = char.codePointAt(0)!;
    bytes += code < 0x80 ? 1 : code < 0x800 ? 2 : code < 0x10000 ? 3 : 4;
  }
  return bytes;
}

/** O mesmo teto do Rust (`profile_from_value` / `profile_to_bytes`) sobre o JSON compacto. */
export function profileTooLargeText(profile: ProductProfile): string | null {
  return utf8Length("") + JSON.stringify(profile).length > MAX_PROFILE_BYTES ? PROFILE_TOO_LARGE : null;
}
