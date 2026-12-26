// Medição descartável (NÃO MESCLAR): edita e salva o perfil na janela real do herald.
// Variáveis: DEMO (projeto de exemplo, caminho canônico), SHOTS (capturas), XDG_DATA_HOME.
import { spawn, execFileSync } from "node:child_process";
import { createServer } from "node:http";
import { mkdirSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import path from "node:path";

const APP = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../target/debug/herald-app");
const { DEMO, SHOTS, XDG_DATA_HOME } = process.env;
const DB = path.join(XDG_DATA_HOME, "dev.arvenlabs.herald", "projects.db");
const ADDRESS = "http://127.0.0.1:11555/v1";
const CONFLICT = "o perfil salvo mudou desde que você começou a editar: nada foi gravado";
const EMPTY = "preencha ou remova os campos vazios antes de salvar";
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
mkdirSync(SHOTS, { recursive: true });

let failures = 0;
function check(name, ok, seen) {
  console.log(`${ok ? "ok    " : "FALHOU"} ${name}${ok ? "" : ` | visto: ${JSON.stringify(seen)}`}`);
  if (!ok) failures++;
}
const note = (name, value) => console.log(`MEDIDO ${name}: ${JSON.stringify(value)}`);
const sql = (query) => execFileSync("sqlite3", [DB, query]).toString().trim();
const stored = () => JSON.parse(sql("SELECT CAST(data AS TEXT) FROM profiles;"));

{
  const s = (text, basis = "confirmed") => ({ text, basis });
  const profile = {
    identity: { product_name: s("Loja Demo"), short_description: s("Lista de tarefas"), detailed_description: s("Um app de linha de comando", "inferred"), product_category: s("Produtividade", "assumption") },
    problem_and_solution: { main_problem: s("Esquecer tarefas"), proposed_solution: s("Anotar no terminal"), main_use_cases: [s("Anotar"), s("Listar", "inferred")] },
    features: { main_features: [s("Adicionar")], secondary_features: [], most_marketable_features: [s("Sem conta")] },
    audience: { target_audience: s("Devs"), customer_profiles: [s("Autônomo")], user_pain_points: [s("Apps pesados", "assumption")] },
    positioning: { differentiators: [s("Local")], evidenced_advantages: [s("Arquivo de texto")], suggested_positioning: s("Simples"), marketing_angles: [s("Privacidade")] },
    marketing_recommendations: { advertising_approaches: [s("Post técnico")], content_themes: [s("CLI")], features_to_promote_first: [s("Sem conta")] },
  };
  createServer((req, res) => {
    req.resume();
    req.on("end", () => {
      res.setHeader("content-type", "application/json");
      res.end(JSON.stringify({ choices: [{ message: { role: "assistant", content: JSON.stringify(profile) }, finish_reason: "stop" }] }));
    });
  }).listen(11555, "127.0.0.1");
}

const drivers = [];
async function window_(port) {
  const base = `http://127.0.0.1:${port}`;
  const driver = spawn("tauri-driver", ["--port", String(port), "--native-port", String(port + 1)], { stdio: "ignore" });
  drivers.push(driver);
  async function wd(method, url, body) {
    const res = await fetch(`${base}${url}`, {
      method,
      headers: { "content-type": "application/json" },
      body: body === undefined ? undefined : JSON.stringify(body),
      signal: AbortSignal.timeout(90_000),
    });
    const json = await res.json();
    if (!res.ok) throw new Error(`${method} ${url}: ${res.status} ${JSON.stringify(json).slice(0, 300)}`);
    return json.value;
  }
  for (let i = 0; ; i++) {
    try {
      await wd("GET", "/status");
      break;
    } catch (e) {
      if (i > 40) throw e;
      await sleep(500);
    }
  }
  const session = await wd("POST", "/session", { capabilities: { alwaysMatch: { "tauri:options": { application: APP } } } });
  const root = `/session/${session.sessionId}`;
  const js = (script, args = []) => wd("POST", `${root}/execute/sync`, { script, args });
  async function element(xpath, timeout = 15_000) {
    const until = Date.now() + timeout;
    for (;;) {
      try {
        const found = await wd("POST", `${root}/element`, { using: "xpath", value: xpath });
        return Object.values(found)[0];
      } catch (e) {
        if (Date.now() > until) throw new Error(`não achei ${xpath}`);
        await sleep(250);
      }
    }
  }
  const ref = (id) => ({ "element-6066-11e4-a52e-4f735466cecf": id });
  const button = (text) => `//button[normalize-space()='${text}']`;
  const named = (label) => `//button[@aria-label='${label}']`;
  const api = {
    js,
    text: () => js("return document.body.innerText"),
    async waitText(part, timeout = 20_000) {
      const until = Date.now() + timeout;
      for (;;) {
        if ((await api.text()).includes(part)) return true;
        if (Date.now() > until) return false;
        await sleep(300);
      }
    },
    async click(text, xpath = button(text)) {
      const id = await element(xpath);
      const until = Date.now() + 20_000;
      while (!(await wd("GET", `${root}/element/${id}/enabled`))) {
        if (Date.now() > until) throw new Error(`desabilitado: ${text}`);
        await sleep(250);
      }
      await wd("POST", `${root}/element/${id}/click`, {});
    },
    press: (label) => api.click(label, named(label)),
    enabled: async (xpath) => wd("GET", `${root}/element/${await element(xpath)}/enabled`),
    isEnabled: (text) => api.enabled(button(text)),
    isEnabledNamed: (label) => api.enabled(named(label)),
    openPanel: () => api.press("Perfil de demo"),
    async type(label, value) {
      const id = await element(`//label[span[normalize-space()='${label}']]/input`);
      await js("const e = arguments[0]; Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(e, ''); e.dispatchEvent(new Event('input', { bubbles: true }));", [ref(id)]);
      await wd("POST", `${root}/element/${id}/value`, { text: value });
    },
    value: async (label) => js("return arguments[0].value", [ref(await element(`//*[@aria-label='${label}']`))]),
    // Esvazia pelo setter nativo (com o evento que o React ouve) e digita pelo teclado.
    async write(label, value) {
      const id = await element(`//textarea[@aria-label='${label}']`);
      await js("const e = arguments[0]; Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set.call(e, ''); e.dispatchEvent(new Event('input', { bubbles: true }));", [ref(id)]);
      // A quebra de linha vai como a tecla Enter do WebDriver: "\n" no texto é descartado.
      if (value !== "") await wd("POST", `${root}/element/${id}/value`, { text: value.replaceAll("\n", "\uE007") });
      const typed = await js("return arguments[0].value", [ref(id)]);
      if (typed !== value) throw new Error(`o campo ${label} ficou com ${JSON.stringify(typed)}`);
    },
    choose: (label, value) => api.click(value, `//select[@aria-label='${label}']/option[@value='${value}']`),
    async shot(name) {
      const height = await js("return document.documentElement.scrollHeight");
      await wd("POST", `${root}/window/rect`, { width: 1000, height: Math.min(Math.max(height + 80, 700), 5000) });
      await js("window.scrollTo(0, 0)");
      await sleep(500);
      writeFileSync(path.join(SHOTS, `${name}.png`), Buffer.from(await wd("GET", `${root}/screenshot`), "base64"));
    },
    // A barra com "Salvar" é fixa no topo: mede se continua à vista no fim do formulário.
    async barAfterScroll() {
      await wd("POST", `${root}/window/rect`, { width: 1000, height: 700 });
      await sleep(500);
      await js("window.scrollTo(0, document.documentElement.scrollHeight)");
      await sleep(500);
      const id = await element(button("Salvar"));
      const top = await js("return [arguments[0].getBoundingClientRect().top, window.innerHeight, window.scrollY]", [ref(id)]);
      writeFileSync(path.join(SHOTS, "barra-no-fim.png"), Buffer.from(await wd("GET", `${root}/screenshot`), "base64"));
      return top;
    },
    close: async () => {
      await wd("DELETE", root).catch(() => {});
      driver.kill();
      await sleep(1500);
    },
  };
  await element(button("Escolher pasta e varrer"));
  return api;
}

async function step(name, body) {
  console.log(`\n== ${name}`);
  try {
    await body();
  } catch (e) {
    check(`${name} terminou sem exceção`, false, String(e.message ?? e));
  }
}

try {
  // O seletor de pasta é nativo e o WebDriver não o alcança: o app cria o banco e o projeto entra por SQL.
  let a = await window_(4444);
  await a.close();
  sql(`INSERT INTO projects(root) VALUES (CAST('${DEMO}' AS BLOB));`);
  a = await window_(4444);

  await step("gerar o perfil", async () => {
    await a.openPanel();
    await a.click("ollama", "//label[span[normalize-space()='tipo']]/select/option[@value='ollama']");
    await a.type("endereço", ADDRESS);
    await a.type("modelo", "modelo-falso");
    await a.click("Salvar provedor");
    await sleep(1500);
    await a.click("Ver o que será enviado");
    await a.click("Enviar");
    check("perfil apareceu", await a.waitText("Loja Demo"), await a.text());
  });

  await step("editar e salvar", async () => {
    await a.click("Editar");
    check("o campo traz o texto", (await a.value("Nome do produto")) === "Loja Demo", await a.value("Nome do produto"));
    check("o seletor traz o selo", (await a.value("Selo de Categoria")).length > 0, "vazio");
    check("Perfil travado", !(await a.isEnabledNamed("Perfil de demo")), "habilitado");
    check("Remover travado", !(await a.isEnabledNamed("Remover demo")), "habilitado");
    check("prévia travada", !(await a.isEnabled("Ver o que será enviado")), "habilitado");
    await a.write("Nome do produto", "");
    check("campo vazio trava Salvar", !(await a.isEnabled("Salvar")), "habilitado");
    check("campo vazio avisa", await a.waitText(EMPTY), await a.text());
    await a.write("Nome do produto", "Loja editada à mão: ação ✓");
    await a.choose("Selo de Nome do produto", "inferred");
    await a.press("Adicionar em Casos de uso");
    await a.write("Casos de uso 3", "Exportar\nem duas linhas");
    await a.press("Remover Casos de uso 2");
    note("barra fixa [top, altura, rolagem]", await a.barAfterScroll());
    await a.shot("01-editando");
    await a.click("Salvar");
    check("saiu da edição", await a.waitText("Gerar de novo substitui o perfil guardado."), await a.text());
    check("mostra o gravado", await a.waitText("Loja editada à mão: ação ✓"), await a.text());
    check("destravou", await a.isEnabledNamed("Perfil de demo"), "travado");
    const data = stored();
    check("banco: nome", data.identity.product_name.text === "Loja editada à mão: ação ✓", data.identity.product_name);
    check("banco: selo", data.identity.product_name.basis === "inferred", data.identity.product_name);
    const cases = data.problem_and_solution.main_use_cases;
    check("banco: casos de uso", JSON.stringify(cases.map((c) => c.text)) === JSON.stringify(["Anotar", "Exportar\nem duas linhas"]), cases);
    check("banco: item novo é suposição", cases[1]?.basis === "assumption", cases);
    check("banco: 1º envio continua marcado", sql("SELECT first_send FROM profiles;") === "1", sql("SELECT first_send FROM profiles;"));
    await a.shot("02-salvo");
  });

  await step("fechar e reabrir", async () => {
    await a.close();
    a = await window_(4444);
    await a.openPanel();
    check("a edição voltou", await a.waitText("Loja editada à mão: ação ✓"), await a.text());
  });

  await step("duas janelas", async () => {
    await a.click("Editar");
    await a.write("Nome do produto", "da janela A");
    const b = await window_(4454);
    await b.openPanel();
    await b.click("Editar");
    await b.write("Nome do produto", "da janela B");
    await b.click("Salvar");
    check("B salvou", await b.waitText("Gerar de novo substitui o perfil guardado."), await b.text());
    await a.click("Salvar");
    check("A é recusada", await a.waitText(CONFLICT), await a.text());
    check("o rascunho de A continua", (await a.value("Nome do produto")) === "da janela A", await a.value("Nome do produto"));
    check("banco: ficou o de B", stored().identity.product_name.text === "da janela B", stored().identity.product_name);
    await a.shot("03-conflito");
    await a.click("Cancelar");
    check("A passa a ver o de B", await a.waitText("da janela B"), await a.text());
    await a.click("Editar");
    await a.write("Nome do produto", "de A, depois");
    await a.click("Salvar");
    check("A salva sobre o atual", await a.waitText("Gerar de novo substitui o perfil guardado."), await a.text());
    check("banco: ficou o de A", stored().identity.product_name.text === "de A, depois", stored().identity.product_name);
    await a.shot("04-depois");
    await b.close();
  });
  await a.close();
} catch (e) {
  check("roteiro", false, String(e.stack ?? e));
} finally {
  for (const d of drivers) d.kill();
}

console.log(`\n${failures} falha(s)`);
process.exit(failures > 0 ? 1 : 0);
