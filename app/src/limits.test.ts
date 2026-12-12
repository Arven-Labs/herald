import { describe, expect, it } from "vitest";
import { FIELDS, parseLimits, type FieldValue } from "./limits";

// Que `FIELDS` bate com a struct `LimitsInput` do Rust (conjunto exato, nos dois sentidos) é conferido
// por `src-tauri/tests/config.rs`, que lê `limits.ts` e `lib.rs`. Aqui só o que o TS pode provar.

/** A tela inteira com os campos em branco, e só os de `filled` preenchidos. */
function fields(filled: Record<string, string> = {}, badInput: string[] = []): FieldValue[] {
  return FIELDS.map((name) => ({
    name,
    value: filled[name] ?? "",
    badInput: badInput.includes(name),
  }));
}

describe("os campos da tela", () => {
  it("são 12, sem repetição, todos no formato max_*", () => {
    expect(FIELDS).toHaveLength(12);
    expect(new Set(FIELDS).size).toBe(12);
    expect(FIELDS.filter((name) => !/^max_[a-z_]+$/.test(name))).toEqual([]);
  });
});

describe("parseLimits: o que segue para o Rust", () => {
  it("todos em branco: nada é enviado e valem os padrões do núcleo", () => {
    expect(fields()).toHaveLength(12); // a premissa: os 12 campos existem e estão em branco
    expect(parseLimits(fields())).toEqual({});
  });

  it("um campo preenchido: segue só ele, com o próprio nome", () => {
    expect(parseLimits(fields({ max_entries: "5000" }))).toEqual({ max_entries: 5000 });
  });

  it("cada campo grava no próprio nome (12 valores diferentes)", () => {
    // A premissa primeiro: com a lista vazia os dois lados seriam `{}` e o teste passaria sem provar nada.
    expect(FIELDS).toHaveLength(12);
    const filled = Object.fromEntries(FIELDS.map((name, i) => [name, String(i + 1)]));
    const expected = Object.fromEntries(FIELDS.map((name, i) => [name, i + 1]));
    expect(parseLimits(fields(filled))).toEqual(expected);
  });

  it("os limites exatos: 1 e o maior inteiro seguro passam", () => {
    expect(parseLimits(fields({ max_depth: "1" }))).toEqual({ max_depth: 1 });
    expect(parseLimits(fields({ max_depth: "9007199254740991" }))).toEqual({
      max_depth: 9007199254740991,
    });
  });
});

describe("parseLimits: o que é recusado antes de ir ao Rust", () => {
  const invalid = (name: string) => `teto inválido (${name}): precisa ser um inteiro maior que zero`;

  it("recusa 0, negativo, fracionário, notação científica e acima do inteiro seguro, sem eco do valor", () => {
    const cases = ["0", "-1", "1.5", "1e21", "9007199254740992", "-0"];
    const wrong = cases.flatMap((typed) => {
      try {
        const got = parseLimits(fields({ max_depth: typed }));
        return [`${typed} foi aceito e virou ${JSON.stringify(got)}`];
      } catch (error) {
        const message = error instanceof Error ? error.message : String(error);
        return message === invalid("max_depth") ? [] : [`${typed} recusou com outro texto: ${message}`];
      }
    });
    expect(wrong).toEqual([]);
  });

  it("o texto digitado que o navegador não aceita (badInput) é recusado, mesmo chegando como vazio", () => {
    expect(() => parseLimits(fields({}, ["max_path_bytes"]))).toThrow(
      "teto inválido (max_path_bytes): digite só um número inteiro",
    );
  });

  it("badInput num campo e valor válido noutro: recusa e nomeia o campo ruim", () => {
    expect(() => parseLimits(fields({ max_entries: "5" }, ["max_depth"]))).toThrow(
      "teto inválido (max_depth): digite só um número inteiro",
    );
  });

  it("com dois campos ruins, o erro nomeia o primeiro na ordem da tela", () => {
    expect(() => parseLimits(fields({ max_path_bytes: "0", max_entries: "-3" }))).toThrow(
      invalid("max_entries"),
    );
  });
});
