// Prova a janela REAL do herald (binário com `custom-protocol`, dist embutido, CSP de produção) sob xvfb,
// dirigida pelo `tauri-driver` (WebDriver W3C, HTTP puro: sem dependência npm). Roda no job
// `desktop-window` do `desktop.yml`: `xvfb-run -a node e2e/window.mjs`. Sai com código 1 se QUALQUER
// asserção falhar, e imprime todas as falhas (não para na primeira).
//
// NÃO exerce o seletor de pasta (diálogo nativo do SO, fora do DOM) nem o `import_folder`: isso segue
// só no PC do dono (P-12 (1)). Condição da medição: ubuntu-24.04, WebKitGTK do apt, tauri-driver 2.2.0.
import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";
import path from "node:path";

const PORT = 4444;
const BASE = `http://127.0.0.1:${PORT}`;
const APP = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../target/debug/herald-app",
);

// Roda dentro da janela. Registra as violações de CSP ANTES de provocá-las.
const PROBE = `
const cb = arguments[arguments.length - 1];
const r = { violations: [] };
document.addEventListener("securitypolicyviolation", (e) => {
  r.violations.push(e.violatedDirective + " | " + e.blockedURI);
});
r.title = document.title;
// O WebDriver responde antes de o módulo do React executar: espera o #root ter conteúdo (até 10 s). Se a
// CSP barrasse o script do app, ele ficaria vazio e a asserção falharia depois do limite.
const started = Date.now();
function run() {
  const root = document.querySelector("#root");
  if ((!root || root.innerHTML.length === 0) && Date.now() - started < 10000) {
    setTimeout(run, 100);
    return;
  }
  r.rootLen = root ? root.innerHTML.length : -1;
  r.hasButton = document.querySelector("#root button") !== null;
  r.internals = typeof window.__TAURI_INTERNALS__;
  const s = document.createElement("script");
  s.textContent = "window.__inline = 1";
  document.body.appendChild(s);
  r.inlineRan = window.__inline === 1;
  fetch("http://example.invalid/").then(
    () => { r.fetch = "OK"; },
    (e) => { r.fetch = "ERR " + String(e); },
  );
  try {
    window.__TAURI_INTERNALS__
      .invoke("plugin:dialog|open", { options: {} })
      .then(
        (v) => { r.dialog = "OK " + JSON.stringify(v); },
        (e) => { r.dialog = "ERR " + String(e); },
      );
  } catch (e) {
    r.dialog = "THROW " + String(e);
  }
  // Controle positivo: o comando do app passa da ACL na janela real (a capability vale para a origem
  // real) e para na leitura dos argumentos (\`deny_unknown_fields\` recusa \`path\`), antes de abrir o
  // seletor. Mesmo truque de \`tests/acl.rs\`. Se ele abrisse o diálogo, a promise ficaria pendente.
  try {
    window.__TAURI_INTERNALS__
      .invoke("import_folder", { limits: { path: "/" } })
      .then(
        (v) => { r.importCmd = "OK " + JSON.stringify(v); },
        (e) => { r.importCmd = "ERR " + String(e); },
      );
  } catch (e) {
    r.importCmd = "THROW " + String(e);
  }
  // Fatia 3b: os comandos do registro de projetos. O list_projects roda de verdade contra a pasta de
  // dados do runner (é a única prova da fiação de run: app_data_dir(), o estado gerenciado e o
  // store real). O open_project para na leitura dos tetos (campo desconhecido), sem varrer nada.
  // Sem crase aqui: este texto está dentro de um template literal.
  try {
    window.__TAURI_INTERNALS__.invoke("list_projects").then(
      (v) => { r.listCmd = "OK " + JSON.stringify(v); },
      (e) => { r.listCmd = "ERR " + String(e); },
    );
  } catch (e) {
    r.listCmd = "THROW " + String(e);
  }
  try {
    window.__TAURI_INTERNALS__
      .invoke("open_project", { id: 1, limits: { path: "/" } })
      .then(
        (v) => { r.openCmd = "OK " + JSON.stringify(v); },
        (e) => { r.openCmd = "ERR " + String(e); },
      );
  } catch (e) {
    r.openCmd = "THROW " + String(e);
  }
  setTimeout(() => cb(r), 2000);
}
run();
`;

const failures = [];
function check(name, ok, seen) {
  console.log(`${ok ? "ok  " : "FALHOU"} ${name}`);
  if (!ok) failures.push(`${name} (visto: ${JSON.stringify(seen)})`);
}

async function wd(method, url, body) {
  const res = await fetch(`${BASE}${url}`, {
    method,
    headers: { "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
    signal: AbortSignal.timeout(90_000),
  });
  const json = await res.json();
  if (!res.ok) throw new Error(`${method} ${url}: ${res.status} ${JSON.stringify(json)}`);
  return json.value;
}

async function waitDriver() {
  for (let i = 0; i < 30; i++) {
    try {
      await wd("GET", "/status");
      return;
    } catch {
      await new Promise((r) => setTimeout(r, 500));
    }
  }
  throw new Error("tauri-driver não respondeu em /status");
}

const driver = spawn("tauri-driver", ["--port", String(PORT)], { stdio: "inherit" });
const killer = setTimeout(() => {
  console.error("LIMITE DE 180 s ESTOURADO");
  driver.kill();
  process.exit(1);
}, 180_000);

let sessionId;
try {
  await waitDriver();
  const session = await wd("POST", "/session", {
    capabilities: { alwaysMatch: { "tauri:options": { application: APP } } },
  });
  sessionId = session.sessionId;
  const title = await wd("GET", `/session/${sessionId}/title`);
  const r = await wd("POST", `/session/${sessionId}/execute/async`, { script: PROBE, args: [] });
  console.log("probe:", JSON.stringify(r));

  // MEDIÇÃO DESCARTÁVEL (fatia 6a): copiar por JavaScript funciona na janela real?
  const s = `/session/${sessionId}`;
  await wd("POST", `${s}/execute/sync`, {
    script: `
      window.__copy = {};
      const box = document.createElement("div");
      box.style = "position:fixed;top:0;left:0;z-index:99999;background:white;color:black";
      const field = (id) => { const t = document.createElement("textarea"); t.id = id; box.appendChild(t); return t; };
      const button = (id, fn) => { const b = document.createElement("button"); b.id = id; b.textContent = id; b.addEventListener("click", fn); box.appendChild(b); };
      field("src").value = "NATIVO-ctrl-c";
      field("p0"); field("p1"); field("p2");
      button("api", () => {
        window.__copy.hasClipboard = typeof navigator.clipboard;
        window.__copy.secure = window.isSecureContext;
        try {
          navigator.clipboard.writeText("VIA-writeText").then(
            () => { window.__copy.write = "resolveu"; },
            (e) => { window.__copy.write = "recusou " + String(e); },
          );
        } catch (e) { window.__copy.write = "lançou " + String(e); }
      });
      button("exec", () => {
        const t = document.createElement("textarea");
        t.value = "VIA-execCommand";
        box.appendChild(t);
        t.select();
        window.__copy.exec = document.execCommand("copy");
        t.remove();
      });
      document.body.appendChild(box);
    `,
    args: [],
  });
  const el = async (css) =>
    Object.values(await wd("POST", `${s}/element`, { using: "css selector", value: css }))[0];
  const click = async (css) => wd("POST", `${s}/element/${await el(css)}/click`, {});
  const keys = async (css, text) => wd("POST", `${s}/element/${await el(css)}/value`, { text });
  const read = (id) =>
    wd("POST", `${s}/execute/sync`, { script: `return document.getElementById("${id}").value;`, args: [] });
  const pause = () => new Promise((done) => setTimeout(done, 1000));
  const CTRL = "\uE009";
  await keys("#src", `${CTRL}a`);
  await keys("#src", `${CTRL}c`);
  await keys("#p0", `${CTRL}v`);
  await pause();
  console.log("medicao controle (ctrl+c / ctrl+v):", JSON.stringify(await read("p0")));
  await click("#api");
  await pause();
  await keys("#p1", `${CTRL}v`);
  await pause();
  console.log("medicao colado depois de writeText:", JSON.stringify(await read("p1")));
  await click("#exec");
  await pause();
  await keys("#p2", `${CTRL}v`);
  await pause();
  console.log("medicao colado depois de execCommand:", JSON.stringify(await read("p2")));
  console.log(
    "medicao estado:",
    JSON.stringify(await wd("POST", `${s}/execute/sync`, { script: "return window.__copy;", args: [] })),
  );

  check("a janela tem o título herald", title === "herald" && r.title === "herald", [title, r.title]);
  check("o React montou sob a CSP (#root com conteúdo e botão)", r.rootLen > 0 && r.hasButton === true, [
    r.rootLen,
    r.hasButton,
  ]);
  check("a ponte do IPC existe na janela", r.internals === "object", r.internals);
  check("script inline não executa", r.inlineRan === false, r.inlineRan);
  check(
    "script inline gera violação de script-src-elem",
    r.violations.includes("script-src-elem | inline"),
    r.violations,
  );
  check("fetch externo é rejeitado", typeof r.fetch === "string" && r.fetch.startsWith("ERR"), r.fetch);
  check(
    "fetch externo gera violação de connect-src (e não só erro de rede)",
    r.violations.includes("connect-src | http://example.invalid/"),
    r.violations,
  );
  check(
    "a ACL recusa dialog.open pela janela",
    typeof r.dialog === "string" && r.dialog.startsWith("ERR dialog.open not allowed"),
    r.dialog,
  );
  check(
    "a ACL deixa passar import_folder pela janela (para nos argumentos, sem abrir o seletor)",
    typeof r.importCmd === "string" &&
      r.importCmd.startsWith("ERR") &&
      !r.importCmd.includes("not allowed") &&
      r.importCmd.includes("unknown field"),
    r.importCmd,
  );
  // `notice === null` é o que prova que o store real abriu no runner: sem ele, `{ projects: [], notice:
  // "..." }` também passaria. A forma é conferida pelo JSON, não por um trecho de texto.
  let listed = null;
  try {
    listed = JSON.parse(String(r.listCmd).slice(3));
  } catch {
    listed = null;
  }
  check(
    "list_projects passa da ACL e o registro real abriu (projects é lista, notice é null)",
    typeof r.listCmd === "string" &&
      r.listCmd.startsWith("OK ") &&
      listed !== null &&
      Array.isArray(listed.projects) &&
      listed.notice === null,
    r.listCmd,
  );
  check(
    "a ACL deixa passar open_project pela janela (para nos tetos, sem varrer nada)",
    typeof r.openCmd === "string" &&
      r.openCmd.startsWith("ERR") &&
      !r.openCmd.includes("not allowed") &&
      r.openCmd.includes("unknown field"),
    r.openCmd,
  );
} catch (e) {
  failures.push(`exceção: ${e.stack ?? e}`);
} finally {
  if (sessionId) await wd("DELETE", `/session/${sessionId}`).catch(() => {});
  driver.kill();
  clearTimeout(killer);
}

if (failures.length > 0) {
  console.error(`\n${failures.length} falha(s):`);
  for (const f of failures) console.error(`- ${f}`);
  process.exit(1);
}
console.log("\ntudo certo");
