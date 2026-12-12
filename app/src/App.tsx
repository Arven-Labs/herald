import { useRef, useState } from "react";
import { importFolder } from "./api";
import { FIELDS, parseLimits, type FieldValue } from "./limits";

const WAITING = "aguardando a escolha da pasta...";

// Tela da importação. Tudo que vem do Rust entra por JSX (`{result}` num <pre>), nunca como HTML:
// nome de arquivo de repositório não confiável é só texto aqui (ADR 0005, T3 e T8). A janela não
// manda caminho: o seletor de pasta abre no Rust.
export function App() {
  const form = useRef<HTMLFormElement>(null);
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState("");

  function readFields(): FieldValue[] {
    return FIELDS.map((name) => {
      const input = form.current?.elements.namedItem(name);
      if (!(input instanceof HTMLInputElement)) {
        throw new Error(`erro interno da tela: o campo ${name} não foi lido`);
      }
      return { name, value: input.value, badInput: input.validity.badInput };
    });
  }

  async function run() {
    setBusy(true);
    setResult(WAITING);
    try {
      const reply = await importFolder(parseLimits(readFields()));
      setResult(reply.text);
    } catch (error) {
      setResult(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
    }
  }

  return (
    <main className="min-h-screen bg-zinc-950 p-6 text-zinc-100">
      <h1 className="text-xl font-semibold">herald</h1>
      <p className="mt-2 text-sm text-zinc-400">
        Escolha uma pasta para ver o que o herald leria dela. Tetos em branco usam o padrão do núcleo.
      </p>
      <form ref={form} className="mt-4 grid grid-cols-1 gap-2 sm:grid-cols-2">
        {FIELDS.map((name) => (
          <label key={name} className="flex items-center justify-between gap-3 text-sm">
            <span className="font-mono text-zinc-300">{name}</span>
            <input
              name={name}
              type="number"
              min="1"
              step="1"
              className="w-40 rounded border border-zinc-700 bg-zinc-900 px-2 py-1 text-zinc-100"
            />
          </label>
        ))}
      </form>
      <button
        type="button"
        disabled={busy}
        onClick={run}
        className="mt-4 rounded bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-500 disabled:opacity-50"
      >
        Escolher pasta e varrer
      </button>
      <pre
        className="mt-4 overflow-auto rounded border border-zinc-800 bg-zinc-900 p-3 font-mono text-xs whitespace-pre-wrap"
        dangerouslySetInnerHTML={{ __html: result }}
      />
    </main>
  );
}
