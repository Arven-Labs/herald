// Seções, campos e origens do perfil, como a tela os mostra. O teste `config.rs` lê os dois objetos
// abaixo, linha a linha, e exige o mesmo conjunto que o Rust serializa: uma chave por linha, com este
// recuo, e o objeto fecha em `};`.
import type { Basis, ProductProfile, Statement } from "./api";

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

/** Alguma afirmação sem texto? O Rust recusaria o perfil. */
export function hasEmptyText(profile: ProductProfile): boolean {
  return Object.values(profile)
    .flatMap((section) => Object.values(section as Record<string, Statement | Statement[]>).flat())
    .some((statement) => statement.text.trim() === "");
}
