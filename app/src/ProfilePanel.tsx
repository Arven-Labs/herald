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
  /** Espera o salvamento em voo deste projeto terminar antes de reler o perfil. */
  waitForSave: (id: number) => Promise<void>;
  /** Registra o pedido de salvamento para uma releitura futura esperar por ele. */
  onSaveStarted: (id: number, request: Promise<unknown>) => void;
}

// O provedor é global (`useProvider`); o que é do projeto (prévia e perfil) fica em
// `ProjectProfile`, recriado a cada projeto. A confirmação usa o provedor lido do Rust, nunca o
// digitado, e o Rust recusa o envio se o salvo já for outro. Os salvamentos de perfil em voo ficam
// no `App`, para a releitura esperar a gravação mesmo se o painel desmontar (P-17 (29)).
export function ProfilePanel(props: Props) {
  const { project, provider, opening, busy, sending, readLimits, onSending, onEditing } = props;
  const { waitForSave, onSaveStarted } = props;
  const { saved, draft, pending, error, notice, version } = provider;
  const matches = saved != null && sameConfig(saved, draft);
  const ready = matches && !pending && !sending;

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
