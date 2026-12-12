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
    invoke.mockResolvedValue({ kind: "listing", text });
    const { container } = render(<App />);
    await userEvent.click(screen.getByRole("button", { name: BUTTON }));
    await waitFor(() => expect(result(container)).toBe(text));
    expect(invoke).toHaveBeenCalledTimes(1);
    expect(invoke).toHaveBeenCalledWith("import_folder", { limits: {} });
  });

  it("um teto digitado (5000 em max_entries) segue sozinho para o Rust", async () => {
    invoke.mockResolvedValue({ kind: "listing", text: "ok" });
    render(<App />);
    await userEvent.type(screen.getByLabelText("max_entries"), "5000");
    await userEvent.click(screen.getByRole("button", { name: BUTTON }));
    await waitFor(() => expect(invoke).toHaveBeenCalledTimes(1));
    expect(invoke).toHaveBeenCalledWith("import_folder", { limits: { max_entries: 5000 } });
  });

  it("1.5, -1, 0 e 1e21 são recusados antes do invoke, com o texto de sempre e sem o valor digitado", async () => {
    const wrong: string[] = [];
    for (const typed of ["1.5", "-1", "0", "1e21"]) {
      invoke.mockReset();
      const { container, unmount } = render(<App />);
      const input = screen.getByLabelText("max_entries");
      await userEvent.clear(input);
      await userEvent.type(input, typed);
      await userEvent.click(screen.getByRole("button", { name: BUTTON }));
      const shown = result(container);
      if (shown !== invalid("max_entries")) wrong.push(`${typed}: tela mostrou ${JSON.stringify(shown)}`);
      if (invoke.mock.calls.length !== 0) wrong.push(`${typed}: chamou o Rust`);
      if (screen.getByRole("button", { name: BUTTON }).hasAttribute("disabled")) {
        wrong.push(`${typed}: o botão ficou preso`);
      }
      unmount();
    }
    expect(wrong).toEqual([]);
  });

  it("texto que o campo numérico não aceita (badInput) é recusado, sem chamar o Rust", async () => {
    // O jsdom não implementa `validity.badInput`: o teste força a propriedade no campo.
    const { container } = render(<App />);
    const input = screen.getByLabelText("max_depth");
    Object.defineProperty(input, "validity", { value: { badInput: true }, configurable: true });
    await userEvent.click(screen.getByRole("button", { name: BUTTON }));
    expect(result(container)).toBe("teto inválido (max_depth): digite só um número inteiro");
    expect(invoke).not.toHaveBeenCalled();
  });

  it("enquanto a importação roda: botão desabilitado e aviso de espera; ao fim, o texto e o botão voltam", async () => {
    const call = pending();
    invoke.mockReturnValue(call.promise);
    const { container } = render(<App />);
    await userEvent.click(screen.getByRole("button", { name: BUTTON }));
    expect(screen.getByRole("button", { name: BUTTON })).toBeDisabled();
    expect(result(container)).toBe("aguardando a escolha da pasta...");
    await act(async () => {
      call.resolve({ kind: "listing", text: "pronto" });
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
      invoke.mockRejectedValue(reason);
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
    invoke.mockResolvedValue({ kind: "cancelled", text: "nenhuma pasta escolhida" });
    const { container } = render(<App />);
    await userEvent.click(screen.getByRole("button", { name: BUTTON }));
    await waitFor(() => expect(result(container)).toBe("nenhuma pasta escolhida"));
    expect(screen.getByRole("button", { name: BUTTON })).toBeEnabled();
  });

  it("um nome de arquivo hostil na resposta aparece como texto, nunca como elemento", async () => {
    const text = '<img src=x onerror="alert(1)"> e <script>alert(2)</script>‮';
    invoke.mockResolvedValue({ kind: "listing", text });
    const { container } = render(<App />);
    fireEvent.click(screen.getByRole("button", { name: BUTTON }));
    await waitFor(() => expect(result(container)).toBe(text));
    expect(container.querySelector("img")).toBeNull();
    expect(container.querySelector("script")).toBeNull();
  });
});
