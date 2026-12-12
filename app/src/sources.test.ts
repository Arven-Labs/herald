import { describe, expect, it } from "vitest";

// A webview exibe nomes de arquivo de repositório não confiável (ADR 0005, T3 e T8): o código do
// front nunca monta HTML a partir de texto, nunca fala com a rede e nunca usa o objeto global do
// Tauri (`withGlobalTauri` foi removido). O teste lê os ARQUIVOS REAIS do front, não uma amostra.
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
  });

  it("o glob achou os arquivos reais do front (senão o teste abaixo olharia o nada)", () => {
    const names = Object.keys(files).sort();
    expect(names).toEqual(["./App.tsx", "./api.ts", "./index.css", "./limits.ts", "./main.tsx"]);
  });

  it("nenhum arquivo do front (nem o index.html) usa uma API proibida", () => {
    const found = [
      ...Object.entries(files).map(([name, source]) => [name, forbiddenApis(source)] as const),
      ["index.html", forbiddenApis(html)] as const,
    ].filter(([, hits]) => hits.length > 0);
    expect(found).toEqual([]);
  });
});
