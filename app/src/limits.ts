/** O que a janela manda ao Rust: só inteiros seguros maiores que zero, e só os campos preenchidos. */
export type LimitsInput = Record<string, number>;

/** O que um campo da tela entrega: o nome, o texto digitado e se o navegador recusou o texto. */
export interface FieldValue {
  name: string;
  value: string;
  badInput: boolean;
}

// Os 12 campos de `LimitsInput` em `src-tauri/src/lib.rs`. O teste `config.rs` lê esta lista e a
// struct (pelo erro do serde) e exige o mesmo CONJUNTO nos dois sentidos; a ordem aqui é a da tela e
// decide qual campo o erro cita primeiro. Só nomes entre aspas aqui dentro.
export const FIELDS = [
  "max_file_bytes",
  "max_total_bytes",
  "max_permitted_files",
  "max_entries",
  "max_depth",
  "max_component_bytes",
  "max_path_bytes",
  "max_pruned_entries",
  "max_gitignore_bytes",
  "max_gitignore_total_bytes",
  "max_gitignore_globs",
  "max_gitignore_work",
] as const;

/**
 * Só inteiros seguros e maiores que zero seguem para o Rust. Qualquer outro valor (1.5, -5, 1e21)
 * pararia na leitura do JSON pelo Tauri; por leitura do serde (não medido, P-12 item 12) o erro dele
 * viria em inglês e repetiria o valor. Aqui o texto é nosso e nunca repete o que foi digitado.
 */
export function parseLimits(fields: readonly FieldValue[]): LimitsInput {
  const chosen: LimitsInput = {};
  for (const { name, value, badInput } of [...fields].reverse()) {
    // Texto que o campo numérico não aceita também chega como "" e valeria o padrão sem aviso.
    if (badInput) {
      throw new Error(`teto inválido (${name}): digite só um número inteiro`);
    }
    if (value === "") continue;
    const n = Number(value);
    if (!Number.isSafeInteger(n) || n < 1) {
      throw new Error(`teto inválido (${name}): precisa ser um inteiro maior que zero`);
    }
    chosen[name] = n;
  }
  return chosen;
}
