import { useRef } from "react";
import type { ProviderConfig, ProviderKind, ProviderView } from "./api";

const INPUT = "w-full rounded border border-zinc-700 bg-zinc-900 px-2 py-1 text-zinc-100";
const BUTTON = "rounded border border-zinc-700 px-3 py-1 text-xs text-zinc-200 hover:bg-zinc-800 disabled:opacity-50";

interface Props {
  draft: ProviderConfig;
  saved: ProviderView | null | undefined;
  /** O formulário bate com o salvo e nada do provedor está em voo. */
  ready: boolean;
  saveDisabled: boolean;
  onDraft: (draft: ProviderConfig) => void;
  onSave: () => void;
  onSetKey: (key: string) => void;
  onClearKey: () => void;
}

/** Onde a chave está. Com o chaveiro indisponível e sem chave de sessão, não se afirma que não há. */
function keyStatus(view: ProviderView): string[] {
  const lines = [];
  if (view.key_storage === "keyring") lines.push("chave guardada no chaveiro");
  if (view.key_storage === "session") lines.push("chave só nesta sessão");
  if (view.key_storage === "none" && view.keyring_available) lines.push("nenhuma chave guardada para este endereço");
  if (!view.keyring_available) lines.push("chaveiro do sistema indisponível");
  return lines;
}

export function ProviderForm({ draft, saved, ready, saveDisabled, onDraft, onSave, onSetKey, onClearKey }: Props) {
  // A chave fica só no campo, fora do estado do React, e é apagada ao ser enviada.
  const key = useRef<HTMLInputElement>(null);

  function sendKey() {
    const input = key.current;
    if (input === null) return;
    const value = input.value;
    input.value = "";
    onSetKey(value);
  }

  return (
    <div className="space-y-2 text-sm">
      <label className="block">
        <span className="text-zinc-300">tipo</span>
        <select
          value={draft.provider}
          onChange={(event) => onDraft({ ...draft, provider: event.target.value as ProviderKind })}
          className={INPUT}
        >
          <option value="openai">openai</option>
          <option value="ollama">ollama</option>
        </select>
      </label>
      <label className="block">
        <span className="text-zinc-300">endereço</span>
        <input
          type="text"
          value={draft.base_url}
          onChange={(event) => onDraft({ ...draft, base_url: event.target.value })}
          className={INPUT}
        />
      </label>
      <label className="block">
        <span className="text-zinc-300">modelo</span>
        <input
          type="text"
          value={draft.model}
          onChange={(event) => onDraft({ ...draft, model: event.target.value })}
          className={INPUT}
        />
      </label>
      <button type="button" disabled={saveDisabled} onClick={onSave} className={BUTTON}>
        Salvar provedor
      </button>
      <label className="block">
        <span className="text-zinc-300">chave de API</span>
        <input ref={key} type="password" autoComplete="off" className={INPUT} />
      </label>
      <div className="flex gap-2">
        <button type="button" disabled={!ready} onClick={sendKey} className={BUTTON}>
          Guardar chave
        </button>
        <button type="button" disabled={!ready} onClick={onClearKey} className={BUTTON}>
          Apagar chave
        </button>
      </div>
      {saved != null &&
        keyStatus(saved).map((line) => (
          <p key={line} className="text-zinc-400">
            {line}
          </p>
        ))}
    </div>
  );
}
