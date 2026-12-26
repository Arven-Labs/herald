import { useCallback, useEffect, useRef, useState } from "react";
import {
  clearApiKey,
  errorText,
  getProvider,
  saveProvider,
  setApiKey,
  type ProjectView,
  type ProviderConfig,
  type ProviderView,
} from "./api";
import type { LimitsInput } from "./limits";
import { ProjectProfile } from "./ProjectProfile";
import { ProviderForm } from "./ProviderForm";

const EMPTY_DRAFT: ProviderConfig = { provider: "openai", base_url: "", model: "" };

interface Props {
  project: ProjectView;
  busy: boolean;
  sending: boolean;
  readLimits: () => LimitsInput;
  onSending: (sending: boolean) => void;
}

// O provedor é global e mora aqui, num componente sem `key`; o que é do projeto (prévia e perfil)
// fica em `ProjectProfile`, recriado a cada projeto. O Rust relê o provedor salvo no envio, então a
// confirmação usa o que veio dele, nunca o que está digitado.
export function ProfilePanel({ project, busy, sending, readLimits, onSending }: Props) {
  // `undefined`: ainda não se sabe (lendo, ou a leitura falhou). `null`: não há provedor.
  const [saved, setSaved] = useState<ProviderView | null | undefined>(undefined);
  const [draft, setDraft] = useState<ProviderConfig>(EMPTY_DRAFT);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  // Sobe no início de cada salvamento: a prévia feita antes deixa de valer.
  const [version, setVersion] = useState(0);
  const request = useRef(0);
  const typed = useRef(false);

  const reload = useCallback(async () => {
    const id = ++request.current;
    try {
      const view = await getProvider();
      if (id !== request.current) return;
      setSaved(view);
      if (view !== null && !typed.current) {
        setDraft({ provider: view.provider, base_url: view.base_url, model: view.model });
      }
    } catch (failure) {
      if (id !== request.current) return;
      // Sem saber o que está salvo, nada que dependa do destino fica habilitado.
      setSaved(undefined);
      setError(errorText(failure));
    }
  }, []);

  useEffect(() => {
    void reload();
  }, [reload]);

  // Toda operação do provedor: nada dele em paralelo, e o estado é relido no fim, com ou sem erro.
  async function operate(action: () => Promise<void>) {
    request.current++;
    setPending(true);
    setError(null);
    setNotice(null);
    try {
      await action();
    } catch (failure) {
      setError(errorText(failure));
    }
    await reload();
    setPending(false);
  }

  function edit(next: ProviderConfig) {
    typed.current = true;
    setDraft(next);
  }

  function save() {
    setVersion((current) => current + 1);
    void operate(async () => {
      await saveProvider(draft);
      typed.current = false;
    });
  }

  const storeKey = (key: string) =>
    void operate(async () => {
      setNotice((await setApiKey(key)).notice);
    });
  const clearKey = () => void operate(clearApiKey);

  const matches =
    saved != null &&
    saved.provider === draft.provider &&
    saved.base_url === draft.base_url &&
    saved.model === draft.model;
  const ready = matches && !pending && !sending;

  return (
    <section aria-label={`Perfil de ${project.name}`} className="mt-4 rounded border border-zinc-800 p-3">
      <h2 className="text-sm font-semibold text-zinc-300">{project.name}</h2>
      <ProviderForm
        draft={draft}
        saved={saved}
        ready={ready}
        saveDisabled={pending || sending}
        onDraft={edit}
        onSave={save}
        onSetKey={storeKey}
        onClearKey={clearKey}
      />
      {error !== null && <p role="status" className="mt-2 text-sm text-amber-400">{error}</p>}
      {notice !== null && <p role="status" className="mt-2 text-sm text-amber-400">{notice}</p>}
      {saved === null && <p className="mt-2 text-sm text-zinc-400">configure e salve o provedor</p>}
      {saved != null && !matches && (
        <p className="mt-2 text-sm text-zinc-400">salve o provedor antes de continuar</p>
      )}
      <ProjectProfile
        key={project.id}
        id={project.id}
        saved={saved}
        version={version}
        ready={ready}
        busy={busy}
        sending={sending}
        readLimits={readLimits}
        onSending={onSending}
      />
    </section>
  );
}
