import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

// O mock prova a TELA ("se o Rust responder X, a tela mostra Y"), não a ponte: que o `invoke` real
// chegue ao `import_folder` só o `tests/acl.rs` (lado Rust) e o `cargo tauri dev` provam.
const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

import { App } from "./App";
import { FIELDS } from "./limits";

const BUTTON = "Escolher pasta e varrer";
const invalid = (name: string) => `teto inválido (${name}): precisa ser um inteiro maior que zero`;
const EMPTY_LIST = { projects: [], notice: null, removed: false };

type Handler = (args: unknown) => unknown;

/** Responde por comando. `list_projects` sem manipulador devolve a lista vazia; comando sem manipulador falha. */
function route(handlers: Record<string, Handler>) {
  invoke.mockImplementation((cmd: string, args: unknown) => {
    const handler = handlers[cmd];
    if (handler) return handler(args);
    if (cmd === "list_projects") return Promise.resolve(EMPTY_LIST);
    return Promise.reject(new Error(`comando inesperado: ${cmd}`));
  });
}

/** Uma resposta do Rust à importação ou à abertura. */
function reply(text: string, kind = "listing", notice: string | null = null) {
  return { kind, text, notice };
}

/** Só as chamadas de um comando, em ordem. */
function calls(cmd: string): unknown[][] {
  return invoke.mock.calls.filter((call) => call[0] === cmd);
}

function result(container: HTMLElement): string {
  return container.querySelector("pre")?.textContent ?? "";
}

/** Uma promessa que o teste resolve ou rejeita quando quiser, para ver a tela durante a espera. */
function pending() {
  let resolve!: (value: unknown) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

beforeEach(() => {
  invoke.mockReset();
  route({});
});

describe("a tela de importar", () => {
  it("mostra os 12 campos de teto, cada um rotulado com o próprio nome, e o botão", () => {
    render(<App />);
    expect(FIELDS).toHaveLength(12);
    for (const name of FIELDS) {
      expect(screen.getByLabelText(name)).toHaveAttribute("type", "number");
    }
    expect(screen.getByRole("button", { name: BUTTON })).toBeEnabled();
  });

  it("todos em branco: chama import_folder com limites vazios e mostra o texto devolvido", async () => {
    const text = "raiz: /home/ana/loja\n== usuário ==\nREADME.md\tpermitido\t120";
    route({ import_folder: () => Promise.resolve(reply(text)) });
    const { container } = render(<App />);
    await userEvent.click(screen.getByRole("button", { name: BUTTON }));
    await waitFor(() => expect(result(container)).toBe(text));
    expect(calls("import_folder")).toEqual([["import_folder", { limits: {} }]]);
  });

  it("um teto digitado (5000 em max_entries) segue sozinho para o Rust", async () => {
    route({ import_folder: () => Promise.resolve(reply("ok")) });
    render(<App />);
    await userEvent.type(screen.getByLabelText("max_entries"), "5000");
    await userEvent.click(screen.getByRole("button", { name: BUTTON }));
    await waitFor(() => expect(calls("import_folder")).toHaveLength(1));
    expect(calls("import_folder")[0]).toEqual(["import_folder", { limits: { max_entries: 5000 } }]);
  });

  it("1.5, -1, 0 e 1e21 são recusados antes do invoke, com o texto de sempre e sem o valor digitado", async () => {
    const wrong: string[] = [];
    for (const typed of ["1.5", "-1", "0", "1e21"]) {
      invoke.mockReset();
      route({});
      const { container, unmount } = render(<App />);
      const input = screen.getByLabelText("max_entries");
      await userEvent.clear(input);
      await userEvent.type(input, typed);
      await userEvent.click(screen.getByRole("button", { name: BUTTON }));
      const shown = result(container);
      if (shown !== invalid("max_entries")) wrong.push(`${typed}: tela mostrou ${JSON.stringify(shown)}`);
      if (calls("import_folder").length !== 0) wrong.push(`${typed}: chamou o Rust`);
      if (screen.getByRole("button", { name: BUTTON }).hasAttribute("disabled")) {
        wrong.push(`${typed}: o botão ficou preso`);
      }
      unmount();
    }
    expect(wrong).toEqual([]);
  });

  it("texto que o campo numérico não aceita (badInput) é recusado, sem chamar o Rust", async () => {
    // O jsdom não implementa `validity.badInput`: o teste força a propriedade no campo.
    route({});
    const { container } = render(<App />);
    const input = screen.getByLabelText("max_depth");
    Object.defineProperty(input, "validity", { value: { badInput: true }, configurable: true });
    await userEvent.click(screen.getByRole("button", { name: BUTTON }));
    expect(result(container)).toBe("teto inválido (max_depth): digite só um número inteiro");
    expect(calls("import_folder")).toEqual([]);
  });

  it("enquanto a importação roda: botão desabilitado e aviso de espera; ao fim, o texto e o botão voltam", async () => {
    const call = pending();
    route({ import_folder: () => call.promise });
    const { container } = render(<App />);
    await userEvent.click(screen.getByRole("button", { name: BUTTON }));
    expect(screen.getByRole("button", { name: BUTTON })).toBeDisabled();
    expect(result(container)).toBe("aguardando a escolha da pasta...");
    await act(async () => {
      call.resolve(reply("pronto"));
    });
    expect(result(container)).toBe("pronto");
    expect(screen.getByRole("button", { name: BUTTON })).toBeEnabled();
  });

  it("se o invoke rejeitar (Error ou texto), a mensagem aparece e o botão volta", async () => {
    const wrong: string[] = [];
    for (const [reason, shown] of [
      [new Error("a importação falhou"), "a importação falhou"],
      ["a importação falhou (texto)", "a importação falhou (texto)"],
    ] as const) {
      invoke.mockReset();
      route({ import_folder: () => Promise.reject(reason) });
      const { container, unmount } = render(<App />);
      await userEvent.click(screen.getByRole("button", { name: BUTTON }));
      await waitFor(() => expect(result(container)).not.toBe("aguardando a escolha da pasta..."));
      if (result(container) !== shown) wrong.push(`mostrou ${JSON.stringify(result(container))}`);
      if (screen.getByRole("button", { name: BUTTON }).hasAttribute("disabled")) wrong.push("botão preso");
      unmount();
    }
    expect(wrong).toEqual([]);
  });

  it("cancelar o seletor mostra o texto devolvido e libera o botão", async () => {
    route({ import_folder: () => Promise.resolve(reply("nenhuma pasta escolhida", "cancelled")) });
    const { container } = render(<App />);
    await userEvent.click(screen.getByRole("button", { name: BUTTON }));
    await waitFor(() => expect(result(container)).toBe("nenhuma pasta escolhida"));
    expect(screen.getByRole("button", { name: BUTTON })).toBeEnabled();
  });

  it("um nome de arquivo hostil na resposta aparece como texto, nunca como elemento", async () => {
    const text = '<img src=x onerror="alert(1)"> e <script>alert(2)</script>‮';
    route({ import_folder: () => Promise.resolve(reply(text)) });
    const { container } = render(<App />);
    fireEvent.click(screen.getByRole("button", { name: BUTTON }));
    await waitFor(() => expect(result(container)).toBe(text));
    expect(container.querySelector("img")).toBeNull();
    expect(container.querySelector("script")).toBeNull();
  });
});

const LOJA = { id: 1, name: "loja", root: "/home/ana/loja" };
const SITE = { id: 2, name: "site", root: "/home/ana/site" };
const NOVO = { id: 3, name: "novo", root: "/home/ana/novo" };
const NOTICE_NOT_FOUND = "esse projeto já não estava no registro";
const listOf = (...projects: (typeof LOJA)[]) => ({ projects, notice: null, removed: false });
const removedOf = (...projects: (typeof LOJA)[]) => ({ ...listOf(...projects), removed: true });
const open = (name: string) => screen.getByRole("button", { name: `Abrir ${name}` });
const remove = (name: string) => screen.getByRole("button", { name: `Remover ${name}` });

describe("a lista de projetos registrados", () => {
  it("carrega a lista na montagem e mostra nome e raiz de cada projeto", async () => {
    route({ list_projects: () => Promise.resolve(listOf(LOJA, SITE)) });
    render(<App />);
    const list = await screen.findByRole("list", { name: "Projetos registrados" });
    expect(list).toHaveTextContent("loja");
    expect(list).toHaveTextContent("/home/ana/loja");
    expect(list).toHaveTextContent("site");
    expect(list).toHaveTextContent("/home/ana/site");
    expect(calls("list_projects")).toEqual([["list_projects"]]);
  });

  it("sem projetos, diz que não há nenhum registrado", async () => {
    render(<App />);
    expect(await screen.findByText("Nenhum projeto registrado ainda.")).toBeInTheDocument();
    expect(screen.queryByRole("list", { name: "Projetos registrados" })).toBeNull();
  });

  it("Abrir envia só o id e os tetos digitados, e mostra a listagem devolvida", async () => {
    route({
      list_projects: () => Promise.resolve(listOf(LOJA, SITE)),
      open_project: () => Promise.resolve(reply("raiz: /home/ana/site\nREADME.md")),
    });
    const { container } = render(<App />);
    await screen.findByRole("list", { name: "Projetos registrados" });
    await userEvent.type(screen.getByLabelText("max_entries"), "5000");
    await userEvent.click(open("site"));
    await waitFor(() => expect(result(container)).toBe("raiz: /home/ana/site\nREADME.md"));
    expect(calls("open_project")).toEqual([["open_project", { id: 2, limits: { max_entries: 5000 } }]]);
    expect(calls("import_folder")).toEqual([]);
  });

  it("Abrir com teto inválido é recusado antes do invoke, com o texto de sempre", async () => {
    route({ list_projects: () => Promise.resolve(listOf(LOJA)) });
    const { container } = render(<App />);
    await screen.findByRole("list", { name: "Projetos registrados" });
    await userEvent.type(screen.getByLabelText("max_depth"), "0");
    await userEvent.click(open("loja"));
    expect(result(container)).toBe(invalid("max_depth"));
    expect(calls("open_project")).toEqual([]);
  });

  it("uma pasta que sumiu mostra o texto do Rust e o projeto continua na lista", async () => {
    const text = "a raiz não pôde ser aberta como pasta (não existe, não é pasta ou sem acesso): /home/ana/loja";
    route({
      list_projects: () => Promise.resolve(listOf(LOJA)),
      open_project: () => Promise.resolve(reply(text, "root_unreadable")),
    });
    const { container } = render(<App />);
    await screen.findByRole("list", { name: "Projetos registrados" });
    await userEvent.click(open("loja"));
    await waitFor(() => expect(result(container)).toBe(text));
    expect(screen.getByRole("list", { name: "Projetos registrados" })).toHaveTextContent("loja");
    expect(open("loja")).toBeEnabled();
  });

  it("Remover envia só o id e troca a lista pela que o Rust devolveu", async () => {
    route({
      list_projects: () => Promise.resolve(listOf(LOJA, SITE)),
      remove_project: () => Promise.resolve(removedOf(SITE)),
    });
    render(<App />);
    await screen.findByRole("list", { name: "Projetos registrados" });
    await userEvent.click(remove("loja"));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Abrir loja" })).toBeNull());
    expect(open("site")).toBeInTheDocument();
    expect(calls("remove_project")).toEqual([["remove_project", { id: 1 }]]);
    expect(calls("list_projects")).toHaveLength(1);
  });

  it("uma releitura antiga não ressuscita o projeto removido", async () => {
    const stale = pending();
    let lists = 0;
    route({
      list_projects: () => {
        lists += 1;
        return lists === 1 ? Promise.resolve(listOf(LOJA, SITE)) : stale.promise;
      },
      import_folder: () => Promise.resolve(reply("ok")),
      remove_project: () => Promise.resolve(removedOf(SITE)),
    });
    render(<App />);
    await screen.findByRole("list", { name: "Projetos registrados" });
    await userEvent.click(screen.getByRole("button", { name: BUTTON }));
    await waitFor(() => expect(calls("list_projects")).toHaveLength(2));
    await userEvent.click(remove("loja"));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Abrir loja" })).toBeNull());
    await act(async () => {
      stale.resolve(listOf(LOJA, SITE));
    });
    expect(screen.queryByRole("button", { name: "Abrir loja" })).toBeNull();
    expect(open("site")).toBeInTheDocument();
  });

  it("um erro atrasado da releitura não apaga a lista atual", async () => {
    const stale = pending();
    let lists = 0;
    route({
      list_projects: () => {
        lists += 1;
        return lists === 1 ? Promise.resolve(listOf(LOJA, SITE)) : stale.promise;
      },
      import_folder: () => Promise.resolve(reply("ok")),
      remove_project: () => Promise.resolve(removedOf(SITE)),
    });
    render(<App />);
    await screen.findByRole("list", { name: "Projetos registrados" });
    await userEvent.click(screen.getByRole("button", { name: BUTTON }));
    await waitFor(() => expect(calls("list_projects")).toHaveLength(2));
    await userEvent.click(remove("loja"));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Abrir loja" })).toBeNull());
    await act(async () => {
      stale.reject(new Error("a leitura antiga falhou"));
    });
    expect(screen.queryByText("não foi possível ler a lista de projetos")).toBeNull();
    expect(open("site")).toBeInTheDocument();
  });

  it("uma resposta antiga do remover não apaga o projeto importado depois", async () => {
    const removal = pending();
    let lists = 0;
    route({
      list_projects: () => {
        lists += 1;
        return Promise.resolve(lists === 1 ? listOf(LOJA, SITE) : listOf(SITE, NOVO));
      },
      import_folder: () => Promise.resolve(reply("ok")),
      remove_project: () => removal.promise,
    });
    render(<App />);
    await screen.findByRole("list", { name: "Projetos registrados" });
    await userEvent.click(remove("loja"));
    await userEvent.click(screen.getByRole("button", { name: BUTTON }));
    await waitFor(() => expect(calls("import_folder")).toHaveLength(1));
    await act(async () => {});
    expect(calls("list_projects")).toHaveLength(1);
    await act(async () => {
      removal.resolve(removedOf(SITE));
    });
    await waitFor(() => expect(open("novo")).toBeInTheDocument());
    expect(screen.queryByRole("button", { name: "Abrir loja" })).toBeNull();
  });

  it("uma leitura iniciada durante a remoção espera o DELETE antes de ler", async () => {
    const removal = pending();
    let deleted = false;
    let lists = 0;
    route({
      list_projects: () => {
        lists += 1;
        if (lists === 1) return Promise.resolve(listOf(LOJA, SITE));
        // Retrato do registro quando a leitura chega ao Rust: antes de o DELETE commitar ainda
        // tem a loja; é esse retrato velho que virava a linha fantasma.
        return Promise.resolve(deleted ? listOf(SITE) : listOf(LOJA, SITE));
      },
      import_folder: () => Promise.resolve(reply("ok")),
      remove_project: () => removal.promise,
    });
    render(<App />);
    await screen.findByRole("list", { name: "Projetos registrados" });
    await userEvent.click(remove("loja"));
    await userEvent.click(screen.getByRole("button", { name: BUTTON }));
    await waitFor(() => expect(calls("import_folder")).toHaveLength(1));
    await act(async () => {});
    expect(calls("list_projects")).toHaveLength(1);
    deleted = true;
    await act(async () => {
      removal.resolve(removedOf(SITE));
    });
    await waitFor(() => expect(calls("list_projects")).toHaveLength(2));
    expect(screen.queryByRole("button", { name: "Abrir loja" })).toBeNull();
    expect(open("site")).toBeInTheDocument();
  });

  it("remoção que falha também libera a leitura que esperava por ela", async () => {
    const removal = pending();
    route({
      list_projects: () => Promise.resolve(listOf(LOJA, SITE)),
      import_folder: () => Promise.resolve(reply("ok")),
      remove_project: () => removal.promise,
    });
    render(<App />);
    await screen.findByRole("list", { name: "Projetos registrados" });
    await userEvent.click(remove("loja"));
    await userEvent.click(screen.getByRole("button", { name: BUTTON }));
    await waitFor(() => expect(calls("import_folder")).toHaveLength(1));
    await act(async () => {});
    expect(calls("list_projects")).toHaveLength(1);
    await act(async () => {
      removal.reject(new Error("falhou"));
    });
    await waitFor(() => expect(calls("list_projects")).toHaveLength(2));
    expect(open("loja")).toBeInTheDocument();
    expect(remove("loja")).toBeEnabled();
  });

  it("a releitura do projeto que sumiu durante a remoção também espera o DELETE", async () => {
    const removal = pending();
    let deleted = false;
    let lists = 0;
    route({
      list_projects: () => {
        lists += 1;
        if (lists === 1) return Promise.resolve(listOf(LOJA, SITE));
        return Promise.resolve(deleted ? listOf(SITE) : listOf(LOJA, SITE));
      },
      open_project: () => Promise.resolve(reply("o projeto não está mais na lista", "project_not_found")),
      remove_project: () => removal.promise,
    });
    render(<App />);
    await screen.findByRole("list", { name: "Projetos registrados" });
    await userEvent.click(remove("loja"));
    await userEvent.click(open("site"));
    await act(async () => {});
    expect(calls("list_projects")).toHaveLength(1);
    deleted = true;
    await act(async () => {
      removal.resolve(removedOf(SITE));
    });
    await waitFor(() => expect(calls("list_projects")).toHaveLength(2));
    expect(screen.queryByRole("button", { name: "Abrir loja" })).toBeNull();
    expect(open("site")).toBeInTheDocument();
  });

  it("abrir um projeto que já não está na lista relê a lista", async () => {
    let lists = 0;
    route({
      list_projects: () => {
        lists += 1;
        return Promise.resolve(lists === 1 ? listOf(LOJA, SITE) : listOf(LOJA));
      },
      open_project: () => Promise.resolve(reply("o projeto não está mais na lista", "project_not_found")),
    });
    const { container } = render(<App />);
    await screen.findByRole("list", { name: "Projetos registrados" });
    await userEvent.click(open("site"));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Abrir site" })).toBeNull());
    expect(result(container)).toBe("o projeto não está mais na lista");
    expect(calls("list_projects")).toHaveLength(2);
    expect(open("loja")).toBeInTheDocument();
  });

  it("enquanto uma remoção roda, Remover fica desabilitado e volta ao fim", async () => {
    const call = pending();
    route({
      list_projects: () => Promise.resolve(listOf(LOJA, SITE)),
      remove_project: () => call.promise,
    });
    render(<App />);
    await screen.findByRole("list", { name: "Projetos registrados" });
    expect(remove("loja")).toBeEnabled();
    await userEvent.click(remove("loja"));
    expect(remove("loja")).toBeDisabled();
    expect(remove("site")).toBeDisabled();
    await act(async () => {
      call.resolve(removedOf(SITE));
    });
    expect(screen.queryByRole("button", { name: "Remover loja" })).toBeNull();
    expect(remove("site")).toBeEnabled();
  });

  it("falha ao remover mantém a lista, diz que não atualizou e reabilita Remover", async () => {
    const call = pending();
    route({
      list_projects: () => Promise.resolve(listOf(LOJA, SITE)),
      remove_project: () => call.promise,
    });
    render(<App />);
    await screen.findByRole("list", { name: "Projetos registrados" });
    await userEvent.click(remove("loja"));
    expect(remove("loja")).toBeDisabled();
    await act(async () => {
      call.reject(new Error("falhou"));
    });
    expect(await screen.findByText("não foi possível atualizar a lista de projetos")).toBeInTheDocument();
    expect(remove("loja")).toBeEnabled();
    expect(open("loja")).toBeInTheDocument();
    expect(open("site")).toBeInTheDocument();
  });

  it("remoção com o registro indisponível mantém a lista e mostra o aviso", async () => {
    const unavailable =
      "não foi possível usar o registro de projetos. Se repetir, confira a pasta de dados do app e reinicie o herald";
    route({
      list_projects: () => Promise.resolve(listOf(LOJA, SITE)),
      remove_project: () => Promise.resolve({ projects: null, notice: unavailable, removed: false }),
    });
    render(<App />);
    await screen.findByRole("list", { name: "Projetos registrados" });
    await userEvent.click(remove("loja"));
    expect(await screen.findByText(unavailable)).toBeInTheDocument();
    expect(open("loja")).toBeInTheDocument();
    expect(open("site")).toBeInTheDocument();
    expect(screen.queryByText("Nenhum projeto registrado ainda.")).toBeNull();
  });

  it("remoção gravada com releitura falha tira só a linha removida", async () => {
    const unrelisted = "o projeto foi removido do registro, mas a lista não pôde ser relida";
    route({
      list_projects: () => Promise.resolve(listOf(LOJA, SITE)),
      remove_project: () => Promise.resolve({ projects: null, notice: unrelisted, removed: true }),
    });
    render(<App />);
    await screen.findByRole("list", { name: "Projetos registrados" });
    await userEvent.click(remove("loja"));
    expect(await screen.findByText(unrelisted)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Abrir loja" })).toBeNull();
    expect(open("site")).toBeInTheDocument();
  });

  it("a lista relida depois da remoção substitui o filtro local", async () => {
    route({
      list_projects: () => Promise.resolve(listOf(LOJA, SITE)),
      remove_project: () => Promise.resolve({ projects: [NOVO], notice: null, removed: true }),
    });
    render(<App />);
    await screen.findByRole("list", { name: "Projetos registrados" });
    await userEvent.click(remove("loja"));
    expect(await screen.findByRole("button", { name: "Abrir novo" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Abrir site" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Abrir loja" })).toBeNull();
  });

  it("remover o único projeto sem reler não mostra a lista vazia", async () => {
    const unrelisted = "o projeto foi removido do registro, mas a lista não pôde ser relida";
    route({
      list_projects: () => Promise.resolve(listOf(LOJA)),
      remove_project: () => Promise.resolve({ projects: null, notice: unrelisted, removed: true }),
    });
    render(<App />);
    await screen.findByRole("list", { name: "Projetos registrados" });
    await userEvent.click(remove("loja"));
    expect(await screen.findByText(unrelisted)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Abrir loja" })).toBeNull();
    expect(screen.queryByText("Nenhum projeto registrado ainda.")).toBeNull();
  });

  it("a releitura que não consegue ler o registro mantém a lista anterior", async () => {
    const unavailable =
      "não foi possível usar o registro de projetos. Se repetir, confira a pasta de dados do app e reinicie o herald";
    let lists = 0;
    route({
      list_projects: () => {
        lists += 1;
        return Promise.resolve(
          lists === 1 ? listOf(LOJA, SITE) : { projects: null, notice: unavailable, removed: false },
        );
      },
      import_folder: () => Promise.resolve(reply("ok")),
    });
    const { container } = render(<App />);
    await screen.findByRole("list", { name: "Projetos registrados" });
    await userEvent.click(screen.getByRole("button", { name: BUTTON }));
    await waitFor(() => expect(calls("list_projects")).toHaveLength(2));
    expect(await screen.findByText(unavailable)).toBeInTheDocument();
    expect(open("loja")).toBeInTheDocument();
    expect(open("site")).toBeInTheDocument();
    expect(result(container)).toBe("ok");
  });

  it("o aviso de que o projeto já não estava some quando começa outra ação", async () => {
    const call = pending();
    route({
      list_projects: () => Promise.resolve(listOf(LOJA, SITE)),
      remove_project: () => Promise.resolve({ projects: [SITE], notice: NOTICE_NOT_FOUND, removed: false }),
      open_project: () => call.promise,
    });
    const { container } = render(<App />);
    await screen.findByRole("list", { name: "Projetos registrados" });
    await userEvent.click(remove("loja"));
    expect(await screen.findByText(NOTICE_NOT_FOUND)).toBeInTheDocument();
    await userEvent.click(open("site"));
    expect(screen.queryByText(NOTICE_NOT_FOUND)).toBeNull();
    await act(async () => {
      call.resolve(reply("pronto"));
    });
    expect(result(container)).toBe("pronto");
  });

  it("remover o único projeto com aviso não mostra a lista vazia", async () => {
    route({
      list_projects: () => Promise.resolve(listOf(LOJA)),
      remove_project: () => Promise.resolve({ projects: [], notice: NOTICE_NOT_FOUND, removed: false }),
    });
    render(<App />);
    await screen.findByRole("list", { name: "Projetos registrados" });
    await userEvent.click(remove("loja"));
    expect(await screen.findByText(NOTICE_NOT_FOUND)).toBeInTheDocument();
    expect(screen.queryByText("Nenhum projeto registrado ainda.")).toBeNull();
  });

  it("um aviso de estado da lista não some quando uma ação começa sem reler", async () => {
    const listNotice =
      "o arquivo projects.db, na pasta de dados do app, não é um registro do herald: mova ou apague o arquivo";
    route({
      list_projects: () => Promise.resolve({ projects: null, notice: listNotice, removed: false }),
    });
    const { container } = render(<App />);
    expect(await screen.findByText(listNotice)).toBeInTheDocument();
    await userEvent.type(screen.getByLabelText("max_depth"), "0");
    await userEvent.click(screen.getByRole("button", { name: BUTTON }));
    expect(result(container)).toBe(invalid("max_depth"));
    expect(screen.getByText(listNotice)).toBeInTheDocument();
    expect(screen.queryByText("Nenhum projeto registrado ainda.")).toBeNull();
  });

  it("o aviso de remoção anterior some quando outra remoção começa", async () => {
    const second = pending();
    let removals = 0;
    route({
      list_projects: () => Promise.resolve(listOf(LOJA, SITE)),
      remove_project: () => {
        removals += 1;
        return removals === 1
          ? Promise.resolve({ projects: [SITE], notice: NOTICE_NOT_FOUND, removed: false })
          : second.promise;
      },
    });
    render(<App />);
    await screen.findByRole("list", { name: "Projetos registrados" });
    await userEvent.click(remove("loja"));
    expect(await screen.findByText(NOTICE_NOT_FOUND)).toBeInTheDocument();
    await userEvent.click(remove("site"));
    expect(screen.queryByText(NOTICE_NOT_FOUND)).toBeNull();
    expect(remove("site")).toBeDisabled();
    await act(async () => {
      second.reject(new Error("falhou"));
    });
    expect(await screen.findByText("não foi possível atualizar a lista de projetos")).toBeInTheDocument();
    expect(screen.queryByText(NOTICE_NOT_FOUND)).toBeNull();
    expect(remove("site")).toBeEnabled();
  });

  it("uma lista relida depois da resposta da remoção limpa o aviso de remoção", async () => {
    const removal = pending();
    const importing = pending();
    const relist = pending();
    let lists = 0;
    route({
      list_projects: () => {
        lists += 1;
        return lists === 1 ? Promise.resolve(listOf(LOJA, SITE)) : relist.promise;
      },
      remove_project: () => removal.promise,
      import_folder: () => importing.promise,
    });
    const { container } = render(<App />);
    await screen.findByRole("list", { name: "Projetos registrados" });
    await userEvent.click(remove("loja"));
    await userEvent.click(screen.getByRole("button", { name: BUTTON }));
    await act(async () => {
      removal.resolve({ projects: [SITE], notice: NOTICE_NOT_FOUND, removed: false });
    });
    expect(await screen.findByText(NOTICE_NOT_FOUND)).toBeInTheDocument();
    await act(async () => {
      importing.resolve(reply("ok"));
    });
    await waitFor(() => expect(calls("list_projects")).toHaveLength(2));
    expect(screen.getByText(NOTICE_NOT_FOUND)).toBeInTheDocument();
    await act(async () => {
      relist.resolve(listOf(SITE));
    });
    await waitFor(() => expect(screen.queryByText(NOTICE_NOT_FOUND)).toBeNull());
    expect(result(container)).toBe("ok");
  });

  it("uma leitura da montagem atrasada não sobrescreve a releitura da importação", async () => {
    const mount = pending();
    let lists = 0;
    route({
      list_projects: () => {
        lists += 1;
        return lists === 1 ? mount.promise : Promise.resolve(listOf(LOJA));
      },
      import_folder: () => Promise.resolve(reply("ok")),
    });
    render(<App />);
    await waitFor(() => expect(calls("list_projects")).toHaveLength(1));
    await userEvent.click(screen.getByRole("button", { name: BUTTON }));
    expect(await screen.findByRole("button", { name: "Abrir loja" })).toBeInTheDocument();
    await act(async () => {
      mount.resolve(listOf(SITE));
    });
    expect(screen.queryByRole("button", { name: "Abrir site" })).toBeNull();
    expect(open("loja")).toBeInTheDocument();
  });

  it("depois de importar, a lista é relida e mostra o projeto novo", async () => {
    let registered = false;
    route({
      list_projects: () => Promise.resolve(registered ? listOf(LOJA) : EMPTY_LIST),
      import_folder: () => {
        registered = true;
        return Promise.resolve(reply("raiz: /home/ana/loja"));
      },
    });
    render(<App />);
    await screen.findByText("Nenhum projeto registrado ainda.");
    await userEvent.click(screen.getByRole("button", { name: BUTTON }));
    expect(await screen.findByRole("button", { name: "Abrir loja" })).toBeInTheDocument();
    expect(calls("list_projects")).toHaveLength(2);
  });

  it("o aviso fixo da lista e o da importação aparecem na tela", async () => {
    const listNotice = "o arquivo projects.db, na pasta de dados do app, não é um registro do herald: mova ou apague o arquivo";
    const importNotice = "limite de 1.000 projetos: este não foi registrado; remova algum da lista e importe de novo";
    route({
      list_projects: () => Promise.resolve({ projects: null, notice: listNotice, removed: false }),
      import_folder: () => Promise.resolve(reply("listagem", "listing", importNotice)),
    });
    render(<App />);
    expect(await screen.findByText(listNotice)).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: BUTTON }));
    expect(await screen.findByText(importNotice)).toBeInTheDocument();
  });

  it("se a leitura da lista falhar, a tela segue usável e diz que não leu", async () => {
    route({
      list_projects: () => Promise.reject(new Error("a leitura falhou")),
      import_folder: () => Promise.resolve(reply("ok")),
    });
    const { container } = render(<App />);
    expect(await screen.findByText("não foi possível ler a lista de projetos")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: BUTTON }));
    await waitFor(() => expect(result(container)).toBe("ok"));
  });

  it("nome e raiz hostis aparecem como texto, nunca como elemento", async () => {
    const hostile = {
      id: 7,
      name: '<img src=x onerror="alert(1)">',
      root: "/tmp/<script>alert(2)</script>\\u{202e}",
    };
    route({ list_projects: () => Promise.resolve(listOf(hostile)) });
    const { container } = render(<App />);
    const list = await screen.findByRole("list", { name: "Projetos registrados" });
    expect(list).toHaveTextContent(hostile.name);
    expect(list).toHaveTextContent(hostile.root);
    expect(container.querySelector("img")).toBeNull();
    expect(container.querySelector("script")).toBeNull();
  });

  it("enquanto uma abertura roda, Abrir e o botão de importar ficam desabilitados e Remover não", async () => {
    const call = pending();
    route({
      list_projects: () => Promise.resolve(listOf(LOJA, SITE)),
      open_project: () => call.promise,
    });
    const { container } = render(<App />);
    await screen.findByRole("list", { name: "Projetos registrados" });
    await userEvent.click(open("loja"));
    expect(open("loja")).toBeDisabled();
    expect(open("site")).toBeDisabled();
    expect(screen.getByRole("button", { name: BUTTON })).toBeDisabled();
    expect(remove("loja")).toBeEnabled();
    await act(async () => {
      call.resolve(reply("pronto"));
    });
    expect(result(container)).toBe("pronto");
    expect(open("loja")).toBeEnabled();
    expect(screen.getByRole("button", { name: BUTTON })).toBeEnabled();
  });

  it("enquanto uma importação roda, Abrir fica desabilitado", async () => {
    const call = pending();
    route({
      list_projects: () => Promise.resolve(listOf(LOJA)),
      import_folder: () => call.promise,
    });
    render(<App />);
    await screen.findByRole("list", { name: "Projetos registrados" });
    await userEvent.click(screen.getByRole("button", { name: BUTTON }));
    expect(open("loja")).toBeDisabled();
    await act(async () => {
      call.resolve(reply("pronto"));
    });
    expect(open("loja")).toBeEnabled();
  });
});
