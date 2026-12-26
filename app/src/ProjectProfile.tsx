import { useEffect, useRef, useState } from "react";
import {
  errorText,
  generateProfile,
  loadProfile,
  previewProfile,
  type Preview,
  type ProductProfile,
  type ProviderView,
} from "./api";
import type { LimitsInput } from "./limits";
import { ProfileView } from "./ProfileView";

const BUTTON = "rounded border border-zinc-700 px-3 py-1 text-xs text-zinc-200 hover:bg-zinc-800 disabled:opacity-50";

/** A prévia mostrada, com os tetos que a fizeram e a versão do provedor em que foi pedida. */
interface Shown extends Preview {
  limits: LimitsInput;
  version: number;
}

interface Props {
  id: number;
  saved: ProviderView | null | undefined;
  version: number;
  ready: boolean;
  busy: boolean;
  sending: boolean;
  readLimits: () => LimitsInput;
  onSending: (sending: boolean) => void;
}

function question(files: number, view: ProviderView): string {
  const what = files === 1 ? "deste arquivo" : `destes ${files} arquivos`;
  return `Enviar o caminho e o conteúdo ${what} para ${view.base_url} (modelo ${view.model})?`;
}

// Prévia, envio e perfil de UM projeto. O texto do perfil, os caminhos e os erros entram só por JSX
// (ADR 0005, T3).
export function ProjectProfile({ id, saved, version, ready, busy, sending, readLimits, onSending }: Props) {
  // `undefined`: ainda não lido (ou a leitura falhou). `null`: o projeto não tem perfil.
  const [profile, setProfile] = useState<ProductProfile | null | undefined>(undefined);
  const [preview, setPreview] = useState<Shown | null>(null);
  const [previewing, setPreviewing] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  // Um perfil recém-gerado não é sobrescrito por uma leitura que chegou depois.
  const generated = useRef(false);

  useEffect(() => {
    void (async () => {
      try {
        const stored = await loadProfile(id);
        if (!generated.current) setProfile(stored);
      } catch (failure) {
        setLoadError(errorText(failure));
      }
    })();
  }, [id]);

  async function ask() {
    setPreview(null);
    setError(null);
    setPreviewing(true);
    try {
      const limits = readLimits();
      setPreview({ ...(await previewProfile(id, limits)), limits, version });
    } catch (failure) {
      setError(errorText(failure));
    } finally {
      setPreviewing(false);
    }
  }

  async function send(shown: Shown) {
    onSending(true);
    setError(null);
    try {
      const next = await generateProfile(id, shown.limits, shown.token);
      generated.current = true;
      setLoadError(null);
      setProfile(next);
    } catch (failure) {
      setError(errorText(failure));
    } finally {
      setPreview(null);
      onSending(false);
    }
  }

  const shown = preview !== null && preview.version === version && saved != null ? preview : null;

  return (
    <div className="mt-3 text-sm">
      <button
        type="button"
        disabled={!ready || busy || previewing}
        onClick={() => void ask()}
        className={BUTTON}
      >
        Ver o que será enviado
      </button>
      {shown !== null && saved != null && (
        <div className="mt-2">
          <ul className="font-mono text-xs text-zinc-400">
            {shown.files.map((file) => (
              <li key={file.path}>{`${file.path} (${file.size} B)`}</li>
            ))}
          </ul>
          <p className="mt-2 text-zinc-200">{question(shown.files.length, saved)}</p>
          <div className="mt-2 flex gap-2">
            <button type="button" disabled={!ready || busy} onClick={() => void send(shown)} className={BUTTON}>
              Enviar
            </button>
            <button type="button" disabled={sending} onClick={() => setPreview(null)} className={BUTTON}>
              Cancelar
            </button>
          </div>
        </div>
      )}
      {sending && <p role="status" className="mt-2 text-zinc-400">enviando...</p>}
      {error !== null && <p role="status" className="mt-2 text-amber-400">{error}</p>}
      {loadError !== null && <p role="status" className="mt-2 text-amber-400">{loadError}</p>}
      {profile === null && <p className="mt-2 text-zinc-500">Este projeto ainda não tem perfil.</p>}
      {profile != null && (
        <>
          <p className="mt-2 text-zinc-400">Gerar de novo substitui o perfil guardado.</p>
          <ProfileView profile={profile} />
        </>
      )}
    </div>
  );
}
