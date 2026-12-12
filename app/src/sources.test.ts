import { describe, expect, it } from "vitest";

// A webview exibe nomes de arquivo de repositório não confiável (ADR 0005, T3 e T8): o código do
// front nunca monta HTML a partir de texto, nunca fala com a rede, nunca usa o objeto global do Tauri
// (`withGlobalTauri` fica desligado: `src-tauri/tests/config.rs` o confere) e nunca chama um comando
// de plugin (diálogo, disco, shell, opener) pelo nome. O ACL executado (`src-tauri/tests/acl.rs`) é o
// controle real; este teste é a rede por cima. Lê os ARQUIVOS REAIS do front, não uma amostra.
const files = import.meta.glob(["./**/*.ts", "./**/*.tsx", "./**/*.css", "!./**/*.test.*", "!./test-setup.ts"], {
  query: "?raw",
  import: "default",
  eager: true,
}) as Record<string, string>;
import html from "../index.html?raw";

const FORBIDDEN: [string, RegExp][] = [
  ["dangerouslySetInnerHTML", /dangerouslySetInnerHTML/],
  ["innerHTML", /\binnerHTML\b/],
  ["outerHTML", /\bouterHTML\b/],
  ["insertAdjacentHTML", /insertAdjacentHTML/],
  ["createContextualFragment", /createContextualFragment/],
  ["DOMParser", /\bDOMParser\b/],
  ["srcdoc", /\bsrcdoc\b/],
  ["javascript:", /javascript:/],
  ["plugin:", /plugin:(dialog|fs|shell|opener)/],
  ["document.write", /document\s*\.\s*write/],
  ["eval", /\beval\s*\(/],
  ["new Function", /new\s+Function\s*\(/],
  ["fetch", /\bfetch\s*\(/],
  ["XMLHttpRequest", /XMLHttpRequest/],
  ["WebSocket", /\bWebSocket\b/],
  ["window.open", /window\s*\.\s*open\s*\(/],
  ["URL remota", /https?:\/\//],
  ["__TAURI__", /__TAURI__/],
];

export function forbiddenApis(source: string): string[] {
  return FORBIDDEN.filter(([, pattern]) => pattern.test(source)).map(([name]) => name);
}

describe("o código do front não usa API de HTML cru, de rede nem o objeto global do Tauri", () => {
  it("o controle positivo: o mesmo padrão casa num trecho que usa tudo isso", () => {
    expect(
      forbiddenApis(
        "el.innerHTML = x; fetch('https://x'); window.__TAURI__.dialog.open(); eval('1'); <div dangerouslySetInnerHTML={x} />",
      ),
    ).toEqual(["dangerouslySetInnerHTML", "innerHTML", "eval", "fetch", "URL remota", "__TAURI__"]);
    expect(
      forbiddenApis("invoke('plugin:dialog|open'); new DOMParser(); x.srcdoc = y; href='javascript:void(0)'"),
    ).toEqual(["DOMParser", "srcdoc", "javascript:", "plugin:"]);
    expect(forbiddenApis("pre.textContent = reply.text; invoke('import_folder', { limits })")).toEqual([]);
  });

  it("o glob achou os arquivos reais do front (senão o teste abaixo olharia o nada)", () => {
    const names = Object.keys(files);
    // Só os essenciais: arquivo novo do front entra na varredura pelo glob, sem editar esta lista.
    for (const expected of ["./App.tsx", "./api.ts", "./index.css", "./limits.ts", "./main.tsx"]) {
      expect(names).toContain(expected);
    }
    expect(names.filter((name) => /\.test\.|test-setup/.test(name))).toEqual([]);
  });

  it("nenhum arquivo do front (nem o index.html) usa uma API proibida", () => {
    const found = [
      ...Object.entries(files).map(([name, source]) => [name, forbiddenApis(source)] as const),
      ["index.html", forbiddenApis(html)] as const,
    ].filter(([, hits]) => hits.length > 0);
    expect(found).toEqual([]);
  });
});
