// Medição descartável (NÃO MESCLAR): dirige a janela real do herald pela tela do perfil.
// Variáveis: MODEL (modelo do Ollama, ou "falso" para um provedor local de mentira), DEMO (pasta do
// projeto de exemplo, já canônica), SHOTS (pasta das capturas), XDG_DATA_HOME.
import { spawn, execFileSync } from "node:child_process";
import { createServer } from "node:http";
import { mkdirSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import path from "node:path";

const APP = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../target/debug/herald-app");
const { MODEL, DEMO, SHOTS, XDG_DATA_HOME } = process.env;
const FAKE = MODEL === "falso";
const DB = path.join(XDG_DATA_HOME, "dev.arvenlabs.herald", "projects.db");
const ADDRESS = FAKE ? "http://127.0.0.1:11555/v1" : "http://127.0.0.1:11434/v1";
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
mkdirSync(SHOTS, { recursive: true });

let failures = 0;
function check(name, ok, seen) {
  console.log(`${ok ? "ok    " : "FALHOU"} ${name}${ok ? "" : ` | visto: ${JSON.stringify(seen)}`}`);
  if (!ok) failures++;
}
const note = (name, value) => console.log(`MEDIDO ${name}: ${JSON.stringify(value)}`);

// Provedor de mentira: um perfil válido, para exercer a exibição mesmo que o modelo real falhe.
let fakeRequests = 0;
let fakeAuth = null;
if (FAKE) {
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
      fakeRequests++;
      fakeAuth = req.headers.authorization ?? null;
      res.setHeader("content-type", "application/json");
      res.end(JSON.stringify({ choices: [{ message: { role: "assistant", content: JSON.stringify(profile) }, finish_reason: "stop" }] }));
    });
  }).listen(11555, "127.0.0.1");
}
function requestCount() {
  if (FAKE) return fakeRequests;
  const log = execFileSync("sh", ["-c", "docker logs ollama 2>&1 | grep -c '/v1/chat/completions' || true"]).toString();
  return Number(log.trim());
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
  const button = (text) => `//button[normalize-space()='${text}']`;
  const api = {
    js,
    text: () => js("return document.body.innerText"),
    async waitText(part, timeout = 20_000) {
      const until = Date.now() + timeout;
      for (;;) {
        const text = await api.text();
        if (text.includes(part)) return true;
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
    openPanel: () => api.click("Perfil", "//button[@aria-label='Perfil de demo']"),
    async type(label, value) {
      const id = await element(`//label[span[normalize-space()='${label}']]/input`);
      // Esvazia pelo setter nativo (com o evento que o React ouve) e digita pelo teclado.
      const input = { "element-6066-11e4-a52e-4f735466cecf": id };
      await js(
        "const e = arguments[0]; Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(e, ''); e.dispatchEvent(new Event('input', { bubbles: true }));",
        [input],
      );
      await wd("POST", `${root}/element/${id}/value`, { text: value });
      const typed = await js("return arguments[0].value", [input]);
      if (typed !== value) throw new Error(`o campo ${label} ficou com ${JSON.stringify(typed)}`);
    },
    async kind(value) {
      await api.click(value, `//label[span[normalize-space()='tipo']]/select/option[@value='${value}']`);
    },
    async shot(name) {
      await js("window.scrollTo(0, 0)");
      // Aumenta a janela para a captura pegar a tela inteira.
      const height = await js("return document.documentElement.scrollHeight");
      await wd("POST", `${root}/window/rect`, { width: 1000, height: Math.min(Math.max(height + 80, 700), 5000) });
      await sleep(500);
      writeFileSync(path.join(SHOTS, `${name}.png`), Buffer.from(await wd("GET", `${root}/screenshot`), "base64"));
    },
    async saveProvider(model, address = ADDRESS) {
      await api.kind("ollama");
      await api.type("endereço", address);
      await api.type("modelo", model);
      await api.click("Salvar provedor");
      await sleep(1500);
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

const model = FAKE ? "modelo-falso" : MODEL;
let generated = false;

try {
  // O seletor de pasta é nativo e o WebDriver não o alcança: o app cria o banco e o projeto entra por SQL.
  let a = await window_(4444);
  await a.close();
  execFileSync("sqlite3", [DB, `INSERT INTO projects(root) VALUES (CAST('${DEMO}' AS BLOB));`]);
  a = await window_(4444);

  await step("provedor e chave", async () => {
    await a.openPanel();
    check("sem provedor: pede para configurar", await a.waitText("configure e salve o provedor"), await a.text());
    check("sem perfil: a tela diz", await a.waitText("Este projeto ainda não tem perfil."), await a.text());
    await a.saveProvider(model);
    check("chaveiro real: nenhuma chave", await a.waitText("nenhuma chave guardada para este endereço"), await a.text());
    await a.type("chave de API", "sk-teste-de-medicao");
    await a.click("Guardar chave");
    check("chaveiro real: guardou", await a.waitText("chave guardada no chaveiro"), await a.text());
    check("a chave não aparece na tela", !(await a.text()).includes("sk-teste-de-medicao"), "apareceu");
    await a.shot("01-provedor");
    await a.click("Apagar chave");
    check("chaveiro real: apagou", await a.waitText("nenhuma chave guardada para este endereço"), await a.text());
    await a.type("chave de API", "sk-teste-de-medicao");
    await a.click("Guardar chave");
    await a.waitText("chave guardada no chaveiro");
  });

  await step("endereço que parece outro host", async () => {
    await a.saveProvider(model, "https://evil.example\\@api.openai.com/v1");
    await a.click("Ver o que será enviado");
    check("mostra o host real", await a.waitText("Destino real: https://evil.example"), await a.text());
    await a.shot("02-host-real");
    await a.click("Cancelar");
    await a.saveProvider(model);
  });

  await step("prévia e envio", async () => {
    await a.click("Ver o que será enviado");
    check("pergunta com destino e modelo", await a.waitText(`para ${ADDRESS} (modelo ${model})?`), await a.text());
    const text = await a.text();
    check("lista o README e o fonte", text.includes("README.md") && text.includes("src/main.py"), text);
    check("não lista o .env", !text.includes(".env"), text);
    await a.shot("03-previa");
    const before = requestCount();
    const started = Date.now();
    await a.click("Enviar");
    check("mostra enviando...", await a.waitText("enviando...", 5000), await a.text());
    for (;;) {
      await sleep(2000);
      if (!(await a.text()).includes("enviando...")) break;
      if (Date.now() - started > 300_000) break;
    }
    const seconds = Math.round((Date.now() - started) / 1000);
    await sleep(1000);
    const after = await a.text();
    generated = after.includes("Identidade");
    note("segundos até a resposta", seconds);
    note("pedidos ao provedor", requestCount() - before);
    note("perfil apareceu", generated);
    if (!generated) note("fim da tela", after.slice(-900));
    await a.shot("04-resposta");
  });

  await step("fechar e reabrir", async () => {
    await a.close();
    a = await window_(4444);
    await a.openPanel();
    check("o provedor voltou", await a.waitText("chave guardada no chaveiro"), await a.text());
    const wanted = generated ? "Gerar de novo substitui o perfil guardado." : "Este projeto ainda não tem perfil.";
    check(`ao reabrir: ${wanted}`, await a.waitText(wanted), await a.text());
    await a.shot("05-reaberto");
  });

  await step("duas janelas", async () => {
    const b = await window_(4454);
    await b.openPanel();
    await b.waitText("chave guardada no chaveiro");
    // A prévia da janela A, feita antes de B trocar o provedor.
    await a.click("Ver o que será enviado");
    await a.waitText("Destino real:");
    await b.saveProvider("outro-um");
    const before = requestCount();
    await a.click("Enviar");
    check(
      "enviar é recusado",
      await a.waitText("o provedor salvo mudou: nada foi enviado nem guardado; confira o endereço e o modelo"),
      await a.text(),
    );
    check("nada chegou ao provedor", requestCount() === before, requestCount() - before);
    await a.shot("06-envio-recusado");

    await b.saveProvider("outro-dois");
    await a.type("chave de API", "sk-outra");
    await a.click("Guardar chave");
    check("guardar é recusado", await a.waitText("nada foi enviado nem guardado"), await a.text());

    await b.saveProvider("outro-tres");
    await a.click("Apagar chave");
    check("apagar é recusado", await a.waitText("o provedor salvo mudou: nada foi apagado"), await a.text());
    await a.click("Perfil", "//button[@aria-label='Perfil de demo']");
    check("a chave continua guardada", await a.waitText("chave guardada no chaveiro"), await a.text());
    await a.shot("07-apagar-recusado");
    await b.close();
  });
  await a.close();
} catch (e) {
  check("roteiro", false, String(e.stack ?? e));
} finally {
  for (const d of drivers) d.kill();
}

if (FAKE) note("Authorization recebido pelo provedor de mentira", fakeAuth === "Bearer sk-teste-de-medicao" ? "a chave guardada" : fakeAuth);
console.log(`\n${failures} falha(s)`);
process.exit(failures > 0 ? 1 : 0);
