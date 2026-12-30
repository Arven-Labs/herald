import { useCallback, useRef } from "react";
import type { ProjectView } from "./api";
import type { LimitsInput } from "./limits";
import { ProjectProfile } from "./ProjectProfile";
import { ProviderForm } from "./ProviderForm";
import { sameConfig, type Provider } from "./useProvider";

interface Props {
  project: ProjectView;
  provider: Provider;
  /** Sobe a cada clique em "Perfil": o perfil guardado é relido. */
  opening: number;
  busy: boolean;
  sending: boolean;
  readLimits: () => LimitsInput;
  onSending: (sending: boolean) => void;
  onEditing: (editing: boolean) => void;
}

// O provedor é global (`useProvider`); o que é do projeto (prévia e perfil) fica em
// `ProjectProfile`, recriado a cada projeto. A confirmação usa o provedor lido do Rust, nunca o
// digitado, e o Rust recusa o envio se o salvo já for outro. Os salvamentos de perfil em voo ficam
// aqui, para uma releitura do mesmo projeto depois de trocar o painel esperar a gravação (P-17 (29)).
export function ProfilePanel(props: Props) {
  const { project, provider, opening, busy, sending, readLimits, onSending, onEditing } = props;
  const { saved, draft, pending, error, notice, version } = provider;
  const matches = saved != null && sameConfig(saved, draft);
  const ready = matches && !pending && !sending;
  const pendingSaves = useRef(new Map<number, Promise<unknown>>());
  const waitForSave = useCallback(async (id: number) => {
    const pendingSave = pendingSaves.current.get(id);
    if (pendingSave) {
      try {
        await pendingSave;
      } catch {
        // A falha é tratada pela tela que salvou; a leitura segue para o que está gravado.
      }
    }
  }, []);
  const onSaveStarted = useCallback((id: number, request: Promise<unknown>) => {
    pendingSaves.current.set(id, request);
    const clear = () => {
      if (pendingSaves.current.get(id) === request) pendingSaves.current.delete(id);
    };
    void request.then(clear, clear);
  }, []);

  return (
    <section aria-label={`Perfil de ${project.name}`} className="mt-4 rounded border border-zinc-800 p-3">
      <h2 className="text-sm font-semibold text-zinc-300">{project.name}</h2>
      <ProviderForm
        draft={draft}
        // O estado da chave é o do salvo: com outro endereço no campo, "este endereço" enganaria.
        saved={matches ? saved : null}
        ready={ready}
        saveDisabled={pending || sending}
        onDraft={provider.edit}
        onSave={provider.save}
        onSetKey={provider.storeKey}
        onClearKey={provider.clearKey}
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
        opening={opening}
        providerPending={pending}
        saved={saved}
        version={version}
        ready={ready}
        busy={busy}
        sending={sending}
        readLimits={readLimits}
        onSending={onSending}
        onSendFailed={provider.refresh}
        onEditing={onEditing}
        waitForSave={waitForSave}
        onSaveStarted={onSaveStarted}
      />
    </section>
  );
}
