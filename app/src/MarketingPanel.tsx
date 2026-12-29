import { useState } from "react";
import type { MarketingLanguage, MarketingPack, MarketingStyle, ProviderView } from "./api";
import { LANGUAGE_LABELS, PACK_LABELS, STYLE_LABELS } from "./profile";

const BUTTON = "rounded border border-zinc-700 px-3 py-1 text-xs text-zinc-200 hover:bg-zinc-800 disabled:opacity-50";
const SELECT = "rounded border border-zinc-700 bg-zinc-900 px-2 py-1 text-xs text-zinc-200";

/** O item em que se clicou "Copiar", no pacote em que se clicou. */
interface Copied {
  pack: MarketingPack;
  item: string;
  ok: boolean;
}

/**
 * O desfecho da última exportação. O sucesso fica preso ao pacote exportado; a falha só tem pacote
 * quando manda mexer na caixa dele.
 */
export type Exported =
  | { pack: MarketingPack; path: string; withProfile: boolean }
  | { error: string; pack?: MarketingPack };

/** Sem permissão nova na webview: a API do navegador e, se ela recusar, o comando antigo. */
async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    const area = document.createElement("textarea");
    area.value = text;
    area.style.position = "fixed";
    const focused = document.activeElement;
    document.body.appendChild(area);
    area.focus({ preventScroll: true });
    area.select();
    let copied = false;
    try {
      copied = document.execCommand("copy");
    } catch {
      copied = false;
    }
    area.remove();
    if (focused instanceof HTMLElement) focused.focus({ preventScroll: true });
    return copied;
  }
}

interface Props {
  language: MarketingLanguage;
  style: MarketingStyle;
  onLanguage: (language: MarketingLanguage) => void;
  onStyle: (style: MarketingStyle) => void;
  disabled: boolean;
  onAsk: () => void;
  /** O destino, quando a pergunta está aberta. */
  question: ProviderView | null;
  confirmDisabled: boolean;
  cancelDisabled: boolean;
  onConfirm: () => void;
  onCancel: () => void;
  pack: MarketingPack | null;
  exporting: boolean;
  exported: Exported | null;
  includeProfile: boolean;
  onIncludeProfile: (include: boolean) => void;
  onExport: () => void;
}

// Só apresentação: a pergunta e o resultado são estado do `ProjectProfile`, que sabe quando deixam
// de valer. O texto da IA entra só por JSX (ADR 0005, T3).
export function MarketingPanel(props: Props) {
  const { question, pack } = props;
  const [copied, setCopied] = useState<Copied | null>(null);
  const current = copied !== null && copied.pack === pack ? copied : null;

  async function copy(from: MarketingPack, item: string, text: string) {
    setCopied(null);
    setCopied({ pack: from, item, ok: await copyText(text) });
  }

  return (
    <div className="mt-3">
      <div className="flex flex-wrap gap-2">
        <select
          aria-label="Idioma"
          value={props.language}
          onChange={(event) => props.onLanguage(event.target.value as MarketingLanguage)}
          className={SELECT}
        >
          {Object.entries(LANGUAGE_LABELS).map(([value, label]) => (
            <option key={value} value={value}>
              {label}
            </option>
          ))}
        </select>
        <select
          aria-label="Estilo"
          value={props.style}
          onChange={(event) => props.onStyle(event.target.value as MarketingStyle)}
          className={SELECT}
        >
          {Object.entries(STYLE_LABELS).map(([value, label]) => (
            <option key={value} value={value}>
              {label}
            </option>
          ))}
        </select>
        <button type="button" disabled={props.disabled} onClick={props.onAsk} className={BUTTON}>
          Gerar textos
        </button>
      </div>
      {question !== null && (
        <div className="mt-2">
          <p className="text-zinc-200">
            Enviar o perfil deste projeto para <bdi>{question.base_url}</bdi> (modelo{" "}
            <bdi>{question.model}</bdi>)?
          </p>
          <p className="text-zinc-400">
            Destino real: <bdi>{question.origin}</bdi>
          </p>
          <div className="mt-2 flex gap-2">
            <button type="button" disabled={props.confirmDisabled} onClick={props.onConfirm} className={BUTTON}>
              Enviar
            </button>
            <button type="button" disabled={props.cancelDisabled} onClick={props.onCancel} className={BUTTON}>
              Cancelar
            </button>
          </div>
        </div>
      )}
      {/* Fora do bloco dos textos: a falha pode citar uma pasta incompleta, e eles já podem ser outros. */}
      {props.exported !== null &&
        "error" in props.exported &&
        (props.exported.pack === undefined || props.exported.pack === pack) && (
        <p role="status" className="mt-2 break-all text-amber-400">
          {props.exported.error}
        </p>
      )}
      {pack !== null && (
        <div className="mt-2">
          <p className="text-amber-400">
            Textos gerados por IA: confira cada afirmação antes de publicar. O app não os guarda: somem ao
            fechar, trocar de projeto ou mudar o perfil. Exporte para manter uma cópia.
          </p>
          <div className="mt-2 flex flex-wrap items-center gap-3">
            <button type="button" disabled={props.exporting} onClick={props.onExport} className={BUTTON}>
              Exportar textos
            </button>
            <label className="flex items-center gap-1 text-xs text-zinc-300">
              <input
                type="checkbox"
                checked={props.includeProfile}
                onChange={(event) => props.onIncludeProfile(event.target.checked)}
              />
              Incluir o perfil do produto (inclui suposições)
            </label>
          </div>
          {props.exported !== null && "path" in props.exported && props.exported.pack === pack && (
            <p role="status" className="mt-1 break-all text-zinc-300">
              {props.exported.withProfile ? "Textos e perfil" : "Textos"} exportados para{" "}
              <bdi>{props.exported.path}</bdi>
            </p>
          )}
          {(Object.keys(PACK_LABELS) as (keyof MarketingPack)[])
            .filter((group) => pack[group].length > 0)
            .map((group) => (
              <div key={group} className="mt-2">
                <h3 className="font-semibold text-zinc-300">{PACK_LABELS[group]}</h3>
                <ul>
                  {pack[group].map((text, index) => {
                    const item = `${group}.${index}`;
                    return (
                      <li key={item} className="mt-1">
                        <div className="flex items-start gap-2">
                          <p className="min-w-0 flex-1 break-words whitespace-pre-wrap text-zinc-200">
                            <bdi>{text}</bdi>
                          </p>
                          <button type="button" onClick={() => void copy(pack, item, text)} className={BUTTON}>
                            {current?.item === item && current.ok ? "Copiado" : "Copiar"}
                          </button>
                        </div>
                        {current?.item === item && !current.ok && (
                          <p role="status" className="mt-1 text-amber-400">
                            não foi possível copiar; selecione o texto e copie
                          </p>
                        )}
                      </li>
                    );
                  })}
                </ul>
              </div>
            ))}
        </div>
      )}
    </div>
  );
}
