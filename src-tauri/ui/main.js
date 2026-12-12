// Tela mínima da fatia 2a (ADR 0006). Só texto: tudo que vem do Rust entra por `textContent`, nunca
// como HTML (ADR 0005, T3 e T8). A janela não manda caminho: o seletor abre no Rust.
const FIELDS = [
  "max_file_bytes", "max_total_bytes", "max_permitted_files", "max_entries",
  "max_depth", "max_component_bytes", "max_path_bytes", "max_pruned_entries",
  "max_gitignore_bytes", "max_gitignore_total_bytes", "max_gitignore_globs", "max_gitignore_work",
];
const form = document.getElementById("limits");
const button = document.getElementById("import");
const result = document.getElementById("result");

for (const name of FIELDS) {
  const label = document.createElement("label");
  const input = document.createElement("input");
  input.type = "number";
  input.min = "1";
  input.step = "1";
  input.name = name;
  label.append(name + " ", input);
  form.append(label, document.createElement("br"));
}

// Só inteiros seguros e maiores que zero seguem para o Rust. Qualquer outro valor (1.5, -5, 1e21)
// pararia na leitura do JSON pelo Tauri, com um texto de erro em inglês que repete o valor.
function limits() {
  const chosen = {};
  for (const input of form.querySelectorAll("input")) {
    // Texto que o campo numérico não aceita também chega como "" e valeria o padrão sem aviso.
    if (input.validity.badInput) {
      throw new Error("teto inválido (" + input.name + "): digite só um número inteiro");
    }
    if (input.value === "") continue;
    const n = Number(input.value);
    if (!Number.isSafeInteger(n) || n < 1) {
      throw new Error("teto inválido (" + input.name + "): precisa ser um inteiro maior que zero");
    }
    chosen[input.name] = n;
  }
  return chosen;
}

button.addEventListener("click", async () => {
  button.disabled = true;
  result.textContent = "aguardando a escolha da pasta...";
  try {
    const reply = await window.__TAURI__.core.invoke("import_folder", { limits: limits() });
    result.textContent = reply.text;
  } catch (error) {
    result.textContent = error instanceof Error ? error.message : String(error);
  } finally {
    button.disabled = false;
  }
});
