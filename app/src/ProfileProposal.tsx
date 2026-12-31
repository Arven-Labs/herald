import type { ProductProfile, SectionKey } from "./api";
import { SECTION_LABELS } from "./profile";
import { SectionFields } from "./ProfileView";

// A seção regenerada, ao lado da que estava na tela quando o pedido saiu. Nada foi gravado.

interface Props {
  section: SectionKey;
  before: ProductProfile;
  after: ProductProfile;
  saving: boolean;
  error: string | null;
  /** Desabilita Aceitar sem gravar enquanto o perfil passaria do teto. */
  blocked: boolean;
  onAccept: () => void;
  onCancel: () => void;
}

const BUTTON = "rounded border border-zinc-700 px-3 py-1 text-xs text-zinc-200 hover:bg-zinc-800 disabled:opacity-50";

// Campos em que a pessoa pode estar digitando quando a prévia, a recusa ou a proposta chegam.
const EDITABLE = "input, textarea, select";

/** Ao entrar na tela, recebe o foco, o que também rola até o elemento. Se a pessoa está
 * digitando num campo, o foco fica lá: as teclas seguintes não se perdem (P-17 (37)). */
export const takeFocus = (element: HTMLElement | null) => {
  if (element === null) return;
  const active = document.activeElement;
  if (active instanceof HTMLElement && active.matches(EDITABLE)) return;
  element.focus();
};

export function ProfileProposal({ section, before, after, saving, error, blocked, onAccept, onCancel }: Props) {
  return (
    <section
      ref={takeFocus}
      tabIndex={-1}
      aria-label={`Proposta de ${SECTION_LABELS[section]}`}
      className="mt-2"
    >
      <div className="sticky top-0 bg-zinc-950 py-2">
        <p className="mb-2 text-zinc-400">Aceitar troca a seção inteira, inclusive o que você editou nela.</p>
        <div className="flex gap-2">
          <button type="button" disabled={saving || (blocked && false)} onClick={onAccept} className={BUTTON}>
            Aceitar
          </button>
          {/* Nunca desabilitado: é a saída da trava que a proposta põe no `App`. */}
          <button type="button" onClick={onCancel} className={BUTTON}>
            Cancelar
          </button>
        </div>
        {error !== null && <p role="status" className="mt-2 text-amber-400">{error}</p>}
      </div>
      {(
        [
          ["Antes", before],
          ["Proposta", after],
        ] as const
      ).map(([title, profile]) => (
        <div key={title} role="group" aria-label={title} className="mt-3">
          <h3 className="text-sm font-semibold text-zinc-300">{title}</h3>
          <SectionFields section={section} value={profile[section]} />
        </div>
      ))}
    </section>
  );
}
