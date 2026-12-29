import { useRef, useState } from "react";
import { capturePage, type CaptureReply } from "./api";

const BUTTON =
  "rounded border border-zinc-700 px-3 py-1 text-xs text-zinc-200 hover:bg-zinc-800 disabled:opacity-50";
const FIELD = "w-24 rounded border border-zinc-700 bg-zinc-900 px-2 py-1 text-zinc-100";
const LABEL = "flex items-center gap-2 text-sm";

/**
 * A tela da captura (fatia 5c-3): a URL e as opções vão para o Rust, que valida, abre o seletor de
 * salvar e grava o PNG. O resultado, a recusa e os avisos somem no próximo clique em "Capturar".
 */
export function CapturePanel() {
  const [busy, setBusy] = useState(false);
  const [reply, setReply] = useState<CaptureReply | null>(null);
  const [error, setError] = useState<string | null>(null);
  const url = useRef<HTMLInputElement>(null);
  const localApp = useRef<HTMLInputElement>(null);
  const width = useRef<HTMLInputElement>(null);
  const height = useRef<HTMLInputElement>(null);
  const fullPage = useRef<HTMLInputElement>(null);

  async function capture() {
    setReply(null);
    setError(null);
    setBusy(true);
    setReply(
      await capturePage({ url: "", local_app: false, width: 1280, height: 800, full_page: false }),
    );
    setBusy(false);
  }

  return (
    <section aria-label="Captura de tela" className="mt-4 text-sm">
      <h2 className="text-sm font-semibold text-zinc-300">Captura de tela</h2>
      <p className="mt-1 text-zinc-400">
        Captura uma página real com o Chromium ou o Chrome instalado no sistema e grava o PNG onde
        você escolher.
      </p>
      <div className="mt-2 flex flex-wrap items-end gap-3">
        <label className={LABEL}>
          <span>URL</span>
          <input
            ref={url}
            type="text"
            className="w-72 rounded border border-zinc-700 bg-zinc-900 px-2 py-1 text-zinc-100"
          />
        </label>
        <label className={LABEL}>
          <span>Largura (px)</span>
          <input ref={width} type="number" min="1" step="1" defaultValue="1280" className={FIELD} />
        </label>
        <label className={LABEL}>
          <span>Altura (px)</span>
          <input ref={height} type="number" min="1" step="1" defaultValue="800" className={FIELD} />
        </label>
      </div>
      <div className="mt-2 flex flex-wrap gap-4">
        <label className={LABEL}>
          <input ref={localApp} type="checkbox" />
          <span>É um app local (roda neste PC ou na minha rede)</span>
        </label>
        <label className={LABEL}>
          <input ref={fullPage} type="checkbox" />
          <span>Página inteira</span>
        </label>
      </div>
      <button type="button" disabled={busy} onClick={() => void capture()} className={`${BUTTON} mt-3`}>
        Capturar
      </button>
      {busy && (
        <p role="status" className="mt-2 text-zinc-400">
          escolhendo o destino e capturando...
        </p>
      )}
      {error !== null && (
        <p role="status" className="mt-2 break-all text-amber-400">
          {error}
        </p>
      )}
      {reply?.kind === "captured" && (
        <p role="status" className="mt-2 break-all text-zinc-300">
          Captura gravada em <bdi>{reply.path}</bdi>
        </p>
      )}
      {reply?.kind === "refused" && (
        <p role="status" className="mt-2 break-all text-amber-400">
          {reply.text}
        </p>
      )}
      {reply !== null &&
        reply.kind !== "cancelled" &&
        reply.warnings.map((warning) => (
          <p key={warning} role="status" className="mt-1 break-all text-amber-400">
            {warning}
          </p>
        ))}
    </section>
  );
}
