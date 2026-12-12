// ESQUELETO da fatia 2b: compila e falha por asserção. A implementação vem depois dos testes.

/** O que a janela manda ao Rust: só inteiros seguros maiores que zero, e só os campos preenchidos. */
export type LimitsInput = Record<string, number>;

/** O que um campo da tela entrega: o nome, o texto digitado e se o navegador recusou o texto. */
export interface FieldValue {
  name: string;
  value: string;
  badInput: boolean;
}

/** Os 12 campos de `LimitsInput` em `src-tauri/src/lib.rs`, na mesma ordem. */
export const FIELDS: readonly string[] = [];

export function parseLimits(_fields: readonly FieldValue[]): LimitsInput {
  return {};
}
