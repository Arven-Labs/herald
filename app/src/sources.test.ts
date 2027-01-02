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
  ["srcdoc", /srcdoc/i],
  ["javascript:", /javascript:/i],
  ["plugin:", /plugin:/],
  ["@tauri-apps fora de api/core", /@tauri-apps\/(?!api\/core["'`])/],
  ["__TAURI_INTERNALS__", /__TAURI_INTERNALS__/],
  ["EventSource", /\bEventSource\b/],
  ["URL sem esquema", /(?:["'`(=]|url\(\s*)\s*\/\/[a-z0-9.-]+/i],
  ["document.write", /document\s*\.\s*write/],
  ["eval", /\beval\s*\(/],
  ["new Function", /new\s+Function\s*\(/],
  ["fetch", /\bfetch\s*\(/],
  ["XMLHttpRequest", /XMLHttpRequest/],
  ["WebSocket", /\bWebSocket\b/],
  ["window.open", /window\s*\.\s*open\s*\(/],
  ["sendBeacon", /\bsendBeacon\b/],
  // O `connect-src` da CSP não governa o WebRTC. Sem `\b` para casar também `webkitRTCPeerConnection`.
  ["RTCPeerConnection", /RTCPeerConnection/],
  ["URL remota", /https?:\/\//],
  ["__TAURI__", /__TAURI__/],
  // A tela só escreve na área de transferência.
  ["leitura da área de transferência", /clipboard\s*\??\.\s*read/],
  ["execCommand que não é copiar", /execCommand\s*(\?\.)?\s*\((?!\s*["'`]copy["'`]\s*\))/],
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
    // Um controle por padrão que ainda não tinha: cada um tem de casar numa amostra que o usa.
    const samples: [string, string][] = [
      ["outerHTML", "el.outerHTML = x"],
      ["insertAdjacentHTML", "el.insertAdjacentHTML('beforeend', x)"],
      ["createContextualFragment", "range.createContextualFragment(x)"],
      ["document.write", "document.write(x)"],
      ["new Function", "new Function('return 1')"],
      ["XMLHttpRequest", "new XMLHttpRequest()"],
      ["WebSocket", "new WebSocket(u)"],
      ["window.open", "window.open(u)"],
      ["srcdoc", "<iframe srcDoc={x} />"],
      ["plugin:", "invoke('plugin:http|request')"],
      ["@tauri-apps fora de api/core", "import { open } from '@tauri-apps/plugin-dialog'"],
      ["@tauri-apps fora de api/core", "import { x } from '@tauri-apps/api/webview'"],
      ["__TAURI_INTERNALS__", "window.__TAURI_INTERNALS__.invoke(c)"],
      ["EventSource", "new EventSource(u)"],
      ["URL sem esquema", "const u = '//evil.example/x'"],
      ["URL sem esquema", "background: url(//evil.example/x.png)"],
      ["URL sem esquema", "@import url(//fonts.example/css);"],
      ["URL sem esquema", "<img src=//evil.example/x>"],
      ["URL sem esquema", 'const u = "//EVIL.example"'],
      ["javascript:", "href='JavaScript:alert(1)'"],
      ["leitura da área de transferência", "await navigator.clipboard.readText()"],
      ["leitura da área de transferência", "navigator.clipboard?.read()"],
      ["execCommand que não é copiar", "document.execCommand('paste')"],
      ["execCommand que não é copiar", "document.execCommand(name)"],
      ["execCommand que não é copiar", "document.execCommand?.('paste')"],
      ["sendBeacon", "navigator.sendBeacon(u, body)"],
      ["RTCPeerConnection", "new RTCPeerConnection({ iceServers })"],
      ["RTCPeerConnection", "new webkitRTCPeerConnection()"],
    ];
    expect(forbiddenApis('document.execCommand("copy")')).toEqual([]);
    const missed = samples.filter(([name, sample]) => !forbiddenApis(sample).includes(name));
    expect(missed).toEqual([]);
    expect(forbiddenApis("pre.textContent = reply.text; invoke('import_folder', { limits })")).toEqual([]);
    // O único import do Tauri que o front pode ter.
    expect(forbiddenApis('import { invoke } from "@tauri-apps/api/core";')).toEqual([]);
    // Controles negativos: nome de código entre crases num comentário e caminho com `//` no meio.
    expect(forbiddenApis("// usa `@tauri-apps/api/core` para o invoke")).toEqual([]);
    expect(forbiddenApis("const parts = path.split('//'); const a = b // comentario")).toEqual([]);
  });

  it("o glob achou os arquivos reais do front (senão o teste abaixo olharia o nada)", () => {
    const names = Object.keys(files);
    // Só os essenciais: arquivo novo do front entra na varredura pelo glob, sem editar esta lista.
    for (const expected of ["./App.tsx", "./api.ts", "./index.css", "./limits.ts", "./main.tsx"]) {
      expect(names).toContain(expected);
    }
    expect(names.filter((name) => /\.test\.|test-setup/.test(name))).toEqual([]);
    // O conteúdo, não só o nome: se `?raw` deixasse de devolver texto, o teste abaixo passaria no vazio.
    expect(Object.values(files).filter((source) => typeof source !== "string")).toEqual([]);
    expect(files["./api.ts"]).toContain('"import_folder"');
    expect(files["./limits.ts"]).toContain("max_file_bytes");
    expect(html).toContain('<div id="root">');
  });

  it("nenhum arquivo do front (nem o index.html) usa uma API proibida", () => {
    const found = [
      ...Object.entries(files).map(([name, source]) => [name, forbiddenApis(source)] as const),
      ["index.html", forbiddenApis(html)] as const,
    ].filter(([, hits]) => hits.length > 0);
    expect(found).toEqual([]);
  });
});
