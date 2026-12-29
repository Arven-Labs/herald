import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

// O mock prova a TELA ("se o Rust responder X, a tela mostra Y"), não a ponte: que o `invoke` real
// chegue ao `capture_page` só o `tests/acl.rs` e o `window.mjs` provam.
const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

import { CapturePanel } from "./CapturePanel";
import type { CaptureReply } from "./api";

const LOCAL = "É um app local (roda neste PC ou na minha rede)";
const INVALID_NUMBER = "largura ou altura inválida: digite só um número inteiro";
const WAITING = "escolhendo o destino e capturando...";

function pending() {
  let resolve!: (value: unknown) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function calls(): unknown[][] {
  return invoke.mock.calls;
}

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue({ kind: "cancelled" } satisfies CaptureReply);
});

describe("a tela de captura", () => {
  it("mostra os campos com os padrões e não chama o Rust ao montar", () => {
    render(<CapturePanel />);

    expect(screen.getByRole("heading", { name: "Captura de tela" })).toBeInTheDocument();
    expect(screen.getByLabelText("URL")).toHaveValue("");
    expect(screen.getByLabelText("Largura (px)")).toHaveValue(1280);
    expect(screen.getByLabelText("Altura (px)")).toHaveValue(800);
    expect(screen.getByLabelText(LOCAL)).not.toBeChecked();
    expect(screen.getByLabelText("Página inteira")).not.toBeChecked();
    expect(screen.getByRole("button", { name: "Capturar" })).toBeEnabled();
    expect(invoke).not.toHaveBeenCalled();
  });

  it("manda a URL e as opções digitadas como entrada do comando", async () => {
    render(<CapturePanel />);
    await userEvent.type(screen.getByLabelText("URL"), "http://localhost:3000/loja?x=1");
    await userEvent.click(screen.getByLabelText(LOCAL));
    await userEvent.clear(screen.getByLabelText("Largura (px)"));
    await userEvent.type(screen.getByLabelText("Largura (px)"), "390");
    await userEvent.clear(screen.getByLabelText("Altura (px)"));
    await userEvent.type(screen.getByLabelText("Altura (px)"), "844");
    await userEvent.click(screen.getByLabelText("Página inteira"));

    await userEvent.click(screen.getByRole("button", { name: "Capturar" }));

    await waitFor(() => expect(calls()).toHaveLength(1));
    expect(calls()).toEqual([
      [
        "capture_page",
        {
          input: {
            url: "http://localhost:3000/loja?x=1",
            local_app: true,
            width: 390,
            height: 844,
            full_page: true,
          },
        },
      ],
    ]);
  });

  it("sem tocar nos campos manda os padrões 1280x800 e caixas desmarcadas", async () => {
    render(<CapturePanel />);

    await userEvent.click(screen.getByRole("button", { name: "Capturar" }));

    await waitFor(() => expect(calls()).toHaveLength(1));
    expect(calls()).toEqual([
      [
        "capture_page",
        {
          input: {
            url: "",
            local_app: false,
            width: 1280,
            height: 800,
            full_page: false,
          },
        },
      ],
    ]);
  });

  it("um número fora da faixa 200..3840 ainda vai para o Rust validar", async () => {
    render(<CapturePanel />);
    await userEvent.clear(screen.getByLabelText("Largura (px)"));
    await userEvent.type(screen.getByLabelText("Largura (px)"), "199");

    await userEvent.click(screen.getByRole("button", { name: "Capturar" }));

    await waitFor(() => expect(calls()).toHaveLength(1));
    expect(calls()[0][1]).toEqual({
      input: { url: "", local_app: false, width: 199, height: 800, full_page: false },
    });
  });

  it("enquanto a captura não responde, mostra a espera e desabilita o botão", async () => {
    const call = pending();
    invoke.mockReturnValue(call.promise);
    render(<CapturePanel />);

    await userEvent.click(screen.getByRole("button", { name: "Capturar" }));

    expect(await screen.findByText(WAITING)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Capturar" })).toBeDisabled();
    await act(async () => {
      call.resolve({ kind: "captured", path: "/home/ana/captura.png", warnings: [] });
    });
    await waitFor(() => expect(screen.getByText("/home/ana/captura.png")).toBeInTheDocument());
    expect(screen.getByRole("button", { name: "Capturar" })).toBeEnabled();
    expect(screen.queryByText(WAITING)).not.toBeInTheDocument();
  });

  it("mostra o caminho e os avisos da captura gravada", async () => {
    invoke.mockResolvedValue({
      kind: "captured",
      path: "/home/ana/a\\u{202e}b.png",
      warnings: [
        "2 pedidos da página foram barrados; o print pode estar incompleto",
        "não consegui apagar o perfil temporário; apague a pasta: /tmp/perfil",
      ],
    } satisfies CaptureReply);
    render(<CapturePanel />);

    await userEvent.click(screen.getByRole("button", { name: "Capturar" }));

    const path = await waitFor(() => screen.getByText("/home/ana/a\\u{202e}b.png"));
    expect(path.closest("p")).toHaveTextContent(
      "Captura gravada em /home/ana/a\\u{202e}b.png",
    );
    expect(
      screen.getByText("2 pedidos da página foram barrados; o print pode estar incompleto"),
    ).toBeInTheDocument();
    expect(
      screen.getByText("não consegui apagar o perfil temporário; apague a pasta: /tmp/perfil"),
    ).toBeInTheDocument();
  });

  it("mostra o texto da recusa e os avisos", async () => {
    invoke.mockResolvedValue({
      kind: "refused",
      text: "destino não permitido: é um endereço local; para capturar um app seu, marque “É um app local” e tente de novo",
      warnings: ["não consegui apagar o perfil temporário; apague a pasta: /tmp/p"],
    } satisfies CaptureReply);
    render(<CapturePanel />);

    await userEvent.click(screen.getByRole("button", { name: "Capturar" }));

    expect(
      await screen.findByText(
        "destino não permitido: é um endereço local; para capturar um app seu, marque “É um app local” e tente de novo",
      ),
    ).toBeInTheDocument();
    expect(
      screen.getByText("não consegui apagar o perfil temporário; apague a pasta: /tmp/p"),
    ).toBeInTheDocument();
  });

  it("cancelar o seletor não deixa mensagem e limpa o resultado anterior", async () => {
    invoke
      .mockResolvedValueOnce({
        kind: "captured",
        path: "/home/ana/primeira.png",
        warnings: ["a página é mais alta que 16384 px; o print foi cortado"],
      } satisfies CaptureReply)
      .mockResolvedValueOnce({ kind: "cancelled" } satisfies CaptureReply);
    render(<CapturePanel />);
    await userEvent.click(screen.getByRole("button", { name: "Capturar" }));
    await waitFor(() => expect(screen.getByText("/home/ana/primeira.png")).toBeInTheDocument());

    await userEvent.click(screen.getByRole("button", { name: "Capturar" }));

    await waitFor(() => expect(calls()).toHaveLength(2));
    await waitFor(() =>
      expect(screen.queryByText("/home/ana/primeira.png")).not.toBeInTheDocument(),
    );
    expect(
      screen.queryByText("a página é mais alta que 16384 px; o print foi cortado"),
    ).not.toBeInTheDocument();
    expect(screen.queryAllByRole("status")).toHaveLength(0);
  });

  it("uma falha do comando aparece e o botão volta", async () => {
    invoke.mockRejectedValue(new Error("a captura falhou"));
    render(<CapturePanel />);

    await userEvent.click(screen.getByRole("button", { name: "Capturar" }));

    expect(await screen.findByText("a captura falhou")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Capturar" })).toBeEnabled();
  });

  it("um novo clique limpa a recusa e os avisos anteriores antes de chamar o Rust", async () => {
    const call = pending();
    invoke
      .mockResolvedValueOnce({
        kind: "refused",
        text: "URL inválida; use um endereço http:// ou https:// sem usuário ou senha",
        warnings: ["um aviso qualquer"],
      } satisfies CaptureReply)
      .mockReturnValueOnce(call.promise);
    render(<CapturePanel />);
    await userEvent.click(screen.getByRole("button", { name: "Capturar" }));
    await waitFor(() => expect(screen.getByText(/URL inválida/)).toBeInTheDocument());

    await userEvent.click(screen.getByRole("button", { name: "Capturar" }));

    expect(screen.queryByText(/URL inválida/)).not.toBeInTheDocument();
    expect(screen.queryByText("um aviso qualquer")).not.toBeInTheDocument();
    expect(screen.getByText(WAITING)).toBeInTheDocument();
    await act(async () => {
      call.resolve({ kind: "cancelled" });
    });
  });

  it.each([
    ["Largura (px)", ""],
    ["Largura (px)", "0"],
    ["Largura (px)", "-1"],
    ["Largura (px)", "1.5"],
    ["Largura (px)", "1e21"],
    ["Altura (px)", ""],
    ["Altura (px)", "0"],
    ["Altura (px)", "-1"],
    ["Altura (px)", "1.5"],
    ["Altura (px)", "1e21"],
  ])(
    "%s com número inválido (%s) não chama o comando e mostra o texto fixo",
    async (field, bad) => {
      render(<CapturePanel />);
      fireEvent.change(screen.getByLabelText(field), { target: { value: bad } });

      await userEvent.click(screen.getByRole("button", { name: "Capturar" }));

      expect(await screen.findByText(INVALID_NUMBER)).toBeInTheDocument();
      expect(invoke).not.toHaveBeenCalled();
    },
  );
});
