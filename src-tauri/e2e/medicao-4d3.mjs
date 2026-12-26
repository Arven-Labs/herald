// Medição descartável (NÃO MESCLAR): regenera uma seção do perfil na janela real do herald.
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
const CONFLICT = "o perfil salvo mudou: nada foi gravado";
const EXTRA = "O texto do seu perfil não é enviado.";
const WARNING = "Aceitar troca a seção inteira";
const REPLACES = "Gerar de novo substitui o perfil guardado.";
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

const s = (text, basis = "confirmed") => ({ text, basis });
const profile = {
  identity: { product_name: s("Loja Demo"), short_description: s("Lista de tarefas"), detailed_description: s("Um app de linha de comando", "inferred"), product_category: s("Produtividade", "assumption") },
  problem_and_solution: { main_problem: s("Esquecer tarefas"), proposed_solution: s("Anotar no terminal"), main_use_cases: [s("Anotar"), s("Listar", "inferred")] },
  features: { main_features: [s("Adicionar")], secondary_features: [], most_marketable_features: [s("Sem conta")] },
  audience: { target_audience: s("Devs"), customer_profiles: [s("Autônomo")], user_pain_points: [s("Apps pesados", "assumption")] },
  positioning: { differentiators: [s("Local")], evidenced_advantages: [s("Arquivo de texto")], suggested_positioning: s("Simples"), marketing_angles: [s("Privacidade")] },
  marketing_recommendations: { advertising_approaches: [s("Post técnico")], content_themes: [s("CLI")], features_to_promote_first: [s("Sem conta")] },
};

let regenerations = 0;
createServer((req, res) => {
  let body = "";
  req.setEncoding("utf8");
  req.on("data", (chunk) => (body += chunk));
  req.on("end", () => {
    const system = JSON.parse(body).messages[0].content;
    let content = profile;
    if (system.includes("Este pedido é de uma única seção")) {
      regenerations++;
      const n = regenerations;
      content = system.includes("target_audience")
        ? { target_audience: s(`Público novo ${n}`, "inferred"), customer_profiles: [s("Cliente novo")], user_pain_points: [] }
        : { advertising_approaches: [s(`Divulgação nova ${n}`)], content_themes: [s("Tema novo")], features_to_promote_first: [s("Sem conta")] };
    }
    res.setHeader("content-type", "application/json");
    res.end(JSON.stringify({ choices: [{ message: { role: "assistant", content: JSON.stringify(content) }, finish_reason: "stop" }] }));
  });
}).listen(11555, "127.0.0.1");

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
    // O teto é um input do formulário, fora do React: o valor entra direto.
    limit: (name, value) => js("document.querySelector(`input[name='${arguments[0]}']`).value = arguments[1]", [name, value]),
    // O elemento com o foco: a tag, o começo do texto e se o topo dele está dentro da janela.
    focused: () =>
      js(`const e = document.activeElement; const r = e.getBoundingClientRect();
          return { tag: e.tagName, label: e.getAttribute('aria-label'), text: e.innerText.slice(0, 80),
                   top: Math.round(r.top), height: window.innerHeight, scrollY: Math.round(window.scrollY),
                   visible: r.top >= 0 && r.top < window.innerHeight };`),
    size: () => wd("POST", `${root}/window/rect`, { width: 1000, height: 700 }),
    bottom: () => js("window.scrollTo(0, document.documentElement.scrollHeight)"),
    async shot(name) {
      writeFileSync(path.join(SHOTS, `${name}.png`), Buffer.from(await wd("GET", `${root}/screenshot`), "base64"));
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

// Rola até o fim, pede a seção de baixo (ou a indicada) e mede onde o foco foi parar.
async function ask(a, label) {
  await a.bottom();
  await sleep(300);
  await a.press(`Regenerar ${label}`);
  await sleep(1000);
}

try {
  // O seletor de pasta é nativo e o WebDriver não o alcança: o app cria o banco e o projeto entra por SQL.
  let a = await window_(4444);
  await a.close();
  sql(`INSERT INTO projects(root) VALUES (CAST('${DEMO}' AS BLOB));`);
  a = await window_(4444);
  await a.size();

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

  await step("regenerar e aceitar", async () => {
    await ask(a, "Recomendações de marketing");
    check("linha da seção", await a.waitText(EXTRA), await a.text());
    check("a frase de substituir some", !(await a.text()).includes(REPLACES), await a.text());
    const preview = await a.focused();
    note("foco na prévia", preview);
    check("a prévia recebeu o foco e está à vista", preview.visible && preview.text.includes("Regenerar só a seção"), preview);
    await a.shot("01-previa");
    await a.click("Enviar");
    check("proposta apareceu", await a.waitText(WARNING), await a.text());
    const proposal = await a.focused();
    note("foco na proposta", proposal);
    check("a proposta recebeu o foco e está à vista", proposal.visible && proposal.label === "Proposta de Recomendações de marketing", proposal);
    check("mostra antes e proposta", (await a.text()).includes("Post técnico") && (await a.text()).includes("Divulgação nova 1"), await a.text());
    check("nada gravado antes de aceitar", stored().marketing_recommendations.advertising_approaches[0].text === "Post técnico", stored());
    check("Perfil travado", !(await a.isEnabledNamed("Perfil de demo")), "habilitado");
    check("Remover travado", !(await a.isEnabledNamed("Remover demo")), "habilitado");
    await a.shot("02-proposta");
    await a.click("Aceitar");
    check("saiu da proposta", await a.waitText(REPLACES), await a.text());
    const data = stored();
    check("banco: seção nova", data.marketing_recommendations.advertising_approaches[0].text === "Divulgação nova 1", data.marketing_recommendations);
    check("banco: as outras ficam", JSON.stringify(data.audience) === JSON.stringify(profile.audience) && data.identity.product_name.text === "Loja Demo", data);
    check("destravou", await a.isEnabledNamed("Perfil de demo"), "travado");
  });

  await step("regenerar e cancelar", async () => {
    const before = sql("SELECT CAST(data AS TEXT) FROM profiles;");
    await ask(a, "Público");
    await a.click("Enviar");
    check("proposta de público", await a.waitText("Público novo 2"), await a.text());
    await a.click("Cancelar");
    check("voltou ao perfil", await a.waitText(REPLACES), await a.text());
    check("banco: nada mudou", sql("SELECT CAST(data AS TEXT) FROM profiles;") === before, stored());
  });

  await step("recusa à vista", async () => {
    await a.limit("max_permitted_files", "0");
    await ask(a, "Recomendações de marketing");
    const refusal = await a.focused();
    note("foco na recusa", refusal);
    check("a recusa recebeu o foco e está à vista", refusal.visible && refusal.tag === "P", refusal);
    await a.shot("03-recusa");
    await a.limit("max_permitted_files", "");
  });

  await step("conflito", async () => {
    await ask(a, "Público");
    await a.click("Enviar");
    check("proposta de público", await a.waitText("Público novo 3"), await a.text());
    const other = stored();
    other.identity.product_name.text = "mudado por fora";
    sql(`UPDATE profiles SET data = CAST('${JSON.stringify(other).replaceAll("'", "''")}' AS BLOB);`);
    await a.click("Aceitar");
    check("conflito na tela", await a.waitText(CONFLICT), await a.text());
    check("a proposta continua", await a.waitText("Público novo 3"), await a.text());
    check("banco: ficou o de fora", stored().identity.product_name.text === "mudado por fora", stored());
    await a.shot("04-conflito");
    await a.click("Cancelar");
    check("passa a ver o atual", await a.waitText("mudado por fora"), await a.text());
  });
  note("pedidos de seção atendidos", regenerations);
  check("banco: 1º envio continua marcado", sql("SELECT first_send FROM profiles;") === "1", sql("SELECT first_send FROM profiles;"));
  await a.close();
} catch (e) {
  check("roteiro", false, String(e.stack ?? e));
} finally {
  for (const d of drivers) d.kill();
}

console.log(`\n${failures} falha(s)`);
process.exit(failures > 0 ? 1 : 0);
