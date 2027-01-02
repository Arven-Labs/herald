import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

// O mock prova a TELA ("se o Rust responder X, a tela mostra Y"), não a ponte.
const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

import { App } from "./App";

const LOJA = { id: 1, name: "loja", root: "/home/ana/loja" };
const SITE = { id: 2, name: "site", root: "/home/ana/site" };
const BOTH = { projects: [LOJA, SITE], notice: null, removed: false };

/** O que a tela manda de volta ao Rust como o provedor que mostrou. */
const CONFIG = { provider: "openai", base_url: "https://api.exemplo/v1", model: "gpt-x" };
const VIEW = {
  ...CONFIG,
  origin: "https://api.exemplo",
  has_key: false,
  key_storage: "none",
  keyring_available: true,
};
const OTHER = {
  ...VIEW,
  base_url: "https://outro.exemplo/v1",
  model: "modelo-b",
  origin: "https://outro.exemplo",
};
const THIRD = {
  ...VIEW,
  base_url: "https://terceiro.exemplo/v1",
  model: "modelo-c",
  origin: "https://terceiro.exemplo",
};

const NO_KEY = "nenhuma chave guardada para este endereço";
const CHANGED = "o provedor salvo mudou: nada foi enviado nem guardado; confira o endereço e o modelo";

/** O `<p>` cujo texto inteiro é `text`: endereço, modelo e host vão em elementos próprios. */
const paragraph = (text: string) => (_: string, element: Element | null) =>
  element?.tagName === "P" && element.textContent === text;

const PREVIEW = {
  files: [
    { path: "README.md", size: 120 },
    { path: "src/main.rs", size: 45 },
  ],
  token: "t1",
};
const SENTENCE = paragraph(
  "Enviar o caminho e o conteúdo destes 2 arquivos para https://api.exemplo/v1 (modelo gpt-x)?",
);

const s = (text: string, basis = "confirmed") => ({ text, basis });

function profileOf(name: string) {
  return {
    identity: {
      product_name: s(name),
      short_description: s("curta", "inferred"),
      detailed_description: s("detalhada", "assumption"),
      product_category: s("categoria"),
    },
    problem_and_solution: {
      main_problem: s("problema"),
      proposed_solution: s("solução"),
      main_use_cases: [s("caso um"), s("caso dois", "inferred")],
    },
    features: {
      main_features: [s("principal")],
      secondary_features: [s("secundária")],
      most_marketable_features: [s("apelo")],
    },
    audience: {
      target_audience: s("alvo"),
      customer_profiles: [s("cliente")],
      user_pain_points: [s("dor")],
    },
    positioning: {
      differentiators: [s("diferencial")],
      evidenced_advantages: [s("vantagem")],
      suggested_positioning: s("sugerido"),
      marketing_angles: [s("ângulo")],
    },
    marketing_recommendations: {
      advertising_approaches: [s("divulgação")],
      content_themes: [s("tema")],
      features_to_promote_first: [s("primeiro")],
    },
  };
}

const MAX_BYTES = 1024 * 1024;
const TOO_LARGE = "perfil acima do teto de 1 MiB (1048576 bytes); reduza o texto";

/** O mesmo perfil com todo texto em ASCII: `JSON.stringify(...).length` vira a contagem em bytes. */
function asciiProfile(name: string) {
  const profile = profileOf(name);
  profile.problem_and_solution.proposed_solution = s("solucao");
  profile.features.secondary_features = [s("secundaria")];
  profile.positioning.marketing_angles = [s("angulo")];
  profile.marketing_recommendations.advertising_approaches = [s("divulgacao")];
  expect(JSON.stringify(profile)).toMatch(/^[\x00-\x7F]*$/);
  return profile;
}

/** Perfil ASCII cujo JSON compacto tem exatamente `bytes` bytes. */
function profileWithJsonBytes(bytes: number) {
  const profile = asciiProfile("Loja da Ana");
  profile.identity.detailed_description.text = "";
  const base = JSON.stringify(profile).length;
  profile.identity.detailed_description.text = "x".repeat(bytes - base);
  expect(JSON.stringify(profile).length).toBe(bytes);
  return profile;
}

type Handler = (args: any) => unknown;

function route(handlers: Record<string, Handler> = {}) {
  const defaults: Record<string, Handler> = {
    list_projects: () => Promise.resolve(BOTH),
    get_provider: () => Promise.resolve(VIEW),
    load_profile: () => Promise.resolve(null),
    preview_profile: () => Promise.resolve(PREVIEW),
  };
  invoke.mockImplementation((cmd: string, args: unknown) => {
    const handler = handlers[cmd] ?? defaults[cmd];
    if (handler) return handler(args);
    return Promise.reject(`comando inesperado: ${cmd}`);
  });
}

function calls(cmd: string): unknown[][] {
  return invoke.mock.calls.filter((call) => call[0] === cmd);
}

function pending() {
  let resolve!: (value: unknown) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

/** Uma resposta por chamada, na ordem; a última se repete. Uma função só é chamada na sua vez. */
function inOrder(...replies: unknown[]): Handler {
  let next = 0;
  return () => {
    const reply = replies[Math.min(next++, replies.length - 1)];
    return typeof reply === "function" ? reply() : reply;
  };
}

/** A rejeição nasce na chamada: criada antes, o Vitest a acusa como não tratada. */
const failing = (error: string) => () => Promise.reject(error);

const button = (name: string | RegExp) => screen.getByRole("button", { name });
const field = (label: string) => screen.getByLabelText(label) as HTMLInputElement;
const panel = (name = "loja") => screen.getByRole("region", { name: `Perfil de ${name}` });

async function openProfile(name = "loja") {
  await userEvent.click(await screen.findByRole("button", { name: `Perfil de ${name}` }));
}

/** Espera o provedor salvo chegar ao formulário. */
async function loaded(address = VIEW.base_url) {
  await waitFor(() => expect(field("endereço").value).toBe(address));
}

async function openPreview() {
  await openProfile();
  await loaded();
  await userEvent.click(button("Ver o que será enviado"));
  await screen.findByText(SENTENCE);
}

async function retype(label: string, value: string) {
  await userEvent.clear(field(label));
  await userEvent.type(field(label), value);
}

beforeEach(() => {
  invoke.mockReset();
  route();
});

const PACK = {
  headlines: ["Título um", "Título dois"],
  subheadlines: [],
  short_descriptions: [],
  long_descriptions: ["Linha um\nLinha dois"],
  ads: ["<img src=x onerror=alert(1)>", "veja em exemplo.test/x"],
  captions: [],
  calls_to_action: [],
  features: [],
  slogans: [],
};
const NOTICE =
  "Textos gerados por IA: confira cada afirmação antes de publicar. O app não os guarda: somem ao fechar, trocar de projeto ou mudar o perfil. Exporte para manter uma cópia.";
const COPY_FAILED = "não foi possível copiar; selecione o texto e copie";
const QUESTION = paragraph("Enviar o perfil deste projeto para https://api.exemplo/v1 (modelo gpt-x)?");
const STORED_CHANGED =
  "o perfil salvo mudou: nada foi enviado; confira o perfil na tela e tente de novo";

describe("os textos de marketing", () => {
  const withProfile = (handlers: Record<string, Handler> = {}) =>
    route({
      load_profile: () => Promise.resolve(profileOf("Loja da Ana")),
      generate_marketing: () => Promise.resolve(PACK),
      ...handlers,
    });

  const generateButton = () => screen.findByRole("button", { name: "Gerar textos" });

  async function ask() {
    render(<App />);
    await openProfile();
    await loaded();
    await userEvent.click(await generateButton());
    await screen.findByText(QUESTION);
  }

  async function generate() {
    await ask();
    await userEvent.click(button("Enviar"));
    await screen.findByText("Título um");
  }

  /** O `writeText` do navegador, trocado depois do `userEvent`, que instala o dele. */
  function clipboard(writeText: (text: string) => Promise<void>) {
    const spy = vi.fn(writeText);
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: spy } });
    return spy;
  }

  it("pergunta com o destino e cancelar não envia nada", async () => {
    withProfile();
    await ask();
    expect(screen.getByText(paragraph("Destino real: https://api.exemplo"))).toBeInTheDocument();
    await userEvent.click(button("Cancelar"));
    expect(screen.queryByText(QUESTION)).not.toBeInTheDocument();
    expect(calls("generate_marketing")).toEqual([]);
  });

  it("confirmar manda o idioma, o estilo, o provedor e o perfil mostrados e exibe os grupos", async () => {
    withProfile();
    render(<App />);
    await openProfile();
    await loaded();
    await generateButton();
    await userEvent.selectOptions(screen.getByLabelText("Idioma"), "English");
    await userEvent.selectOptions(screen.getByLabelText("Estilo"), "Resposta direta");
    await userEvent.click(await generateButton());
    await userEvent.click(button("Enviar"));
    await screen.findByText(NOTICE);
    expect(calls("generate_marketing")).toEqual([
      [
        "generate_marketing",
        {
          id: 1,
          language: "en",
          style: "direct_response",
          provider: CONFIG,
          profile: profileOf("Loja da Ana"),
        },
      ],
    ]);
    expect(screen.getByRole("heading", { name: "Títulos" })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Anúncios" })).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "Slogans" })).not.toBeInTheDocument();
    expect(screen.getAllByRole("button", { name: "Copiar" })).toHaveLength(5);
  });

  it("o texto da IA entra só como texto, com as quebras de linha", async () => {
    withProfile();
    await generate();
    expect(screen.getByText("<img src=x onerror=alert(1)>")).toBeInTheDocument();
    expect(panel().querySelector("img, a")).toBeNull();
    const long = screen.getByText((_, element) => element?.textContent === "Linha um\nLinha dois" && element.tagName === "P");
    expect(long).toHaveClass("whitespace-pre-wrap");
  });

  it("copiar manda exatamente o texto mostrado", async () => {
    withProfile();
    await generate();
    const writeText = clipboard(() => Promise.resolve());
    fireEvent.click(screen.getAllByRole("button", { name: "Copiar" })[2]);
    await screen.findByRole("button", { name: "Copiado" });
    expect(writeText.mock.calls).toEqual([["Linha um\nLinha dois"]]);
    expect(screen.getAllByRole("button", { name: "Copiar" })).toHaveLength(4);
    expect(screen.queryByText(COPY_FAILED)).not.toBeInTheDocument();
  });

  it("copiar que falha pelos dois caminhos diz como resolver", async () => {
    withProfile();
    await generate();
    clipboard(() => Promise.reject(new Error("negado")));
    // O jsdom não tem `execCommand`: a reserva falha também.
    const first = screen.getAllByRole("button", { name: "Copiar" })[0];
    fireEvent.click(first);
    const warning = await screen.findByText(COPY_FAILED);
    // Junto do item clicado, não no fim do painel.
    expect(first.closest("li")).toContainElement(warning);
    expect(screen.queryByRole("button", { name: "Copiado" })).not.toBeInTheDocument();
  });

  it("a recusa aparece, o perfil é relido e o envio seguinte passa", async () => {
    withProfile({
      load_profile: inOrder(
        () => Promise.resolve(profileOf("Loja da Ana")),
        () => Promise.resolve(profileOf("Loja nova")),
      ),
      generate_marketing: inOrder(failing(STORED_CHANGED), () => Promise.resolve(PACK)),
    });
    await ask();
    await userEvent.click(button("Enviar"));
    await screen.findByText(STORED_CHANGED);
    await screen.findByText("Loja nova");
    expect(screen.getByText(STORED_CHANGED)).toBeInTheDocument();
    await userEvent.click(await generateButton());
    await userEvent.click(button("Enviar"));
    await screen.findByText(NOTICE);
    expect((calls("generate_marketing")[1][1] as { profile: unknown }).profile).toEqual(profileOf("Loja nova"));
    expect(screen.queryByText(STORED_CHANGED)).not.toBeInTheDocument();
  });

  it("a pergunta some quando o idioma ou o estilo muda", async () => {
    withProfile();
    await ask();
    await userEvent.selectOptions(screen.getByLabelText("Idioma"), "English");
    expect(screen.queryByText(QUESTION)).not.toBeInTheDocument();
    await userEvent.click(await generateButton());
    await screen.findByText(QUESTION);
    await userEvent.selectOptions(screen.getByLabelText("Estilo"), "Problema");
    expect(screen.queryByText(QUESTION)).not.toBeInTheDocument();
  });

  it("a pergunta some quando o perfil relido é outro", async () => {
    withProfile({
      load_profile: inOrder(
        () => Promise.resolve(profileOf("Loja da Ana")),
        () => Promise.resolve(profileOf("Loja nova")),
      ),
    });
    await ask();
    await openProfile();
    await screen.findByText("Loja nova");
    expect(screen.queryByText(QUESTION)).not.toBeInTheDocument();
  });

  it("a pergunta some quando o provedor salvo passa a ser outro", async () => {
    withProfile({
      get_provider: inOrder(() => Promise.resolve(VIEW), () => Promise.resolve(OTHER)),
      save_provider: () => Promise.resolve(null),
    });
    await ask();
    await userEvent.click(button("Salvar provedor"));
    await loaded(OTHER.base_url);
    expect(screen.queryByRole("button", { name: "Enviar" })).not.toBeInTheDocument();
  });

  it("só fica uma pergunta aberta: a dos arquivos fecha a dos textos e vice-versa", async () => {
    withProfile();
    await ask();
    await userEvent.click(button("Ver o que será enviado"));
    await screen.findByText(SENTENCE);
    expect(screen.queryByText(QUESTION)).not.toBeInTheDocument();
    await userEvent.click(await generateButton());
    await screen.findByText(QUESTION);
    expect(screen.queryByText(SENTENCE)).not.toBeInTheDocument();
    expect(screen.getAllByRole("button", { name: "Enviar" })).toHaveLength(1);
  });

  it("reler o mesmo perfil ou editar e cancelar mantêm os textos", async () => {
    // A releitura traz as chaves noutra ordem, como depois de uma seção regenerada.
    const reordered = () =>
      Object.fromEntries(Object.entries(profileOf("Loja da Ana")).reverse());
    withProfile({
      load_profile: inOrder(
        () => Promise.resolve(profileOf("Loja da Ana")),
        () => Promise.resolve(reordered()),
      ),
    });
    await generate();
    await openProfile();
    await waitFor(() => expect(calls("load_profile")).toHaveLength(2));
    expect(await screen.findByText("Título um")).toBeInTheDocument();
    await userEvent.click(button("Editar"));
    await userEvent.click(button("Cancelar"));
    await waitFor(() => expect(calls("load_profile")).toHaveLength(3));
    expect(await screen.findByText("Título um")).toBeInTheDocument();
  });

  it("os textos somem quando o perfil muda", async () => {
    withProfile({
      load_profile: inOrder(
        () => Promise.resolve(profileOf("Loja da Ana")),
        () => Promise.resolve(profileOf("Loja nova")),
      ),
    });
    await generate();
    expect(screen.getByText("Título um")).toBeInTheDocument();
    await openProfile();
    await screen.findByText("Loja nova");
    expect(screen.queryByText("Título um")).not.toBeInTheDocument();
    expect(screen.queryByText(NOTICE)).not.toBeInTheDocument();
  });

  it("com o envio em voo não dá para enviar de novo, cancelar nem pedir outra vez", async () => {
    const reply = pending();
    withProfile({ generate_marketing: () => reply.promise });
    await ask();
    await userEvent.click(button("Enviar"));
    expect(screen.getByText("enviando...")).toBeInTheDocument();
    expect(button("Enviar")).toBeDisabled();
    expect(button("Cancelar")).toBeDisabled();
    expect(button("Gerar textos")).toBeDisabled();
    await userEvent.click(button("Enviar"));
    expect(calls("generate_marketing")).toHaveLength(1);
    await act(async () => reply.resolve(PACK));
    await screen.findByText(NOTICE);
  });

  it("enquanto relê o perfil não dá para pedir nem enviar", async () => {
    const reread = pending();
    withProfile({
      load_profile: inOrder(() => Promise.resolve(profileOf("Loja da Ana")), () => reread.promise),
    });
    await ask();
    await openProfile();
    await waitFor(() => expect(button("Gerar textos")).toBeDisabled());
    expect(button("Enviar")).toBeDisabled();
    await act(async () => reread.resolve(profileOf("Loja da Ana")));
    await waitFor(() => expect(button("Enviar")).toBeEnabled());
  });

  it("com a prévia dos arquivos em voo não dá para pedir os textos", async () => {
    const preview = pending();
    withProfile({ preview_profile: () => preview.promise });
    render(<App />);
    await openProfile();
    await loaded();
    expect(await generateButton()).toBeEnabled();
    await userEvent.click(button("Ver o que será enviado"));
    expect(button("Gerar textos")).toBeDisabled();
  });

  it("uma releitura que falhou fecha a pergunta, trava o pedido e não a traz de volta", async () => {
    withProfile({
      load_profile: inOrder(
        () => Promise.resolve(profileOf("Loja da Ana")),
        failing("registro indisponível"),
        () => Promise.resolve(profileOf("Loja da Ana")),
      ),
    });
    await ask();
    await openProfile();
    await screen.findByText("registro indisponível");
    expect(screen.queryByText(QUESTION)).not.toBeInTheDocument();
    expect(button("Gerar textos")).toBeDisabled();
    await openProfile();
    await waitFor(() => expect(button("Gerar textos")).toBeEnabled());
    expect(screen.queryByText(QUESTION)).not.toBeInTheDocument();
  });

  it("salvar o mesmo provedor de novo tira a pergunta", async () => {
    withProfile({ save_provider: () => Promise.resolve(null) });
    await ask();
    await userEvent.click(button("Salvar provedor"));
    await waitFor(() => expect(calls("get_provider")).toHaveLength(2));
    expect(screen.queryByText(QUESTION)).not.toBeInTheDocument();
  });

  it("os textos não voltam quando o perfil volta a ser o de antes", async () => {
    withProfile({
      load_profile: inOrder(
        () => Promise.resolve(profileOf("Loja da Ana")),
        () => Promise.resolve(profileOf("Loja nova")),
        () => Promise.resolve(profileOf("Loja da Ana")),
      ),
    });
    await generate();
    await openProfile();
    await screen.findByText("Loja nova");
    await openProfile();
    await screen.findByText("Loja da Ana");
    expect(screen.queryByText("Título um")).not.toBeInTheDocument();
  });

  it("se o navegador recusa a escrita, a reserva copia o mesmo texto", async () => {
    withProfile();
    await generate();
    clipboard(() => Promise.reject(new Error("negado")));
    const copied: string[] = [];
    const exec = vi.fn(() => {
      const area = document.activeElement as HTMLTextAreaElement;
      copied.push(area.value.slice(area.selectionStart, area.selectionEnd));
      return true;
    });
    Object.defineProperty(document, "execCommand", { configurable: true, value: exec });
    try {
      const copy = screen.getAllByRole("button", { name: "Copiar" })[0];
      copy.focus();
      fireEvent.click(copy);
      await screen.findByRole("button", { name: "Copiado" });
      expect(exec).toHaveBeenCalledWith("copy");
      expect(copied).toEqual(["Título um"]);
      expect(document.querySelector("body > textarea")).toBeNull();
      expect(document.activeElement).toBe(copy);
    } finally {
      Reflect.deleteProperty(document, "execCommand");
    }
  });

  it("o provedor salvo trocado por fora tira a pergunta", async () => {
    withProfile({ get_provider: inOrder(() => Promise.resolve(VIEW), () => Promise.resolve(OTHER)) });
    await ask();
    await openProfile();
    await loaded(OTHER.base_url);
    // Pelo botão: a frase da pergunta mudaria junto com o endereço.
    expect(screen.queryByRole("button", { name: "Enviar" })).not.toBeInTheDocument();
  });

  it("sem perfil não há botão", async () => {
    withProfile({ load_profile: () => Promise.resolve(null) });
    render(<App />);
    await openProfile();
    await screen.findByText("Este projeto ainda não tem perfil.");
    expect(screen.queryByRole("button", { name: "Gerar textos" })).not.toBeInTheDocument();
  });

  it("sem provedor o botão fica travado", async () => {
    withProfile({ get_provider: () => Promise.resolve(null) });
    render(<App />);
    await openProfile();
    expect(await generateButton()).toBeDisabled();
  });

  const EXPORTED = "/home/ana/textos/marketing/campaign-001";
  const DONE = paragraph(`Textos exportados para ${EXPORTED}`);
  const exportButton = () => button("Exportar textos");
  const exporting = (handler: Handler = () => Promise.resolve(EXPORTED), more = {}) =>
    withProfile({ export_marketing: handler, ...more });

  async function exportTexts() {
    await generate();
    await userEvent.click(exportButton());
    await screen.findByText(DONE);
  }

  it("o aviso diz que o app não guarda os textos e manda exportar", async () => {
    exporting();
    await generate();
    expect(screen.getByText(NOTICE)).toBeInTheDocument();
  });

  it("exporta com o nome, o idioma e o estilo da geração, não os do seletor de agora", async () => {
    exporting();
    render(<App />);
    await openProfile();
    await loaded();
    await generateButton();
    await userEvent.selectOptions(screen.getByRole("combobox", { name: "Estilo" }), "benefit");
    await userEvent.click(button("Gerar textos"));
    await userEvent.click(await screen.findByRole("button", { name: "Enviar" }));
    await screen.findByText("Título um");
    await userEvent.selectOptions(screen.getByRole("combobox", { name: "Estilo" }), "minimalist");
    await userEvent.selectOptions(screen.getByRole("combobox", { name: "Idioma" }), "en");
    await userEvent.click(exportButton());
    await screen.findByText(DONE);
    expect(calls("export_marketing")).toEqual([
      [
        "export_marketing",
        { productName: "Loja da Ana", language: "pt-BR", style: "benefit", pack: PACK, profile: null },
      ],
    ]);
  });

  const DONE_WITH_PROFILE = paragraph(`Textos e perfil exportados para ${EXPORTED}`);
  const profileBox = () =>
    screen.getByRole("checkbox", { name: "Incluir o perfil do produto (inclui suposições)" });
  const sentProfiles = () =>
    calls("export_marketing").map((call) => (call[1] as { profile: unknown }).profile);

  it("a caixa do perfil vem desmarcada e nada do perfil é enviado", async () => {
    exporting();
    await generate();
    expect(profileBox()).not.toBeChecked();
    await userEvent.click(exportButton());
    await screen.findByText(DONE);
    expect(sentProfiles()).toEqual([null]);
  });

  it("com a caixa marcada envia o perfil da geração e confirma textos e perfil", async () => {
    exporting();
    await generate();
    await userEvent.click(profileBox());
    await userEvent.click(exportButton());
    expect(await screen.findByText(DONE_WITH_PROFILE)).toBeInTheDocument();
    expect(sentProfiles()).toEqual([profileOf("Loja da Ana")]);
  });

  it("marcar depois de exportar não muda a confirmação", async () => {
    exporting();
    await exportTexts();
    await userEvent.click(profileBox());
    expect(screen.getByText(DONE)).toBeInTheDocument();
    expect(screen.queryByText(DONE_WITH_PROFILE)).not.toBeInTheDocument();
  });

  it("desmarcar depois de exportar não muda a confirmação", async () => {
    exporting();
    await generate();
    await userEvent.click(profileBox());
    await userEvent.click(exportButton());
    await screen.findByText(DONE_WITH_PROFILE);
    await userEvent.click(profileBox());
    expect(screen.getByText(DONE_WITH_PROFILE)).toBeInTheDocument();
    expect(screen.queryByText(DONE)).not.toBeInTheDocument();
    expect(profileBox()).not.toBeChecked();
    await userEvent.click(exportButton());
    expect(await screen.findByText(DONE)).toBeInTheDocument();
    expect(sentProfiles()).toEqual([profileOf("Loja da Ana"), null]);
  });

  it("textos novos voltam com a caixa desmarcada, mesmo marcada durante a geração", async () => {
    const generation = pending();
    exporting(undefined, {
      generate_marketing: inOrder(
        () => Promise.resolve(PACK),
        () => generation.promise,
      ),
    });
    await generate();
    await userEvent.click(button("Gerar textos"));
    await userEvent.click(await screen.findByRole("button", { name: "Enviar" }));
    await userEvent.click(profileBox());
    expect(profileBox()).toBeChecked();
    await act(async () => generation.resolve({ ...PACK, headlines: ["Outro título"] }));
    await screen.findByText("Outro título");
    expect(profileBox()).not.toBeChecked();
    await userEvent.click(exportButton());
    await screen.findByText(DONE);
    expect(sentProfiles()).toEqual([null]);
  });

  const SECRET_REFUSAL =
    "o perfil tem um trecho que parece segredo (chave, token ou senha); nada foi gravado. Desmarque a caixa do perfil para exportar só os textos";

  it("a recusa por segredo some quando chegam textos novos", async () => {
    const generation = pending();
    exporting(() => Promise.reject(SECRET_REFUSAL), {
      generate_marketing: inOrder(
        () => Promise.resolve(PACK),
        () => generation.promise,
      ),
    });
    await generate();
    await userEvent.click(button("Gerar textos"));
    await userEvent.click(await screen.findByRole("button", { name: "Enviar" }));
    await userEvent.click(profileBox());
    await userEvent.click(exportButton());
    expect(await screen.findByText(SECRET_REFUSAL)).toBeInTheDocument();
    await act(async () => generation.resolve({ ...PACK, headlines: ["Outro título"] }));
    await screen.findByText("Outro título");
    expect(screen.queryByText(SECRET_REFUSAL)).not.toBeInTheDocument();
  });

  it("a recusa por segredo some quando o perfil é editado e salvo", async () => {
    exporting(() => Promise.reject(SECRET_REFUSAL), { save_profile: () => Promise.resolve(null) });
    await generate();
    await userEvent.click(profileBox());
    await userEvent.click(exportButton());
    expect(await screen.findByText(SECRET_REFUSAL)).toBeInTheDocument();
    await userEvent.click(button("Editar"));
    await retype("Descrição curta", "outra");
    await userEvent.click(button("Salvar"));
    await screen.findByRole("button", { name: "Gerar textos" });
    expect(screen.queryByText("Título um")).not.toBeInTheDocument();
    expect(screen.queryByText(SECRET_REFUSAL)).not.toBeInTheDocument();
  });

  it("desmarcar a caixa tira a recusa por segredo da tela", async () => {
    exporting(() => Promise.reject(SECRET_REFUSAL));
    await generate();
    await userEvent.click(profileBox());
    await userEvent.click(exportButton());
    expect(await screen.findByText(SECRET_REFUSAL)).toBeInTheDocument();
    await userEvent.click(profileBox());
    expect(screen.queryByText(SECRET_REFUSAL)).not.toBeInTheDocument();
    await userEvent.click(profileBox());
    expect(screen.queryByText(SECRET_REFUSAL)).not.toBeInTheDocument();
  });

  it("a recusa que chega depois de desmarcar com o seletor aberto não aparece", async () => {
    const reply = pending();
    exporting(() => reply.promise);
    await generate();
    await userEvent.click(profileBox());
    expect(profileBox()).toBeChecked();
    await userEvent.click(exportButton());
    expect(sentProfiles()).toEqual([profileOf("Loja da Ana")]);
    await userEvent.click(profileBox());
    expect(profileBox()).not.toBeChecked();
    await act(async () => reply.reject(SECRET_REFUSAL));
    await waitFor(() => expect(exportButton()).toBeEnabled());
    expect(screen.queryByText(SECRET_REFUSAL)).not.toBeInTheDocument();
  });

  it("a recusa que chega com a caixa ainda marcada aparece", async () => {
    const reply = pending();
    exporting(() => reply.promise);
    await generate();
    await userEvent.click(profileBox());
    expect(profileBox()).toBeChecked();
    await userEvent.click(exportButton());
    await act(async () => reply.reject(SECRET_REFUSAL));
    expect(await screen.findByText(SECRET_REFUSAL)).toBeInTheDocument();
  });

  it("desmarcar a caixa não tira a falha de gravação", async () => {
    const failure = "não foi possível gravar os textos nessa pasta; escolha outra e tente de novo";
    exporting(() => Promise.reject(failure));
    await generate();
    await userEvent.click(profileBox());
    await userEvent.click(exportButton());
    expect(await screen.findByText(failure)).toBeInTheDocument();
    await userEvent.click(profileBox());
    expect(screen.getByText(failure)).toBeInTheDocument();
  });

  it("a falha mostra o texto do Rust", async () => {
    const failure = "não foi possível gravar os textos nessa pasta; escolha outra e tente de novo";
    exporting(() => Promise.reject(failure));
    await generate();
    await userEvent.click(exportButton());
    expect(await screen.findByText(failure)).toBeInTheDocument();
    expect(exportButton()).toBeEnabled();
  });

  it("cancelar o seletor não mostra nada e tira o aviso da exportação anterior", async () => {
    exporting(inOrder(() => Promise.resolve(EXPORTED), () => Promise.resolve(null)));
    await exportTexts();
    await userEvent.click(exportButton());
    await waitFor(() => expect(exportButton()).toBeEnabled());
    expect(calls("export_marketing")).toHaveLength(2);
    expect(screen.queryByText(/Textos exportados/)).not.toBeInTheDocument();
  });

  const FAILED_FOLDER =
    "não foi possível gravar os textos nessa pasta; escolha outra e tente de novo. A pasta /x/marketing/campaign-001 ficou incompleta e pode ser apagada";

  it("a falha aparece mesmo que os textos tenham mudado com o seletor aberto", async () => {
    const reply = pending();
    exporting(() => reply.promise, {
      load_profile: inOrder(
        () => Promise.resolve(profileOf("Loja da Ana")),
        () => Promise.resolve(profileOf("Loja nova")),
      ),
    });
    await generate();
    await userEvent.click(exportButton());
    await openProfile();
    await screen.findByText("Loja nova");
    expect(screen.queryByText("Título um")).not.toBeInTheDocument();
    await act(async () => reply.reject(FAILED_FOLDER));
    expect(await screen.findByText(FAILED_FOLDER)).toBeInTheDocument();
  });

  it("pedir textos novos tira a falha já mostrada", async () => {
    exporting(() => Promise.reject(FAILED_FOLDER));
    await generate();
    await userEvent.click(exportButton());
    await screen.findByText(FAILED_FOLDER);
    await userEvent.click(button("Gerar textos"));
    expect(screen.queryByText(FAILED_FOLDER)).not.toBeInTheDocument();
  });

  it("pedir textos novos e cancelar mantém o sucesso na tela", async () => {
    exporting();
    await exportTexts();
    await userEvent.click(button("Gerar textos"));
    await userEvent.click(button("Cancelar"));
    expect(screen.getByText(DONE)).toBeInTheDocument();
  });

  it("a falha que chega com a geração em andamento fica quando ela termina", async () => {
    const reply = pending();
    const generation = pending();
    exporting(() => reply.promise, {
      generate_marketing: inOrder(
        () => Promise.resolve(PACK),
        () => generation.promise,
      ),
    });
    await generate();
    await userEvent.click(exportButton());
    await userEvent.click(button("Gerar textos"));
    await userEvent.click(await screen.findByRole("button", { name: "Enviar" }));
    await act(async () => reply.reject(FAILED_FOLDER));
    await act(async () => generation.resolve({ ...PACK, headlines: ["Outro título"] }));
    await screen.findByText("Outro título");
    expect(screen.getByText(FAILED_FOLDER)).toBeInTheDocument();
  });

  it("a falha que chega depois de textos novos aparece sobre eles", async () => {
    const reply = pending();
    exporting(() => reply.promise, {
      generate_marketing: inOrder(
        () => Promise.resolve(PACK),
        () => Promise.resolve({ ...PACK, headlines: ["Outro título"] }),
      ),
    });
    await generate();
    await userEvent.click(exportButton());
    await userEvent.click(button("Gerar textos"));
    await userEvent.click(await screen.findByRole("button", { name: "Enviar" }));
    await screen.findByText("Outro título");
    await act(async () => reply.reject(FAILED_FOLDER));
    expect(await screen.findByText(FAILED_FOLDER)).toBeInTheDocument();
  });

  it("o sucesso de textos que já saíram da tela não aparece", async () => {
    const reply = pending();
    exporting(() => reply.promise, {
      generate_marketing: inOrder(
        () => Promise.resolve(PACK),
        () => Promise.resolve({ ...PACK, headlines: ["Outro título"] }),
      ),
    });
    await generate();
    await userEvent.click(exportButton());
    await userEvent.click(button("Gerar textos"));
    await userEvent.click(await screen.findByRole("button", { name: "Enviar" }));
    await screen.findByText("Outro título");
    await act(async () => reply.resolve(EXPORTED));
    await waitFor(() => expect(exportButton()).toBeEnabled());
    expect(screen.queryByText(/Textos exportados/)).not.toBeInTheDocument();
  });

  it("com o seletor aberto não dá para exportar de novo, nem depois de Editar e Cancelar", async () => {
    const reply = pending();
    exporting(() => reply.promise);
    await generate();
    await userEvent.click(exportButton());
    expect(exportButton()).toBeDisabled();
    await userEvent.click(exportButton());
    // Gerar não espera o seletor.
    expect(button("Gerar textos")).toBeEnabled();
    await userEvent.click(button("Editar"));
    await userEvent.click(button("Cancelar"));
    await screen.findByText("Título um");
    expect(exportButton()).toBeDisabled();
    expect(calls("export_marketing")).toHaveLength(1);
    await act(async () => reply.resolve(EXPORTED));
    expect(await screen.findByText(DONE)).toBeInTheDocument();
  });

  it("a mensagem continua depois de Editar e Cancelar", async () => {
    exporting();
    await exportTexts();
    await userEvent.click(button("Editar"));
    expect(screen.queryByText(DONE)).not.toBeInTheDocument();
    await userEvent.click(button("Cancelar"));
    expect(await screen.findByText(DONE)).toBeInTheDocument();
  });

  it("textos novos não herdam a mensagem da exportação anterior", async () => {
    exporting(undefined, {
      generate_marketing: inOrder(
        () => Promise.resolve(PACK),
        () => Promise.resolve({ ...PACK, headlines: ["Outro título"] }),
      ),
    });
    await exportTexts();
    await userEvent.click(button("Gerar textos"));
    await userEvent.click(await screen.findByRole("button", { name: "Enviar" }));
    await screen.findByText("Outro título");
    expect(exportButton()).toBeInTheDocument();
    expect(screen.queryByText(DONE)).not.toBeInTheDocument();
  });
});

describe("o provedor", () => {
  it("abrir o app não lê o provedor nem o perfil", async () => {
    render(<App />);
    await screen.findByText("/home/ana/loja");
    expect(calls("get_provider")).toEqual([]);
    expect(calls("load_profile")).toEqual([]);
  });

  it("sem provedor: pede para configurar e não deixa pedir a prévia", async () => {
    route({ get_provider: () => Promise.resolve(null) });
    render(<App />);
    await openProfile();
    await screen.findByText("configure e salve o provedor");
    expect(button("Ver o que será enviado")).toBeDisabled();
    expect(button("Guardar chave")).toBeDisabled();
    expect(button("Salvar provedor")).toBeEnabled();
  });

  it("leitura do provedor com erro: mostra o texto e deixa salvar outro", async () => {
    const error = "provedor inválido: confira o nome, o endereço e o modelo";
    route({
      get_provider: () => Promise.reject(error),
      save_provider: () => Promise.resolve(null),
    });
    render(<App />);
    await openProfile();
    await screen.findByText(error);
    expect(button("Ver o que será enviado")).toBeDisabled();
    expect(button("Guardar chave")).toBeDisabled();
    await userEvent.type(field("endereço"), "https://novo.exemplo/v1");
    await userEvent.type(field("modelo"), "m1");
    await userEvent.click(button("Salvar provedor"));
    expect(calls("save_provider")).toHaveLength(1);
  });

  it("chaveiro preso: o perfil guardado aparece assim mesmo", async () => {
    route({
      get_provider: () => pending().promise,
      load_profile: () => Promise.resolve(profileOf("Loja da Ana")),
    });
    render(<App />);
    await openProfile();
    expect(await screen.findByText("Loja da Ana")).toBeInTheDocument();
  });

  it("salvar manda exatamente a configuração e relê o provedor", async () => {
    const saved = { ...VIEW, provider: "ollama", base_url: "https://novo.exemplo/v1", model: "m1" };
    route({
      get_provider: inOrder(Promise.resolve(null), Promise.resolve(saved)),
      save_provider: () => Promise.resolve(null),
    });
    render(<App />);
    await openProfile();
    await screen.findByText("configure e salve o provedor");
    await userEvent.selectOptions(screen.getByLabelText("tipo"), "ollama");
    await userEvent.type(field("endereço"), "https://novo.exemplo/v1");
    await userEvent.type(field("modelo"), "m1");
    await userEvent.click(button("Salvar provedor"));
    await waitFor(() => expect(button("Ver o que será enviado")).toBeEnabled());
    expect(calls("save_provider")).toEqual([
      ["save_provider", { config: { provider: "ollama", base_url: "https://novo.exemplo/v1", model: "m1" } }],
    ]);
    expect(calls("get_provider")).toHaveLength(2);
  });

  it("endereço editado sem salvar: desabilita envio e chave, e a frase continua com o salvo", async () => {
    render(<App />);
    await openPreview();
    expect(button("Enviar")).toBeEnabled();
    expect(button("Guardar chave")).toBeEnabled();
    await retype("endereço", "https://digitado.exemplo/v1");
    expect(button("Enviar")).toBeDisabled();
    expect(button("Guardar chave")).toBeDisabled();
    expect(button("Apagar chave")).toBeDisabled();
    expect(button("Ver o que será enviado")).toBeDisabled();
    expect(screen.getByText("salve o provedor antes de continuar")).toBeInTheDocument();
    expect(screen.getByText(SENTENCE)).toBeInTheDocument();
  });

  it("salvar tira a prévia na hora, antes da resposta", async () => {
    route({ save_provider: () => pending().promise });
    render(<App />);
    await openPreview();
    await userEvent.click(button("Salvar provedor"));
    expect(calls("save_provider")).toHaveLength(1);
    expect(screen.queryByText(SENTENCE)).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Enviar" })).not.toBeInTheDocument();
    expect(button("Ver o que será enviado")).toBeDisabled();
  });

  it("uma leitura antiga que chega depois do salvamento é ignorada", async () => {
    const old = pending();
    route({
      get_provider: inOrder(old.promise, Promise.resolve(OTHER)),
      save_provider: () => Promise.resolve(null),
    });
    render(<App />);
    await openProfile();
    await userEvent.type(field("endereço"), OTHER.base_url);
    await userEvent.type(field("modelo"), OTHER.model);
    await userEvent.click(button("Salvar provedor"));
    await waitFor(() => expect(button("Ver o que será enviado")).toBeEnabled());
    await act(async () => old.resolve(VIEW));
    expect(field("endereço").value).toBe(OTHER.base_url);
    await userEvent.click(button("Ver o que será enviado"));
    expect(
      await screen.findByText(
        paragraph(
          "Enviar o caminho e o conteúdo destes 2 arquivos para https://outro.exemplo/v1 (modelo modelo-b)?",
        ),
      ),
    ).toBeInTheDocument();
  });

  it("um salvamento recusado mantém o que foi digitado e não libera a prévia", async () => {
    const error = "o provedor remoto precisa de https; http só é aceito em localhost";
    route({ save_provider: () => Promise.reject(error) });
    render(<App />);
    await openProfile();
    await loaded();
    await retype("endereço", "http://remoto.exemplo/v1");
    await userEvent.click(button("Salvar provedor"));
    expect(await screen.findByText(error)).toBeInTheDocument();
    expect(field("endereço").value).toBe("http://remoto.exemplo/v1");
    expect(button("Ver o que será enviado")).toBeDisabled();
  });

  it("o que se digita durante o salvamento do provedor não é substituído pela releitura", async () => {
    const save = pending();
    route({
      get_provider: inOrder(Promise.resolve(VIEW), Promise.resolve(OTHER)),
      save_provider: () => save.promise,
    });
    render(<App />);
    await openProfile();
    await loaded();
    await retype("endereço", OTHER.base_url);
    await retype("modelo", OTHER.model);
    await userEvent.click(button("Salvar provedor"));
    expect(calls("save_provider")).toHaveLength(1);
    await retype("endereço", "https://digitado.exemplo/v1");
    await act(async () => save.resolve(null));
    await waitFor(() => expect(calls("get_provider")).toHaveLength(2));
    await waitFor(() => expect(button("Salvar provedor")).toBeEnabled());
    expect(field("endereço").value).toBe("https://digitado.exemplo/v1");
    expect(button("Ver o que será enviado")).toBeDisabled();
    expect(screen.getByText("salve o provedor antes de continuar")).toBeInTheDocument();
    await retype("endereço", OTHER.base_url);
    expect(button("Ver o que será enviado")).toBeEnabled();
  });

  it("voltar ao provedor antigo durante o salvamento mantém o que foi digitado", async () => {
    const save = pending();
    route({
      get_provider: inOrder(Promise.resolve(VIEW), Promise.resolve(OTHER)),
      save_provider: () => save.promise,
    });
    render(<App />);
    await openProfile();
    await loaded();
    await retype("endereço", OTHER.base_url);
    await retype("modelo", OTHER.model);
    await userEvent.click(button("Salvar provedor"));
    expect(calls("save_provider")).toHaveLength(1);
    await retype("endereço", VIEW.base_url);
    await retype("modelo", VIEW.model);
    await act(async () => save.resolve(null));
    await waitFor(() => expect(calls("get_provider")).toHaveLength(2));
    await waitFor(() => expect(button("Salvar provedor")).toBeEnabled());
    expect(field("endereço").value).toBe(VIEW.base_url);
    expect(field("modelo").value).toBe(VIEW.model);
    expect(button("Ver o que será enviado")).toBeDisabled();
    expect(screen.getByText("salve o provedor antes de continuar")).toBeInTheDocument();
    await retype("endereço", OTHER.base_url);
    await retype("modelo", OTHER.model);
    expect(button("Ver o que será enviado")).toBeEnabled();
  });

  it("redigitar o que está sendo salvo não prende a releitura seguinte", async () => {
    const save = pending();
    route({
      get_provider: inOrder(Promise.resolve(VIEW), Promise.resolve(OTHER), Promise.resolve(THIRD)),
      save_provider: () => save.promise,
    });
    render(<App />);
    await openProfile();
    await loaded();
    await retype("endereço", OTHER.base_url);
    await retype("modelo", OTHER.model);
    await userEvent.click(button("Salvar provedor"));
    expect(calls("save_provider")).toHaveLength(1);
    await retype("endereço", OTHER.base_url);
    await act(async () => save.resolve(null));
    await waitFor(() => expect(calls("get_provider")).toHaveLength(2));
    await waitFor(() => expect(button("Salvar provedor")).toBeEnabled());
    expect(field("endereço").value).toBe(OTHER.base_url);
    await openProfile();
    await waitFor(() => expect(calls("get_provider")).toHaveLength(3));
    await waitFor(() => expect(button("Ver o que será enviado")).toBeEnabled());
    expect(field("endereço").value).toBe(THIRD.base_url);
  });

  it("rascunho igual ao provedor relido não prende a releitura seguinte", async () => {
    route({
      get_provider: inOrder(Promise.resolve(VIEW), Promise.resolve(OTHER), Promise.resolve(THIRD)),
    });
    render(<App />);
    await openProfile();
    await loaded();
    await retype("endereço", OTHER.base_url);
    await retype("modelo", OTHER.model);
    await openProfile();
    await waitFor(() => expect(calls("get_provider")).toHaveLength(2));
    await waitFor(() => expect(button("Ver o que será enviado")).toBeEnabled());
    await openProfile();
    await waitFor(() => expect(calls("get_provider")).toHaveLength(3));
    await waitFor(() => expect(button("Ver o que será enviado")).toBeEnabled());
    expect(field("endereço").value).toBe(THIRD.base_url);
  });

  it("salvamento sem edição na espera aceita o provedor que a releitura trouxer", async () => {
    route({
      get_provider: inOrder(Promise.resolve(VIEW), Promise.resolve(THIRD)),
      save_provider: () => Promise.resolve(null),
    });
    render(<App />);
    await openProfile();
    await loaded();
    await retype("endereço", OTHER.base_url);
    await retype("modelo", OTHER.model);
    await userEvent.click(button("Salvar provedor"));
    await waitFor(() => expect(calls("get_provider")).toHaveLength(2));
    await waitFor(() => expect(button("Salvar provedor")).toBeEnabled());
    await waitFor(() => expect(button("Ver o que será enviado")).toBeEnabled());
    expect(field("endereço").value).toBe(THIRD.base_url);
  });

  it("depois de um erro de leitura, salvar traz a tela de volta", async () => {
    const error = "o registro de projetos está indisponível";
    route({
      get_provider: inOrder(failing(error), Promise.resolve(VIEW)),
      save_provider: () => Promise.resolve(null),
    });
    render(<App />);
    await openProfile();
    await screen.findByText(error);
    await userEvent.type(field("endereço"), CONFIG.base_url);
    await userEvent.type(field("modelo"), CONFIG.model);
    await userEvent.selectOptions(screen.getByLabelText("tipo"), "openai");
    await userEvent.click(button("Salvar provedor"));
    await waitFor(() => expect(button("Ver o que será enviado")).toBeEnabled());
    expect(screen.queryByText(error)).not.toBeInTheDocument();
  });

  it("clicar em Perfil do projeto aberto relê o provedor e o perfil", async () => {
    const error = "o registro de projetos está indisponível";
    route({
      get_provider: inOrder(failing(error), Promise.resolve(VIEW)),
      load_profile: inOrder(failing("o perfil não pôde ser lido"), Promise.resolve(profileOf("Loja da Ana"))),
    });
    render(<App />);
    await openProfile();
    await screen.findByText(error);
    await screen.findByText("o perfil não pôde ser lido");
    expect(screen.queryByText("Este projeto ainda não tem perfil.")).not.toBeInTheDocument();
    await openProfile();
    await loaded();
    expect(await screen.findByText("Loja da Ana")).toBeInTheDocument();
    expect(screen.queryByText(error)).not.toBeInTheDocument();
    expect(screen.queryByText("o perfil não pôde ser lido")).not.toBeInTheDocument();
  });

  it("fechar o painel com o salvamento em voo não esquece o salvamento", async () => {
    const save = pending();
    route({
      get_provider: inOrder(Promise.resolve(VIEW), Promise.resolve(OTHER)),
      save_provider: () => save.promise,
      remove_project: () => Promise.resolve({ projects: [SITE], notice: null, removed: true }),
    });
    render(<App />);
    await openProfile("loja");
    await loaded();
    await retype("endereço", OTHER.base_url);
    await retype("modelo", OTHER.model);
    await userEvent.click(button("Salvar provedor"));
    await userEvent.click(button("Remover loja"));
    await openProfile("site");
    expect(button("Ver o que será enviado")).toBeDisabled();
    expect(button("Salvar provedor")).toBeDisabled();
    // Com o salvamento em voo, abrir o painel não lê o provedor antigo por cima.
    expect(calls("get_provider")).toHaveLength(1);
    await act(async () => save.resolve(null));
    await waitFor(() => expect(button("Ver o que será enviado")).toBeEnabled());
    expect(field("endereço").value).toBe(OTHER.base_url);
  });

  it("trocar de projeto com o salvamento em voo mostra o provedor salvo", async () => {
    const save = pending();
    route({
      get_provider: inOrder(Promise.resolve(VIEW), Promise.resolve(OTHER)),
      save_provider: () => save.promise,
    });
    render(<App />);
    await openProfile("loja");
    await loaded();
    await retype("endereço", OTHER.base_url);
    await retype("modelo", OTHER.model);
    await userEvent.click(button("Salvar provedor"));
    await openProfile("site");
    expect(panel("site")).toBeInTheDocument();
    expect(button("Ver o que será enviado")).toBeDisabled();
    await act(async () => save.resolve(null));
    await waitFor(() => expect(button("Ver o que será enviado")).toBeEnabled());
    expect(field("endereço").value).toBe(OTHER.base_url);
  });
});

describe("a chave", () => {
  it("guarda, limpa o campo e não a exibe", async () => {
    route({ set_api_key: () => Promise.resolve({ storage: "keyring", notice: null }) });
    const { container } = render(<App />);
    await openProfile();
    await loaded();
    expect(field("chave de API")).toHaveAttribute("type", "password");
    await userEvent.type(field("chave de API"), "sk-teste");
    await userEvent.click(button("Guardar chave"));
    expect(calls("set_api_key")).toEqual([["set_api_key", { key: "sk-teste", expected: CONFIG }]]);
    expect(field("chave de API").value).toBe("");
    expect(container.textContent).not.toContain("sk-teste");
  });

  it("com erro ao guardar, o campo também é limpo e o texto aparece", async () => {
    const error = "não foi possível usar o chaveiro do sistema";
    route({ set_api_key: () => Promise.reject(error) });
    render(<App />);
    await openProfile();
    await loaded();
    await userEvent.type(field("chave de API"), "sk-teste");
    await userEvent.click(button("Guardar chave"));
    expect(await screen.findByText(error)).toBeInTheDocument();
    expect(field("chave de API").value).toBe("");
  });

  it("chave só na sessão: mostra o aviso do Rust e onde ela está", async () => {
    const notice = "a chave não pôde ser guardada no chaveiro do sistema";
    const session = { ...VIEW, has_key: true, key_storage: "session", keyring_available: false };
    route({
      get_provider: inOrder(Promise.resolve(VIEW), Promise.resolve(session)),
      set_api_key: () => Promise.resolve({ storage: "session", notice }),
    });
    render(<App />);
    await openProfile();
    await loaded();
    expect(screen.getByText(NO_KEY)).toBeInTheDocument();
    await userEvent.type(field("chave de API"), "sk-teste");
    await userEvent.click(button("Guardar chave"));
    expect(await screen.findByText(notice)).toBeInTheDocument();
    expect(await screen.findByText("chave só nesta sessão")).toBeInTheDocument();
    expect(screen.getByText("chaveiro do sistema indisponível")).toBeInTheDocument();
  });

  it("chaveiro indisponível sem chave de sessão não afirma que não há chave", async () => {
    route({ get_provider: () => Promise.resolve({ ...VIEW, keyring_available: false }) });
    render(<App />);
    await openProfile();
    expect(await screen.findByText("chaveiro do sistema indisponível")).toBeInTheDocument();
    expect(screen.queryByText(NO_KEY)).not.toBeInTheDocument();
  });

  it("apagar a chave com erro: mostra o texto e relê o estado", async () => {
    const error = "o chaveiro do sistema está bloqueado ou recusou o acesso";
    route({
      get_provider: () => Promise.resolve({ ...VIEW, has_key: true, key_storage: "keyring" }),
      clear_api_key: () => Promise.reject(error),
    });
    render(<App />);
    await openProfile();
    expect(await screen.findByText("chave guardada no chaveiro")).toBeInTheDocument();
    await userEvent.click(button("Apagar chave"));
    expect(await screen.findByText(error)).toBeInTheDocument();
    expect(calls("clear_api_key")).toEqual([["clear_api_key", { expected: CONFIG }]]);
    expect(calls("get_provider")).toHaveLength(2);
  });

  it("o estado da chave só aparece quando o formulário é o salvo", async () => {
    render(<App />);
    await openProfile();
    await loaded();
    expect(screen.getByText(NO_KEY)).toBeInTheDocument();
    await retype("endereço", OTHER.base_url);
    expect(screen.queryByText(NO_KEY)).not.toBeInTheDocument();
    await retype("endereço", VIEW.base_url);
    expect(screen.getByText(NO_KEY)).toBeInTheDocument();
  });

  it("o motivo da recusa fica quando a releitura também falha", async () => {
    const refused = "o chaveiro do sistema está bloqueado ou recusou o acesso";
    route({
      get_provider: inOrder(Promise.resolve(VIEW), failing("o registro de projetos está indisponível")),
      clear_api_key: () => Promise.reject(refused),
    });
    render(<App />);
    await openProfile();
    await loaded();
    await userEvent.click(button("Apagar chave"));
    expect(await screen.findByText(refused)).toBeInTheDocument();
    await waitFor(() => expect(button("Salvar provedor")).toBeEnabled());
    expect(screen.getByText(refused)).toBeInTheDocument();
  });
});

describe("a confirmação fica presa ao provedor da prévia", () => {
  it.each([
    ["outro provedor salvo: a prévia some", OTHER, false],
    ["o mesmo provedor: a prévia fica", VIEW, true],
  ])("reler com %s", async (_, second, stays) => {
    route({ get_provider: inOrder(Promise.resolve(VIEW), Promise.resolve(second)) });
    render(<App />);
    await openPreview();
    await openProfile();
    await waitFor(() => expect(calls("get_provider")).toHaveLength(2));
    await loaded(second.base_url);
    expect(screen.queryByRole("button", { name: "Enviar" }) !== null).toBe(stays);
  });

  it("um campo editado e desfeito não esconde o provedor novo depois da recusa", async () => {
    route({
      get_provider: inOrder(Promise.resolve(VIEW), Promise.resolve(OTHER)),
      generate_profile: () => Promise.reject(CHANGED),
    });
    render(<App />);
    await openProfile();
    await loaded();
    await userEvent.type(field("modelo"), "a{Backspace}");
    await userEvent.click(button("Ver o que será enviado"));
    await screen.findByText(SENTENCE);
    await userEvent.click(button("Enviar"));
    await screen.findByText(CHANGED);
    await loaded(OTHER.base_url);
  });

  it.each([
    ["clicar em Perfil", () => openProfile()],
    ["salvar o provedor", () => userEvent.click(button("Salvar provedor"))],
  ])("o erro do envio some ao %s", async (_, act_) => {
    route({
      generate_profile: () => Promise.reject(CHANGED),
      save_provider: () => Promise.resolve(null),
    });
    render(<App />);
    await openPreview();
    await userEvent.click(button("Enviar"));
    expect(await screen.findByText(CHANGED)).toBeInTheDocument();
    await act_();
    await waitFor(() => expect(screen.queryByText(CHANGED)).not.toBeInTheDocument());
  });

  it("um erro de prévia que chega durante uma operação do provedor não some quando ela termina", async () => {
    const preview = pending();
    const save = pending();
    route({
      preview_profile: () => preview.promise,
      save_provider: () => save.promise,
    });
    render(<App />);
    await openProfile();
    await loaded();
    await userEvent.click(button("Ver o que será enviado"));
    await waitFor(() => expect(button("Ver o que será enviado")).toBeDisabled());
    expect(calls("preview_profile")).toHaveLength(1);
    await userEvent.click(button("Salvar provedor"));
    await waitFor(() => expect(button("Salvar provedor")).toBeDisabled());
    expect(calls("save_provider")).toHaveLength(1);
    await act(async () => preview.reject("o registro de projetos está indisponível"));
    expect(await screen.findByText("o registro de projetos está indisponível")).toBeInTheDocument();
    await act(async () => save.resolve(null));
    await waitFor(() => expect(button("Salvar provedor")).toBeEnabled());
    expect(screen.getByText("o registro de projetos está indisponível")).toBeInTheDocument();
  });
});

describe("leituras do perfil fora de ordem", () => {
  it("a primeira leitura que responde depois da segunda é ignorada", async () => {
    const first = pending();
    route({ load_profile: inOrder(first.promise, Promise.resolve(profileOf("Perfil novo"))) });
    render(<App />);
    await openProfile();
    await openProfile();
    expect(await screen.findByText("Perfil novo")).toBeInTheDocument();
    await act(async () => first.resolve(profileOf("Perfil antigo")));
    expect(screen.queryByText("Perfil antigo")).not.toBeInTheDocument();
    expect(screen.getByText("Perfil novo")).toBeInTheDocument();
  });

  it("uma leitura que falha depois da geração não põe erro ao lado do perfil novo", async () => {
    const late = pending();
    route({
      load_profile: () => late.promise,
      generate_profile: () => Promise.resolve(profileOf("Perfil novo")),
    });
    render(<App />);
    await openPreview();
    await userEvent.click(button("Enviar"));
    expect(await screen.findByText("Perfil novo")).toBeInTheDocument();
    await act(async () => late.reject("o perfil não pôde ser lido"));
    expect(screen.queryByText("o perfil não pôde ser lido")).not.toBeInTheDocument();
  });
});

describe("a prévia e o envio", () => {
  it("lista caminho e tamanho e pergunta com o destino salvo, sem enviar nada", async () => {
    render(<App />);
    await openProfile();
    await loaded();
    fireEvent.change(screen.getByLabelText("max_file_bytes"), { target: { value: "100" } });
    await userEvent.click(button("Ver o que será enviado"));
    expect(await screen.findByText(SENTENCE)).toBeInTheDocument();
    const items = within(panel()).getAllByRole("listitem").map((item) => item.textContent);
    expect(items).toEqual(["README.md (120 B)", "src/main.rs (45 B)"]);
    expect(calls("preview_profile")).toEqual([["preview_profile", { id: 1, limits: { max_file_bytes: 100 } }]]);
    expect(calls("generate_profile")).toEqual([]);
  });

  it("com um arquivo só, a frase fica no singular", async () => {
    route({
      preview_profile: () => Promise.resolve({ files: [PREVIEW.files[0]], token: "t1" }),
    });
    render(<App />);
    await openProfile();
    await loaded();
    await userEvent.click(button("Ver o que será enviado"));
    expect(
      await screen.findByText(
        paragraph("Enviar o caminho e o conteúdo deste arquivo para https://api.exemplo/v1 (modelo gpt-x)?"),
      ),
    ).toBeInTheDocument();
  });

  it("mostra o host real ao lado da pergunta, cada valor isolado em bdi", async () => {
    const shown = {
      ...VIEW,
      base_url: "https://evil.exemplo\\@api.openai.com/v1",
      origin: "https://evil.exemplo",
    };
    route({ get_provider: () => Promise.resolve(shown) });
    render(<App />);
    await openProfile();
    await loaded(shown.base_url);
    await userEvent.click(button("Ver o que será enviado"));
    const host = await screen.findByText(paragraph("Destino real: https://evil.exemplo"));
    expect(host.querySelector("bdi")?.textContent).toBe("https://evil.exemplo");
    const isolated = [...panel().querySelectorAll("p bdi")].map((node) => node.textContent);
    expect(isolated).toEqual([shown.base_url, shown.model, shown.origin]);
  });

  it("uma prévia pedida antes do salvamento e respondida depois não aparece", async () => {
    const late = pending();
    route({
      get_provider: inOrder(Promise.resolve(VIEW), Promise.resolve(OTHER)),
      preview_profile: () => late.promise,
      save_provider: () => Promise.resolve(null),
    });
    render(<App />);
    await openProfile();
    await loaded();
    await userEvent.click(button("Ver o que será enviado"));
    await userEvent.click(button("Salvar provedor"));
    await loaded(OTHER.base_url);
    await act(async () => late.resolve(PREVIEW));
    expect(screen.queryByRole("button", { name: "Enviar" })).not.toBeInTheDocument();
  });

  it("uma recusa porque o provedor mudou relê o provedor e mostra o novo", async () => {
    route({
      get_provider: inOrder(Promise.resolve(VIEW), Promise.resolve(OTHER)),
      generate_profile: () => Promise.reject(CHANGED),
    });
    render(<App />);
    await openPreview();
    await userEvent.click(button("Enviar"));
    expect(await screen.findByText(CHANGED)).toBeInTheDocument();
    await loaded(OTHER.base_url);
    expect(calls("get_provider")).toHaveLength(2);
    expect(screen.queryByRole("button", { name: "Enviar" })).not.toBeInTheDocument();
  });

  it("um perfil lido depois da geração não sobrescreve o gerado", async () => {
    const late = pending();
    route({
      load_profile: () => late.promise,
      generate_profile: () => Promise.resolve(profileOf("Perfil novo")),
    });
    render(<App />);
    await openPreview();
    await userEvent.click(button("Enviar"));
    expect(await screen.findByText("Perfil novo")).toBeInTheDocument();
    await act(async () => late.resolve(profileOf("Perfil antigo")));
    expect(screen.getByText("Perfil novo")).toBeInTheDocument();
    expect(screen.queryByText("Perfil antigo")).not.toBeInTheDocument();
  });

  it("a geração recusada porque o perfil salvo mudou relê o perfil e mostra o salvo", async () => {
    const discarded =
      "o perfil salvo mudou enquanto a resposta era gerada: a resposta nova foi descartada e o perfil salvo continua como está";
    route({
      load_profile: inOrder(
        Promise.resolve(profileOf("Perfil lido")),
        Promise.resolve(profileOf("Minha edição")),
      ),
      generate_profile: () => Promise.reject(discarded),
    });
    render(<App />);
    await openPreview();
    expect(await screen.findByText("Perfil lido")).toBeInTheDocument();
    await userEvent.click(button("Enviar"));
    expect(await screen.findByText(discarded)).toBeInTheDocument();
    expect(await screen.findByText("Minha edição")).toBeInTheDocument();
    expect(screen.queryByText("Perfil lido")).not.toBeInTheDocument();
  });

  it("teto inválido: mostra o texto e não chama o Rust", async () => {
    render(<App />);
    await openProfile();
    await loaded();
    fireEvent.change(screen.getByLabelText("max_depth"), { target: { value: "0" } });
    await userEvent.click(button("Ver o que será enviado"));
    expect(
      await screen.findByText("teto inválido (max_depth): precisa ser um inteiro maior que zero"),
    ).toBeInTheDocument();
    expect(calls("preview_profile")).toEqual([]);
  });

  it("enviar usa o token e o teto da prévia, mesmo se o campo mudou depois", async () => {
    route({ generate_profile: () => Promise.resolve(profileOf("Loja da Ana")) });
    render(<App />);
    await openProfile();
    await loaded();
    fireEvent.change(screen.getByLabelText("max_file_bytes"), { target: { value: "100" } });
    await userEvent.click(button("Ver o que será enviado"));
    await screen.findByText(SENTENCE);
    fireEvent.change(screen.getByLabelText("max_file_bytes"), { target: { value: "7" } });
    await userEvent.click(button("Enviar"));
    expect(await screen.findByText("Loja da Ana")).toBeInTheDocument();
    expect(calls("generate_profile")).toEqual([
      ["generate_profile", { id: 1, limits: { max_file_bytes: 100 }, token: "t1", expected: CONFIG }],
    ]);
    expect(screen.queryByText(SENTENCE)).not.toBeInTheDocument();
  });

  it("cancelar tira a prévia sem enviar", async () => {
    render(<App />);
    await openPreview();
    await userEvent.click(button("Cancelar"));
    expect(screen.queryByText(SENTENCE)).not.toBeInTheDocument();
    expect(calls("generate_profile")).toEqual([]);
  });

  it.each([
    ["importando", "Escolher pasta e varrer"],
    ["abrindo", "Abrir loja"],
  ])("%s: prévia e envio desabilitados", async (_, start) => {
    route({ import_folder: () => pending().promise, open_project: () => pending().promise });
    render(<App />);
    await openPreview();
    expect(button("Enviar")).toBeEnabled();
    await userEvent.click(button(start));
    expect(button("Enviar")).toBeDisabled();
    expect(button("Ver o que será enviado")).toBeDisabled();
  });

  it("envio recusado: mostra o texto, tira a confirmação e mantém o perfil", async () => {
    const error = "o conteúdo permitido mudou desde a prévia: veja de novo o que vai sair antes de enviar";
    route({
      load_profile: () => Promise.resolve(profileOf("Perfil antigo")),
      generate_profile: () => Promise.reject(error),
    });
    render(<App />);
    await openPreview();
    await userEvent.click(button("Enviar"));
    expect(await screen.findByText(error)).toBeInTheDocument();
    expect(screen.queryByText(SENTENCE)).not.toBeInTheDocument();
    expect(screen.getByText("Perfil antigo")).toBeInTheDocument();
  });

  it.each(["sucesso", "erro"])("envio em voo trava os botões e solta no %s", async (outcome) => {
    const send = pending();
    route({ generate_profile: () => send.promise });
    render(<App />);
    await openPreview();
    await userEvent.click(button("Enviar"));
    expect(screen.getByText("enviando...")).toBeInTheDocument();
    for (const name of [
      "Enviar",
      "Cancelar",
      "Ver o que será enviado",
      "Salvar provedor",
      "Guardar chave",
      "Apagar chave",
      "Perfil de loja",
      "Perfil de site",
      "Remover loja",
    ]) {
      expect(button(name), name).toBeDisabled();
    }
    expect(button("Remover site")).toBeEnabled();
    await act(async () => {
      if (outcome === "sucesso") send.resolve(profileOf("Loja da Ana"));
      else send.reject("o provedor recusou a chave");
    });
    expect(screen.queryByText("enviando...")).not.toBeInTheDocument();
    for (const name of ["Salvar provedor", "Perfil de site", "Remover loja", "Ver o que será enviado"]) {
      expect(button(name), name).toBeEnabled();
    }
  });

  it("em voo, remover outro projeto com a lista ilegível mantém o painel", async () => {
    const send = pending();
    route({
      generate_profile: () => send.promise,
      remove_project: () => Promise.resolve({ projects: null, notice: "registro indisponível", removed: false }),
    });
    render(<App />);
    await openPreview();
    await userEvent.click(button("Enviar"));
    await userEvent.click(button("Remover site"));
    await screen.findByText("registro indisponível");
    expect(panel()).toBeInTheDocument();
    await act(async () => send.resolve(profileOf("Loja da Ana")));
    expect(screen.getByText("Loja da Ana")).toBeInTheDocument();
  });
});

describe("o perfil na tela", () => {
  it("mostra os 20 campos das 6 seções, cada afirmação com a origem", async () => {
    route({ load_profile: () => Promise.resolve(profileOf("Loja da Ana")) });
    render(<App />);
    await openProfile();
    await screen.findByText("Loja da Ana");
    const inside = within(panel());
    for (const heading of [
      "Identidade",
      "Problema e solução",
      "Funcionalidades",
      "Público",
      "Posicionamento",
      "Recomendações de marketing",
    ]) {
      expect(inside.getByRole("heading", { name: heading })).toBeInTheDocument();
    }
    const expected: [string, string, string][] = [
      ["Nome do produto", "Loja da Ana", "confirmado"],
      ["Descrição curta", "curta", "inferido"],
      ["Descrição detalhada", "detalhada", "suposição"],
      ["Categoria", "categoria", "confirmado"],
      ["Problema principal", "problema", "confirmado"],
      ["Solução proposta", "solução", "confirmado"],
      ["Casos de uso", "caso dois", "inferido"],
      ["Principais", "principal", "confirmado"],
      ["Secundárias", "secundária", "confirmado"],
      ["Com mais apelo comercial", "apelo", "confirmado"],
      ["Público-alvo", "alvo", "confirmado"],
      ["Perfis de cliente", "cliente", "confirmado"],
      ["Dores do usuário", "dor", "confirmado"],
      ["Diferenciais", "diferencial", "confirmado"],
      ["Vantagens com evidência", "vantagem", "confirmado"],
      ["Posicionamento sugerido", "sugerido", "confirmado"],
      ["Ângulos de marketing", "ângulo", "confirmado"],
      ["Formas de divulgação", "divulgação", "confirmado"],
      ["Temas de conteúdo", "tema", "confirmado"],
      ["Funcionalidades a divulgar primeiro", "primeiro", "confirmado"],
    ];
    expect(expected).toHaveLength(20);
    for (const [label, text, origin] of expected) {
      const group = inside.getByRole("group", { name: label });
      const item = within(group).getByText(text).closest("li");
      expect(item?.textContent, label).toBe(`${text} ${origin}`);
    }
    const cases = within(inside.getByRole("group", { name: "Casos de uso" })).getAllByRole("listitem");
    expect(cases.map((item) => item.textContent)).toEqual(["caso um confirmado", "caso dois inferido"]);
  });

  it("cada campo fica na sua seção, na ordem", async () => {
    route({ load_profile: () => Promise.resolve(profileOf("Loja da Ana")) });
    render(<App />);
    await openProfile();
    await screen.findByText("Loja da Ana");
    const outline = within(panel())
      .getAllByRole("heading", { level: 3 })
      .map((heading) => [
        heading.textContent,
        ...within(heading.closest("section") as HTMLElement)
          .getAllByRole("group")
          .map((group) => group.querySelector("p")?.textContent),
      ]);
    expect(outline).toEqual([
      ["Identidade", "Nome do produto", "Descrição curta", "Descrição detalhada", "Categoria"],
      ["Problema e solução", "Problema principal", "Solução proposta", "Casos de uso"],
      ["Funcionalidades", "Principais", "Secundárias", "Com mais apelo comercial"],
      ["Público", "Público-alvo", "Perfis de cliente", "Dores do usuário"],
      ["Posicionamento", "Diferenciais", "Vantagens com evidência", "Posicionamento sugerido", "Ângulos de marketing"],
      ["Recomendações de marketing", "Formas de divulgação", "Temas de conteúdo", "Funcionalidades a divulgar primeiro"],
    ]);
  });

  it("um texto com HTML aparece como texto", async () => {
    const hostile = "<img src=x onerror=alert(1)>";
    route({ load_profile: () => Promise.resolve(profileOf(hostile)) });
    const { container } = render(<App />);
    await openProfile();
    const shown = await screen.findByText(hostile);
    // Isolado: um controle de direção no texto não alcança o rótulo da origem.
    expect(shown.tagName).toBe("BDI");
    expect(container.querySelector("img")).toBeNull();
  });

  it("com perfil guardado avisa que gerar de novo substitui; sem perfil diz que não há", async () => {
    route({
      load_profile: ({ id }) => Promise.resolve(id === 1 ? profileOf("Loja da Ana") : null),
    });
    render(<App />);
    await openProfile("loja");
    expect(await screen.findByText("Gerar de novo substitui o perfil guardado.")).toBeInTheDocument();
    await openProfile("site");
    expect(await screen.findByText("Este projeto ainda não tem perfil.")).toBeInTheDocument();
    expect(screen.queryByText("Loja da Ana")).not.toBeInTheDocument();
    expect(screen.queryByText("Gerar de novo substitui o perfil guardado.")).not.toBeInTheDocument();
  });

  it("a resposta atrasada de um projeto não aparece no outro", async () => {
    const late = pending();
    route({ load_profile: ({ id }) => (id === 1 ? late.promise : Promise.resolve(null)) });
    render(<App />);
    await openProfile("loja");
    await openProfile("site");
    await screen.findByText("Este projeto ainda não tem perfil.");
    await act(async () => late.resolve(profileOf("Loja da Ana")));
    expect(screen.queryByText("Loja da Ana")).not.toBeInTheDocument();
    expect(screen.getByText("Este projeto ainda não tem perfil.")).toBeInTheDocument();
  });

  it("remover o projeto aberto fecha o painel antes de a remoção responder", async () => {
    route({ remove_project: () => pending().promise });
    render(<App />);
    await openProfile();
    expect(panel()).toBeInTheDocument();
    await userEvent.click(button("Remover loja"));
    expect(screen.queryByRole("region", { name: "Perfil de loja" })).not.toBeInTheDocument();
  });
});

const EDIT_CONFLICT =
  "o perfil salvo mudou: nada foi gravado; copie o que quiser manter e clique em Cancelar para ver o atual";

const editor = (label: string) => screen.getByLabelText(label) as HTMLTextAreaElement;
const basis = (label: string) => screen.getByLabelText(`Selo de ${label}`) as HTMLSelectElement;

async function openEditor(handlers: Record<string, Handler> = {}) {
  route({ load_profile: () => Promise.resolve(profileOf("Loja da Ana")), ...handlers });
  render(<App />);
  await openProfile();
  await loaded();
  await userEvent.click(await screen.findByRole("button", { name: "Editar" }));
}

async function rewrite(label: string, value: string) {
  await userEvent.clear(editor(label));
  await userEvent.type(editor(label), value);
}

/** O perfil que foi ao Rust no último salvamento. */
function sentProfile() {
  return (calls("save_profile").at(-1)![1] as { profile: ReturnType<typeof profileOf> }).profile;
}

describe("editar o perfil", () => {
  it("cada texto vira um campo, com o selo atual", async () => {
    await openEditor();
    expect(editor("Nome do produto").value).toBe("Loja da Ana");
    expect(basis("Nome do produto").value).toBe("confirmed");
    expect(editor("Casos de uso 2").value).toBe("caso dois");
    expect(basis("Casos de uso 2").value).toBe("inferred");
    expect(basis("Descrição detalhada").value).toBe("assumption");
    expect(screen.queryByRole("button", { name: "Editar" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Remover Nome do produto" })).not.toBeInTheDocument();
    expect(button("Remover Casos de uso 1")).toBeEnabled();
  });

  it("salvar manda o perfil novo e o que a tela leu, e mostra o que foi gravado", async () => {
    await openEditor({ save_profile: () => Promise.resolve(null) });
    await rewrite("Nome do produto", "Loja nova");
    await userEvent.selectOptions(basis("Descrição curta"), "confirmed");
    await userEvent.click(button("Salvar"));
    const expected = profileOf("Loja da Ana");
    const next = profileOf("Loja nova");
    next.identity.short_description = s("curta", "confirmed");
    expect(calls("save_profile")).toEqual([["save_profile", { id: 1, profile: next, expected }]]);
    expect(await screen.findByText("Loja nova")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Salvar" })).not.toBeInTheDocument();
    expect(button("Editar")).toBeEnabled();
  });

  it("editar acima do teto de 1 MiB avisa, desabilita Salvar e não grava", async () => {
    const profile = profileWithJsonBytes(MAX_BYTES);
    await openEditor({ load_profile: () => Promise.resolve(profile) });
    expect(button("Salvar")).toBeEnabled();
    expect(screen.queryByText(TOO_LARGE)).not.toBeInTheDocument();
    const text = editor("Descrição detalhada");
    fireEvent.change(text, { target: { value: `${text.value}x` } });
    expect(await screen.findByText(TOO_LARGE)).toBeInTheDocument();
    expect(button("Salvar")).toBeDisabled();
    expect(button("Cancelar")).toBeEnabled();
    await userEvent.click(button("Salvar"));
    expect(calls("save_profile")).toEqual([]);
  });

  it("acima do teto, o aviso do teto vem antes do campo vazio", async () => {
    await openEditor({ load_profile: () => Promise.resolve(asciiProfile("Loja da Ana")) });
    fireEvent.change(editor("Nome do produto"), { target: { value: "" } });
    expect(
      screen.getByText("perfil inválido (identity.product_name): texto vazio"),
    ).toBeInTheDocument();
    fireEvent.change(editor("Descrição detalhada"), { target: { value: "x".repeat(MAX_BYTES) } });
    expect(await screen.findByText(TOO_LARGE)).toBeInTheDocument();
    expect(
      screen.queryByText("perfil inválido (identity.product_name): texto vazio"),
    ).not.toBeInTheDocument();
    expect(button("Salvar")).toBeDisabled();
  });

  it("item novo nasce vazio e como suposição, e vai no salvamento", async () => {
    await openEditor({ save_profile: () => Promise.resolve(null) });
    await userEvent.click(button("Adicionar em Casos de uso"));
    expect(editor("Casos de uso 3").value).toBe("");
    expect(basis("Casos de uso 3").value).toBe("assumption");
    await userEvent.type(editor("Casos de uso 3"), "caso três");
    await userEvent.click(button("Salvar"));
    expect(sentProfile().problem_and_solution.main_use_cases).toEqual([
      s("caso um"),
      s("caso dois", "inferred"),
      s("caso três", "assumption"),
    ]);
  });

  it("remover o item do meio salva os outros dois", async () => {
    await openEditor({ save_profile: () => Promise.resolve(null) });
    await userEvent.click(button("Adicionar em Casos de uso"));
    await userEvent.type(editor("Casos de uso 3"), "caso três");
    await userEvent.click(button("Remover Casos de uso 2"));
    await userEvent.click(button("Salvar"));
    expect(sentProfile().problem_and_solution.main_use_cases).toEqual([
      s("caso um"),
      s("caso três", "assumption"),
    ]);
  });

  it.each([
    ["Nome do produto", "identity.product_name"],
    ["Casos de uso 1", "problem_and_solution.main_use_cases[0]"],
  ])("%s só com espaços impede salvar e avisa", async (label, path) => {
    await openEditor();
    expect(button("Salvar")).toBeEnabled();
    expect(screen.queryByText(/perfil inválido/)).not.toBeInTheDocument();
    await rewrite(label, "   ");
    expect(button("Salvar")).toBeDisabled();
    expect(screen.getByText(`perfil inválido (${path}): texto vazio`)).toBeInTheDocument();
  });

  it.each([
    ["Nome do produto", "identity.product_name"],
    ["Casos de uso 1", "problem_and_solution.main_use_cases[0]"],
    ["Casos de uso 2", "problem_and_solution.main_use_cases[1]"],
  ])("%s só com U+0085 impede salvar e nomeia a chave", async (label, path) => {
    await openEditor();
    expect(button("Salvar")).toBeEnabled();
    expect(screen.queryByText(/perfil inválido/)).not.toBeInTheDocument();
    fireEvent.change(editor(label), { target: { value: "\u0085" } });
    expect(button("Salvar")).toBeDisabled();
    expect(screen.getByText(`perfil inválido (${path}): texto vazio`)).toBeInTheDocument();
  });

  it.each([
    ["Nome do produto", "identity.product_name"],
    ["Casos de uso 1", "problem_and_solution.main_use_cases[0]"],
    ["Casos de uso 2", "problem_and_solution.main_use_cases[1]"],
  ])("%s com NUL impede salvar e nomeia a chave", async (label, path) => {
    await openEditor();
    fireEvent.change(editor(label), { target: { value: "loja\u0000x" } });
    expect(button("Salvar")).toBeDisabled();
    expect(screen.getByText(`perfil inválido (${path}): contém caractere inválido`)).toBeInTheDocument();
  });

  it("U+FEFF não conta como vazio (o trim do Rust não o tira)", async () => {
    await openEditor();
    fireEvent.change(editor("Nome do produto"), { target: { value: "\uFEFF" } });
    expect(button("Salvar")).toBeEnabled();
    expect(screen.queryByText(/perfil inválido/)).not.toBeInTheDocument();
  });

  it("texto com espaços nas bordas continua salvável", async () => {
    await openEditor();
    fireEvent.change(editor("Nome do produto"), { target: { value: "  conteúdo  " } });
    expect(button("Salvar")).toBeEnabled();
    expect(screen.queryByText(/perfil inválido/)).not.toBeInTheDocument();
  });

  it.each([
    ["Descrição curta", "Nome do produto"],
    ["Público-alvo", "Nome do produto"],
  ])("com dois campos inválidos (%s e %s), avisa o primeiro na ordem do Rust", async (first, second) => {
    await openEditor();
    fireEvent.change(editor(first), { target: { value: "   " } });
    fireEvent.change(editor(second), { target: { value: "a\u0000b" } });
    expect(button("Salvar")).toBeDisabled();
    expect(
      screen.getByText("perfil inválido (identity.product_name): contém caractere inválido"),
    ).toBeInTheDocument();
  });

  it("a recusa do Rust aparece e o que foi digitado fica, até cancelar", async () => {
    await openEditor({ save_profile: failing(EDIT_CONFLICT) });
    await rewrite("Nome do produto", "Loja nova");
    await userEvent.click(button("Salvar"));
    expect(await screen.findByText(EDIT_CONFLICT)).toBeInTheDocument();
    expect(editor("Nome do produto").value).toBe("Loja nova");
    expect(button("Salvar")).toBeEnabled();
    await userEvent.click(button("Cancelar"));
    expect(screen.queryByText(EDIT_CONFLICT)).not.toBeInTheDocument();
    await userEvent.click(button("Editar"));
    expect(screen.queryByText(EDIT_CONFLICT)).not.toBeInTheDocument();
  });

  it("uma nova tentativa tira o aviso da anterior", async () => {
    await openEditor({ save_profile: inOrder(failing(EDIT_CONFLICT), pending().promise) });
    await userEvent.click(button("Salvar"));
    await screen.findByText(EDIT_CONFLICT);
    await userEvent.click(button("Salvar"));
    expect(screen.queryByText(EDIT_CONFLICT)).not.toBeInTheDocument();
  });

  it("salvar o provedor não apaga o aviso do salvamento recusado", async () => {
    await openEditor({
      save_profile: failing(EDIT_CONFLICT),
      save_provider: () => Promise.resolve(null),
    });
    await userEvent.click(button("Salvar"));
    await screen.findByText(EDIT_CONFLICT);
    await userEvent.click(button("Salvar provedor"));
    await waitFor(() => expect(calls("get_provider").length).toBeGreaterThan(1));
    await waitFor(() => expect(button("Salvar provedor")).toBeEnabled());
    expect(screen.getByText(EDIT_CONFLICT)).toBeInTheDocument();
  });

  it("cancelar volta ao salvo, relido", async () => {
    await openEditor({
      load_profile: inOrder(
        Promise.resolve(profileOf("Loja da Ana")),
        Promise.resolve(profileOf("Loja de outra janela")),
      ),
    });
    await rewrite("Nome do produto", "rascunho");
    await userEvent.click(button("Cancelar"));
    expect(await screen.findByText("Loja de outra janela")).toBeInTheDocument();
    expect(screen.queryByText("rascunho")).not.toBeInTheDocument();
    expect(calls("save_profile")).toEqual([]);
  });

  it("cancelar não deixa editar o perfil velho enquanto relê", async () => {
    const reread = pending();
    await openEditor({
      load_profile: inOrder(Promise.resolve(profileOf("Loja da Ana")), reread.promise),
    });
    await userEvent.click(button("Cancelar"));
    expect(screen.queryByRole("button", { name: "Editar" })).not.toBeInTheDocument();
    expect(screen.queryByText("Loja da Ana")).not.toBeInTheDocument();
    await act(async () => reread.resolve(profileOf("Loja de outra janela")));
    expect(screen.getByText("Loja de outra janela")).toBeInTheDocument();
    expect(button("Editar")).toBeEnabled();
  });

  it("cancelar com a releitura falhando mostra o erro e não o perfil velho", async () => {
    const unreadable = "o perfil do produto não está no formato esperado";
    await openEditor({
      load_profile: inOrder(Promise.resolve(profileOf("Loja da Ana")), failing(unreadable)),
    });
    await userEvent.click(button("Cancelar"));
    expect(await screen.findByText(unreadable)).toBeInTheDocument();
    expect(screen.queryByText("Loja da Ana")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Editar" })).not.toBeInTheDocument();
  });

  it("enquanto o Perfil relê, não dá para editar", async () => {
    const reread = pending();
    route({ load_profile: inOrder(Promise.resolve(profileOf("Loja da Ana")), reread.promise) });
    render(<App />);
    await openProfile();
    const edit = await screen.findByRole("button", { name: "Editar" });
    expect(edit).toBeEnabled();
    await openProfile();
    expect(edit).toBeDisabled();
    await act(async () => reread.resolve(profileOf("Loja da Ana")));
    expect(edit).toBeEnabled();
  });

  it("a resposta de uma releitura vencida não libera Editar", async () => {
    const first = pending();
    const second = pending();
    route({
      load_profile: inOrder(Promise.resolve(profileOf("Loja da Ana")), first.promise, second.promise),
    });
    render(<App />);
    await openProfile();
    const edit = await screen.findByRole("button", { name: "Editar" });
    await openProfile();
    await openProfile();
    await act(async () => first.resolve(profileOf("Loja velha")));
    expect(edit).toBeDisabled();
    await act(async () => second.resolve(profileOf("Loja da Ana")));
    expect(edit).toBeEnabled();
  });

  it("uma geração que passa à frente da releitura libera Editar", async () => {
    route({
      load_profile: inOrder(Promise.resolve(profileOf("Loja da Ana")), pending().promise),
      generate_profile: () => Promise.resolve(profileOf("Loja gerada")),
    });
    render(<App />);
    await openProfile();
    await loaded();
    await screen.findByRole("button", { name: "Editar" });
    await openProfile();
    await userEvent.click(button("Ver o que será enviado"));
    await userEvent.click(await screen.findByRole("button", { name: "Enviar" }));
    expect(await screen.findByText("Loja gerada")).toBeInTheDocument();
    expect(button("Editar")).toBeEnabled();
  });

  it("com rascunho aberto: Perfil, Remover deste e a prévia ficam travados", async () => {
    route({ load_profile: () => Promise.resolve(profileOf("Loja da Ana")) });
    render(<App />);
    await openProfile();
    await loaded();
    const edit = await screen.findByRole("button", { name: "Editar" });
    const locked = ["Perfil de loja", "Perfil de site", "Remover loja", "Ver o que será enviado"];
    for (const name of locked) expect(button(name)).toBeEnabled();
    await userEvent.click(edit);
    for (const name of locked) expect(button(name)).toBeDisabled();
    expect(button("Remover site")).toBeEnabled();
  });

  it.each(["Salvar", "Cancelar"])("%s destrava", async (name) => {
    await openEditor({ save_profile: () => Promise.resolve(null) });
    expect(button("Perfil de site")).toBeDisabled();
    await userEvent.click(button(name));
    await waitFor(() => expect(button("Perfil de site")).toBeEnabled());
    expect(button("Remover loja")).toBeEnabled();
    expect(button("Ver o que será enviado")).toBeEnabled();
  });

  it("com o salvamento em voo, só Cancelar responde", async () => {
    await openEditor({ save_profile: () => pending().promise });
    await userEvent.click(button("Salvar"));
    expect(button("Salvar")).toBeDisabled();
    expect(editor("Nome do produto")).toBeDisabled();
    expect(button("Adicionar em Casos de uso")).toBeDisabled();
    expect(button("Cancelar")).toBeEnabled();
    expect(button("Ver o que será enviado")).toBeDisabled();
    await userEvent.click(button("Cancelar"));
    expect(button("Ver o que será enviado")).toBeDisabled();
    expect(button("Editar")).toBeDisabled();
  });

  it("cancelar em voo e a gravação dar certo mostra o gravado, mesmo com a releitura atrasada", async () => {
    const save = pending();
    const reread = pending();
    await openEditor({
      load_profile: inOrder(Promise.resolve(profileOf("Loja da Ana")), reread.promise),
      save_profile: () => save.promise,
    });
    await rewrite("Nome do produto", "Loja nova");
    await userEvent.click(button("Salvar"));
    await userEvent.click(button("Cancelar"));
    // Cancelar no mesmo painel relê na hora, sem esperar o save em voo.
    expect(calls("load_profile")).toHaveLength(2);
    await act(async () => save.resolve(null));
    await act(async () => reread.resolve(profileOf("Loja da Ana")));
    expect(screen.getByText("Loja nova")).toBeInTheDocument();
    expect(screen.queryByText("Loja da Ana")).not.toBeInTheDocument();
  });

  it("cancelar em voo e a gravação falhar não mostra o aviso", async () => {
    const save = pending();
    await openEditor({ save_profile: () => save.promise });
    await userEvent.click(button("Salvar"));
    await userEvent.click(button("Cancelar"));
    await act(async () => save.reject(EDIT_CONFLICT));
    expect(screen.queryByText(EDIT_CONFLICT)).not.toBeInTheDocument();
    expect(button("Editar")).toBeEnabled();
  });

  it("cancelar com salvamento em voo e voltar depois de outro projeto espera o gravado", async () => {
    const save = pending();
    let saved = false;
    route({
      load_profile: (args: { id: number }) =>
        Promise.resolve(
          args.id === SITE.id
            ? profileOf("Site do Beto")
            : profileOf(saved ? "Loja nova" : "Loja da Ana"),
        ),
      save_profile: () => save.promise,
    });
    render(<App />);
    await openProfile();
    await loaded();
    await userEvent.click(await screen.findByRole("button", { name: "Editar" }));
    await rewrite("Nome do produto", "Loja nova");
    await userEvent.click(button("Salvar"));
    await userEvent.click(button("Cancelar"));
    await openProfile("site");
    expect(await screen.findByText("Site do Beto")).toBeInTheDocument();
    await openProfile("loja");
    await act(async () => {});
    // A volta para a loja ainda não pode reler: o salvamento em voo precisa terminar antes.
    expect(calls("load_profile")).toHaveLength(3);
    saved = true;
    await act(async () => {
      save.resolve(null);
    });
    await waitFor(() => expect(calls("load_profile")).toHaveLength(4));
    expect(await screen.findByText("Loja nova")).toBeInTheDocument();
  });

  it("a geração que falha com um salvamento em voo não relê antes do gravado", async () => {
    const save = pending();
    let saved = false;
    route({
      load_profile: (args: { id: number }) =>
        Promise.resolve(
          args.id === SITE.id
            ? profileOf("Site do Beto")
            : profileOf(saved ? "Loja nova" : "Loja da Ana"),
        ),
      save_profile: () => save.promise,
      generate_profile: () => Promise.reject("o provedor recusou o pedido"),
    });
    render(<App />);
    await openProfile();
    await loaded();
    await userEvent.click(await screen.findByRole("button", { name: "Editar" }));
    await rewrite("Nome do produto", "Loja nova");
    await userEvent.click(button("Salvar"));
    await userEvent.click(button("Cancelar"));
    await openProfile("site");
    expect(await screen.findByText("Site do Beto")).toBeInTheDocument();
    await openProfile("loja");
    await userEvent.click(button("Ver o que será enviado"));
    await screen.findByText(SENTENCE);
    await userEvent.click(button("Enviar"));
    expect(await screen.findByText("o provedor recusou o pedido")).toBeInTheDocument();
    saved = true;
    await act(async () => {
      save.resolve(null);
    });
    expect(await screen.findByText("Loja nova")).toBeInTheDocument();
  });

  it("cancelar com salvamento em voo que falha e voltar depois de outro projeto relê o gravado", async () => {
    const save = pending();
    route({
      load_profile: (args: { id: number }) =>
        Promise.resolve(
          args.id === SITE.id ? profileOf("Site do Beto") : profileOf("Loja da Ana"),
        ),
      save_profile: () => save.promise,
    });
    render(<App />);
    await openProfile();
    await loaded();
    await userEvent.click(await screen.findByRole("button", { name: "Editar" }));
    await rewrite("Nome do produto", "Loja nova");
    await userEvent.click(button("Salvar"));
    await userEvent.click(button("Cancelar"));
    await openProfile("site");
    expect(await screen.findByText("Site do Beto")).toBeInTheDocument();
    await openProfile("loja");
    await act(async () => {});
    expect(calls("load_profile")).toHaveLength(3);
    await act(async () => {
      save.reject(new Error(EDIT_CONFLICT));
    });
    await waitFor(() => expect(calls("load_profile")).toHaveLength(4));
    expect(await screen.findByText("Loja da Ana")).toBeInTheDocument();
    expect(button("Editar")).toBeEnabled();
  });

  it("cancelar com salvamento em voo, remover que falha e reabrir o projeto espera o gravado", async () => {
    const save = pending();
    let saved = false;
    route({
      load_profile: () => Promise.resolve(profileOf(saved ? "Loja nova" : "Loja da Ana")),
      save_profile: () => save.promise,
      remove_project: () => Promise.reject("não foi possível remover"),
    });
    render(<App />);
    await openProfile();
    await loaded();
    await userEvent.click(await screen.findByRole("button", { name: "Editar" }));
    await rewrite("Nome do produto", "Loja nova");
    await userEvent.click(button("Salvar"));
    await userEvent.click(button("Cancelar"));
    await userEvent.click(button("Remover loja"));
    await waitFor(() => expect(button("Remover loja")).toBeEnabled());
    await openProfile();
    expect(panel()).toBeInTheDocument();
    await act(async () => {});
    // Cancelar releu na hora (2); o painel remontado ainda não pode reler: o salvamento em voo
    // precisa terminar antes.
    expect(calls("load_profile")).toHaveLength(2);
    saved = true;
    await act(async () => {
      save.resolve(null);
    });
    await waitFor(() => expect(calls("load_profile")).toHaveLength(3));
    expect(await screen.findByText("Loja nova")).toBeInTheDocument();
  });

  it("entrar na edição descarta a confirmação aberta", async () => {
    route({ load_profile: () => Promise.resolve(profileOf("Loja da Ana")) });
    render(<App />);
    await openPreview();
    expect(button("Enviar")).toBeInTheDocument();
    await userEvent.click(button("Editar"));
    expect(screen.queryByRole("button", { name: "Enviar" })).not.toBeInTheDocument();
  });

  it.each(["preview_profile", "generate_profile"])("com %s em voo não dá para editar", async (command) => {
    route({
      load_profile: () => Promise.resolve(profileOf("Loja da Ana")),
      [command]: () => pending().promise,
    });
    render(<App />);
    await openProfile();
    await loaded();
    const edit = await screen.findByRole("button", { name: "Editar" });
    expect(edit).toBeEnabled();
    await userEvent.click(button("Ver o que será enviado"));
    if (command === "generate_profile") {
      await userEvent.click(await screen.findByRole("button", { name: "Enviar" }));
    }
    expect(edit).toBeDisabled();
  });
});

const EXTRA_LINE = "Regenerar só a seção Público. O texto do seu perfil não é enviado.";
const WARNING = "Aceitar troca a seção inteira, inclusive o que você editou nela.";
const REPLACES = "Gerar de novo substitui o perfil guardado.";
const AUDIENCE = {
  target_audience: s("alvo novo", "inferred"),
  customer_profiles: [s("cliente novo", "assumption")],
  user_pain_points: [] as ReturnType<typeof s>[],
};

/** Seção ASCII que, somada a `base`, deixa o JSON compacto do perfil com `bytes` bytes. */
function audienceWithCombinedBytes(base: ReturnType<typeof profileOf>, bytes: number) {
  const audience = {
    target_audience: s("", "inferred"),
    customer_profiles: [s("cliente novo", "assumption")],
    user_pain_points: [] as ReturnType<typeof s>[],
  };
  const combined = { ...base, audience };
  audience.target_audience.text = "x".repeat(bytes - JSON.stringify(combined).length);
  expect(JSON.stringify(combined).length).toBe(bytes);
  return audience;
}

const proposal = () => screen.getByRole("region", { name: "Proposta de Público" });
const noProposal = () => screen.queryByRole("region", { name: "Proposta de Público" });

async function openRegeneration(handlers: Record<string, Handler> = {}) {
  route({
    load_profile: () => Promise.resolve(profileOf("Loja da Ana")),
    regenerate_section: () => Promise.resolve(AUDIENCE),
    ...handlers,
  });
  render(<App />);
  await openProfile();
  await loaded();
}

async function askAudience() {
  await userEvent.click(await screen.findByRole("button", { name: "Regenerar Público" }));
  await screen.findByText(EXTRA_LINE);
}

async function receiveProposal(handlers: Record<string, Handler> = {}) {
  await openRegeneration(handlers);
  await askAudience();
  await userEvent.click(button("Enviar"));
  await screen.findByRole("region", { name: "Proposta de Público" });
}

describe("regenerar uma seção", () => {
  it.each([
    ["Identidade", "identity"],
    ["Problema e solução", "problem_and_solution"],
    ["Funcionalidades", "features"],
    ["Público", "audience"],
    ["Posicionamento", "positioning"],
    ["Recomendações de marketing", "marketing_recommendations"],
  ] as const)("%s pede a própria seção", async (label, section) => {
    await openRegeneration({ regenerate_section: () => pending().promise });
    await userEvent.click(await screen.findByRole("button", { name: `Regenerar ${label}` }));
    await userEvent.click(await screen.findByRole("button", { name: "Enviar" }));
    expect(calls("regenerate_section")).toEqual([
      ["regenerate_section", { id: 1, section, limits: {}, token: "t1", expected: CONFIG }],
    ]);
  });

  it("mostra o que vai sair, o destino e a linha da seção, sem enviar", async () => {
    await openRegeneration();
    await askAudience();
    expect(screen.getByText(SENTENCE)).toBeInTheDocument();
    expect(screen.getByText("README.md (120 B)")).toBeInTheDocument();
    expect(calls("regenerate_section")).toEqual([]);
    expect(calls("generate_profile")).toEqual([]);
  });

  it("a prévia do perfil inteiro não diz que é de uma seção", async () => {
    await openRegeneration();
    await askAudience();
    await userEvent.click(button("Ver o que será enviado"));
    await screen.findByText(SENTENCE);
    await waitFor(() => expect(screen.queryByText(EXTRA_LINE)).not.toBeInTheDocument());
  });

  it("a frase sobre substituir o perfil some enquanto a prévia da seção está aberta", async () => {
    await openRegeneration();
    expect(await screen.findByText(REPLACES)).toBeInTheDocument();
    await askAudience();
    expect(screen.queryByText(REPLACES)).not.toBeInTheDocument();
    await userEvent.click(button("Cancelar"));
    expect(screen.getByText(REPLACES)).toBeInTheDocument();
  });

  it("mostra a seção como estava e a proposta, com o aviso, sem gravar", async () => {
    await receiveProposal();
    const before = within(proposal()).getByRole("group", { name: "Antes" });
    const after = within(proposal()).getByRole("group", { name: "Proposta" });
    expect(within(before).getByText("alvo")).toBeInTheDocument();
    expect(within(before).queryByText("alvo novo")).not.toBeInTheDocument();
    expect(within(after).getByText("alvo novo")).toBeInTheDocument();
    expect(within(proposal()).getByText(WARNING)).toBeInTheDocument();
    expect(screen.queryByText("Loja da Ana")).not.toBeInTheDocument();
    expect(calls("save_profile")).toEqual([]);
    expect(calls("generate_profile")).toEqual([]);
  });

  it("proposta que somada ao perfil passa de 1 MiB avisa, desabilita Aceitar e não grava", async () => {
    const base = asciiProfile("Loja da Ana");
    const audience = audienceWithCombinedBytes(base, MAX_BYTES + 1);
    route({
      load_profile: () => Promise.resolve(base),
      regenerate_section: () => Promise.resolve(audience),
    });
    render(<App />);
    await openProfile();
    await loaded();
    await askAudience();
    await userEvent.click(button("Enviar"));
    await screen.findByRole("region", { name: "Proposta de Público" });
    expect(screen.getByText(TOO_LARGE)).toBeInTheDocument();
    expect(button("Aceitar")).toBeDisabled();
    expect(button("Cancelar")).toBeEnabled();
    await userEvent.click(button("Aceitar"));
    expect(calls("save_profile")).toEqual([]);
    await userEvent.click(button("Cancelar"));
    expect(await screen.findByText("Loja da Ana")).toBeInTheDocument();
  });

  it("aceitar grava a seção nova e mantém as outras, contra o perfil que estava na tela", async () => {
    await receiveProposal({ save_profile: () => Promise.resolve(null) });
    await userEvent.click(button("Aceitar"));
    const expected = profileOf("Loja da Ana");
    const profile = { ...expected, audience: AUDIENCE };
    expect(calls("save_profile")).toEqual([["save_profile", { id: 1, profile, expected }]]);
    expect(await screen.findByText("alvo novo")).toBeInTheDocument();
    expect(screen.getByText("Loja da Ana")).toBeInTheDocument();
    expect(noProposal()).not.toBeInTheDocument();
  });

  it("cancelar a proposta não grava e relê o perfil", async () => {
    await receiveProposal();
    const before = calls("load_profile").length;
    await userEvent.click(button("Cancelar"));
    expect(await screen.findByText("Loja da Ana")).toBeInTheDocument();
    expect(noProposal()).not.toBeInTheDocument();
    expect(calls("load_profile").length).toBe(before + 1);
    expect(calls("save_profile")).toEqual([]);
  });

  it("o conflito aparece e a proposta fica; a proposta seguinte não herda o aviso", async () => {
    await receiveProposal({ save_profile: failing(EDIT_CONFLICT) });
    await userEvent.click(button("Aceitar"));
    expect(await screen.findByText(EDIT_CONFLICT)).toBeInTheDocument();
    expect(proposal()).toBeInTheDocument();
    await userEvent.click(button("Cancelar"));
    expect(screen.queryByText(EDIT_CONFLICT)).not.toBeInTheDocument();
    await askAudience();
    await userEvent.click(button("Enviar"));
    await screen.findByRole("region", { name: "Proposta de Público" });
    expect(screen.queryByText(EDIT_CONFLICT)).not.toBeInTheDocument();
  });

  it("um aviso de gravação que chegou depois do cancelar não aparece na proposta seguinte", async () => {
    const save = pending();
    await receiveProposal({ save_profile: () => save.promise });
    await userEvent.click(button("Aceitar"));
    await userEvent.click(button("Cancelar"));
    await act(async () => save.reject(EDIT_CONFLICT));
    await askAudience();
    await userEvent.click(button("Enviar"));
    await screen.findByRole("region", { name: "Proposta de Público" });
    expect(screen.queryByText(EDIT_CONFLICT)).not.toBeInTheDocument();
  });

  it("com a proposta aberta: trava Perfil e Remover, não a saída; aceitar trava enquanto grava", async () => {
    await receiveProposal({ save_profile: () => pending().promise });
    expect(button("Perfil de loja")).toBeDisabled();
    expect(button("Perfil de site")).toBeDisabled();
    expect(button("Remover loja")).toBeDisabled();
    expect(button("Remover site")).toBeEnabled();
    expect(button("Ver o que será enviado")).toBeDisabled();
    expect(button("Cancelar")).toBeEnabled();
    expect(button("Aceitar")).toBeEnabled();
    await userEvent.click(button("Aceitar"));
    expect(button("Aceitar")).toBeDisabled();
    expect(button("Cancelar")).toBeEnabled();
  });

  it("a recusa do envio aparece e não há proposta", async () => {
    await openRegeneration({ regenerate_section: failing(CHANGED) });
    await askAudience();
    await userEvent.click(button("Enviar"));
    expect(await screen.findByText(CHANGED)).toBeInTheDocument();
    expect(noProposal()).not.toBeInTheDocument();
    expect(screen.getByText("Loja da Ana")).toBeInTheDocument();
    // A regeneração não grava nada: a recusa dela não relê o perfil.
    expect(calls("load_profile")).toHaveLength(1);
  });

  it("enquanto relê o perfil não dá para regenerar nem enviar", async () => {
    await openRegeneration({
      load_profile: inOrder(Promise.resolve(profileOf("Loja da Ana")), pending().promise),
    });
    await askAudience();
    expect(button("Enviar")).toBeEnabled();
    await userEvent.click(button("Perfil de loja"));
    await waitFor(() => expect(button("Regenerar Público")).toBeDisabled());
    expect(button("Enviar")).toBeDisabled();
  });

  it("depois de uma leitura que falhou não dá para regenerar", async () => {
    await openRegeneration({
      load_profile: inOrder(
        Promise.resolve(profileOf("Loja da Ana")),
        failing("o perfil não pôde ser lido"),
      ),
    });
    expect(await screen.findByRole("button", { name: "Regenerar Público" })).toBeEnabled();
    await userEvent.click(button("Perfil de loja"));
    await screen.findByText("o perfil não pôde ser lido");
    expect(button("Regenerar Público")).toBeDisabled();
  });

  it("com a prévia aberta, uma releitura que falhou trava o envio", async () => {
    await openRegeneration({
      load_profile: inOrder(
        Promise.resolve(profileOf("Loja da Ana")),
        failing("o perfil não pôde ser lido"),
      ),
    });
    await askAudience();
    expect(button("Enviar")).toBeEnabled();
    await userEvent.click(button("Perfil de loja"));
    await screen.findByText("o perfil não pôde ser lido");
    expect(button("Enviar")).toBeDisabled();
  });

  it("com a prévia aberta, um perfil que sumiu trava o envio", async () => {
    await openRegeneration({
      load_profile: inOrder(Promise.resolve(profileOf("Loja da Ana")), Promise.resolve(null)),
    });
    await askAudience();
    expect(button("Enviar")).toBeEnabled();
    await userEvent.click(button("Perfil de loja"));
    await screen.findByText("Este projeto ainda não tem perfil.");
    expect(button("Enviar")).toBeDisabled();
  });

  it("com o provedor digitado diferente do salvo não dá para regenerar", async () => {
    await openRegeneration();
    const regenerate = await screen.findByRole("button", { name: "Regenerar Público" });
    expect(regenerate).toBeEnabled();
    await retype("endereço", "https://digitado.exemplo/v1");
    expect(regenerate).toBeDisabled();
  });

  it.each([
    ["open_project", "Abrir loja"],
    ["preview_profile", "Ver o que será enviado"],
  ])("com %s em voo não dá para regenerar", async (command, trigger) => {
    await openRegeneration({ [command]: () => pending().promise });
    const regenerate = await screen.findByRole("button", { name: "Regenerar Público" });
    expect(regenerate).toBeEnabled();
    await userEvent.click(button(trigger));
    expect(calls(command)).toHaveLength(1);
    expect(regenerate).toBeDisabled();
  });

  it("com um aceite ainda em voo depois do cancelar não dá para regenerar", async () => {
    const save = pending();
    await receiveProposal({ save_profile: () => save.promise });
    await userEvent.click(button("Aceitar"));
    await userEvent.click(button("Cancelar"));
    expect(await screen.findByRole("button", { name: "Regenerar Público" })).toBeDisabled();
    await act(async () => save.resolve(null));
    expect(button("Regenerar Público")).toBeEnabled();
  });

  it.each(["preview_profile", "regenerate_section"])(
    "a recusa de %s recebe o foco, para a tela rolar até ela",
    async (command) => {
      await openRegeneration({ [command]: failing(CHANGED) });
      await userEvent.click(await screen.findByRole("button", { name: "Regenerar Público" }));
      if (command === "regenerate_section") {
        await userEvent.click(await screen.findByRole("button", { name: "Enviar" }));
      }
      const refusal = await screen.findByText(CHANGED);
      expect(document.activeElement).toBe(refusal);
    },
  );

  // O teto inválido é recusado antes de qualquer espera: o aviso não sai da tela entre um clique
  // e o outro.
  it("a mesma recusa, repetida, recebe o foco de novo", async () => {
    const invalid = "teto inválido (max_permitted_files): precisa ser um inteiro maior que zero";
    await openRegeneration();
    await userEvent.type(field("max_permitted_files"), "0");
    const regenerate = await screen.findByRole("button", { name: "Regenerar Público" });
    await userEvent.click(regenerate);
    expect(document.activeElement).toBe(screen.getByText(invalid));
    await userEvent.click(regenerate);
    expect(document.activeElement).toBe(screen.getByText(invalid));
  });

  it.each(["preview_profile", "generate_profile"])(
    "a recusa de %s no perfil inteiro não recebe o foco",
    async (command) => {
      await openRegeneration({ [command]: failing(CHANGED) });
      await userEvent.click(button("Ver o que será enviado"));
      if (command === "generate_profile") {
        await userEvent.click(await screen.findByRole("button", { name: "Enviar" }));
      }
      const refusal = await screen.findByText(CHANGED);
      expect(document.activeElement).not.toBe(refusal);
    },
  );

  it("a prévia e a proposta recebem o foco, para a tela rolar até elas", async () => {
    await openRegeneration();
    await askAudience();
    expect(document.activeElement).not.toBe(document.body);
    expect(document.activeElement).toContainElement(screen.getByText(EXTRA_LINE));
    await userEvent.click(button("Enviar"));
    await screen.findByRole("region", { name: "Proposta de Público" });
    expect(document.activeElement).toBe(proposal());
  });

  it("a prévia de uma seção não tira o foco de quem está digitando num teto", async () => {
    const preview = pending();
    await openRegeneration({ preview_profile: () => preview.promise });
    await userEvent.click(await screen.findByRole("button", { name: "Regenerar Público" }));
    const limit = field("max_entries");
    await userEvent.type(limit, "5");
    await act(async () => {
      preview.resolve(PREVIEW);
    });
    expect(await screen.findByText(EXTRA_LINE)).toBeInTheDocument();
    expect(document.activeElement).toBe(limit);
    await userEvent.keyboard("0");
    expect(limit.value).toBe("50");
  });

  it("a recusa de uma seção não tira o foco de quem está digitando a chave", async () => {
    const refuse = pending();
    await openRegeneration({ preview_profile: () => refuse.promise });
    await userEvent.click(await screen.findByRole("button", { name: "Regenerar Público" }));
    const key = field("chave de API");
    await userEvent.type(key, "sk-se");
    await act(async () => {
      refuse.reject(CHANGED);
    });
    expect(await screen.findByText(CHANGED)).toBeInTheDocument();
    expect(document.activeElement).toBe(key);
    await userEvent.keyboard("gredo");
    expect(key.value).toBe("sk-segredo");
  });

  it("a proposta não tira o foco de quem está escolhendo o tipo do provedor", async () => {
    const regen = pending();
    await openRegeneration({ regenerate_section: () => regen.promise });
    await askAudience();
    await userEvent.click(button("Enviar"));
    const type = screen.getByLabelText("tipo") as HTMLSelectElement;
    await userEvent.selectOptions(type, "ollama");
    type.focus();
    expect(document.activeElement).toBe(type);
    await act(async () => {
      regen.resolve(AUDIENCE);
    });
    expect(await screen.findByRole("region", { name: "Proposta de Público" })).toBeInTheDocument();
    expect(document.activeElement).toBe(type);
    expect(type.value).toBe("ollama");
  });
});
