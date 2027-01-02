import { useCallback, useEffect, useRef, useState } from "react";
import {
  errorText,
  exportMarketing,
  generateMarketing,
  generateProfile,
  loadProfile,
  previewProfile,
  regenerateSection,
  saveProfile,
  type MarketingLanguage,
  type MarketingPack,
  type MarketingStyle,
  type Preview,
  type ProductProfile,
  type ProviderConfig,
  type ProviderView,
  type SectionKey,
  EXPORT_SECRET,
} from "./api";
import type { LimitsInput } from "./limits";
import { MarketingPanel, type Exported } from "./MarketingPanel";
import { profileInvalidText, profileTooLargeText, sameContent, SECTION_LABELS } from "./profile";
import { ProfileEditor } from "./ProfileEditor";
import { ProfileProposal, takeFocus } from "./ProfileProposal";
import { ProfileView } from "./ProfileView";
import { configOf, sameConfig } from "./useProvider";

const BUTTON = "rounded border border-zinc-700 px-3 py-1 text-xs text-zinc-200 hover:bg-zinc-800 disabled:opacity-50";

/** A prévia mostrada, com os tetos que a fizeram e o provedor (e a versão) em que foi pedida. */
interface Shown extends Preview {
  limits: LimitsInput;
  provider: ProviderConfig;
  version: number;
  /** Presente quando o envio é para regenerar uma seção só. */
  section?: SectionKey;
}

/** A pergunta dos textos, com o que a tela mostrava ao abri-la. */
interface Asked {
  profile: ProductProfile;
  provider: ProviderConfig;
  version: number;
}

/** Os textos gerados, com o perfil, o idioma e o estilo de que saíram. */
interface Written {
  profile: ProductProfile;
  language: MarketingLanguage;
  style: MarketingStyle;
  pack: MarketingPack;
}

/** O rascunho aberto: uma edição ou, com `section`, a proposta de uma regeneração. */
interface Draft {
  base: ProductProfile;
  draft: ProductProfile;
  section?: SectionKey;
}

interface Props {
  id: number;
  opening: number;
  providerPending: boolean;
  saved: ProviderView | null | undefined;
  version: number;
  ready: boolean;
  busy: boolean;
  sending: boolean;
  readLimits: () => LimitsInput;
  onSending: (sending: boolean) => void;
  onSendFailed: () => void;
  /** Há um rascunho aberto: o `App` trava o que o jogaria fora. */
  onEditing: (editing: boolean) => void;
  /** Espera o salvamento em voo deste projeto terminar antes de reler o perfil. */
  waitForSave: (id: number) => Promise<void>;
  /** Registra o pedido de salvamento para uma releitura futura esperar por ele. */
  onSaveStarted: (id: number, request: Promise<unknown>) => void;
}

// Endereço, modelo e host vêm de quem configurou: `bdi` impede que um controle de direção neles
// reordene o resto da frase. O host é o que o cliente vai contatar, já interpretado.
function Destination({ files, view }: { files: number; view: ProviderView }) {
  const what = files === 1 ? "deste arquivo" : `destes ${files} arquivos`;
  return (
    <>
      <p className="mt-2 text-zinc-200">
        Enviar o caminho e o conteúdo {what} para <bdi>{view.base_url}</bdi> (modelo <bdi>{view.model}</bdi>)?
      </p>
      <p className="text-zinc-400">
        Destino real: <bdi>{view.origin}</bdi>
      </p>
    </>
  );
}

// Prévia, envio e perfil de UM projeto. O texto do perfil, os caminhos e os erros entram só por JSX
// (ADR 0005, T3).
export function ProjectProfile(props: Props) {
  const { id, opening, providerPending, saved, version } = props;
  const { ready, busy, sending, readLimits, onSending, onSendFailed, onEditing } = props;
  const { waitForSave, onSaveStarted } = props;
  // `undefined`: ainda não lido (ou a leitura falhou). `null`: o projeto não tem perfil.
  const [profile, setProfile] = useState<ProductProfile | null | undefined>(undefined);
  const [preview, setPreview] = useState<Shown | null>(null);
  const [previewing, setPreviewing] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  // `focus`: o pedido saiu dos botões de uma seção, lá embaixo, e a recusa aparece no topo.
  const [error, setError] = useState<{ text: string; focus: boolean } | null>(null);
  // Só vale a resposta da leitura mais nova, e nenhuma que chegue depois de uma geração.
  const latest = useRef(0);
  // `base` é o perfil como foi lido ao entrar na edição, ou como estava quando a regeneração saiu:
  // vai ao Rust como o esperado.
  const [edit, setEdit] = useState<Draft | null>(null);
  const [saving, setSaving] = useState(false);
  // Separado de `error`, que uma operação do provedor apaga.
  const [saveError, setSaveError] = useState<string | null>(null);
  const editing = edit !== null;
  // Uma edição que começasse durante a releitura partiria do perfil velho.
  const [reading, setReading] = useState(false);
  const [language, setLanguage] = useState<MarketingLanguage>("pt-BR");
  const [style, setStyle] = useState<MarketingStyle>("technical");
  const [asked, setAsked] = useState<Asked | null>(null);
  // Os textos não são guardados: valem enquanto o perfil de que saíram for o da tela.
  const [written, setWritten] = useState<Written | null>(null);
  // Aqui, e não no painel: "Editar" o desmonta com o seletor ainda aberto.
  const [exporting, setExporting] = useState(false);
  const [exported, setExported] = useState<Exported | null>(null);
  // Os textos para os quais a caixa do perfil foi marcada: textos novos voltam desmarcados.
  const [profileFor, setProfileFor] = useState<MarketingPack | null>(null);
  // O que a caixa mostra é o que o export envia; a cópia em ref vale para a resposta que chega
  // depois de desmarcar com o seletor aberto.
  const includeProfile = written !== null && profileFor === written.pack;
  const includeProfileRef = useRef(includeProfile);
  useEffect(() => {
    includeProfileRef.current = includeProfile;
  }, [includeProfile]);
  useEffect(() => {
    if (profile != null && written !== null && !sameContent(written.profile, profile)) setWritten(null);
  }, [profile, written]);

  const read = useCallback(async (waitForPendingSave = false) => {
    const turn = ++latest.current;
    setReading(true);
    if (waitForPendingSave) await waitForSave(id);
    try {
      const stored = await loadProfile(id);
      if (turn !== latest.current) return;
      setProfile(stored);
      setLoadError(null);
    } catch (failure) {
      if (turn !== latest.current) return;
      setLoadError(errorText(failure));
      // A pergunta não volta sozinha quando a leitura voltar.
      setAsked(null);
    }
    setReading(false);
  }, [id, waitForSave]);

  // O perfil que acaba de ser gravado passa à frente de qualquer leitura em voo.
  function show(stored: ProductProfile) {
    latest.current++;
    setReading(false);
    setLoadError(null);
    setProfile(stored);
  }

  useEffect(() => {
    // Entrar ou voltar ao painel espera o salvamento em voo: um save de antes de trocar de
    // projeto pode commitar depois de a releitura nova já ter lido o perfil antigo (P-17 (29)).
    void read(true);
  }, [read, opening]);

  useEffect(() => {
    onEditing(editing);
    return () => onEditing(false);
  }, [editing, onEditing]);

  function startEdit(stored: ProductProfile) {
    setPreview(null);
    setAsked(null);
    setError(null);
    setSaveError(null);
    setEdit({ base: stored, draft: stored });
  }

  async function save({ base, draft }: Draft) {
    setSaving(true);
    setSaveError(null);
    try {
      const request = saveProfile(id, draft, base);
      onSaveStarted(id, request);
      await request;
      show(draft);
      setEdit(null);
    } catch (failure) {
      // Depois de "Cancelar" não há rascunho, e o aviso só aparece dentro da edição.
      setSaveError(errorText(failure));
    } finally {
      setSaving(false);
    }
  }

  // O perfil que estava na tela pode não ser mais o salvo: só volta o que for relido.
  function cancel() {
    setEdit(null);
    setProfile(undefined);
    // Sem esperar save em voo: nesta mesma instância o `show(draft)` incrementa `latest` e já
    // passa à frente desta leitura; a espera é para a montagem nova depois de trocar de painel.
    void read();
  }

  // Num efeito, e não num `ref`: a recusa repetida sem espera (teto inválido) não tira o aviso da
  // tela, e cada recusa é um objeto novo.
  const errorBox = useRef<HTMLParagraphElement>(null);
  useEffect(() => {
    if (error?.focus) takeFocus(errorBox.current);
  }, [error]);

  // O erro de uma prévia ou de um envio não sobrevive a um clique em "Perfil" nem ao início de uma
  // operação do provedor, que é como se resolve a causa dele. O fim da operação não o apaga: uma
  // prévia que falhou enquanto ela rodava continua na tela.
  useEffect(() => {
    setError(null);
  }, [opening]);
  const providerPendingBefore = useRef(providerPending);
  useEffect(() => {
    if (providerPending && !providerPendingBefore.current) setError(null);
    providerPendingBefore.current = providerPending;
  }, [providerPending]);

  async function ask(section?: SectionKey) {
    if (saved == null) return;
    const provider = configOf(saved);
    setPreview(null);
    setAsked(null);
    setError(null);
    setPreviewing(true);
    try {
      const limits = readLimits();
      setPreview({ ...(await previewProfile(id, limits)), limits, provider, version, section });
    } catch (failure) {
      setError({ text: errorText(failure), focus: section !== undefined });
    } finally {
      setPreviewing(false);
    }
  }

  async function send(shown: Shown) {
    // O perfil de agora: se o salvo mudar durante a espera, aceitar a proposta dá conflito.
    const base = profile;
    onSending(true);
    setError(null);
    try {
      const { limits, token, provider, section } = shown;
      if (section === undefined) {
        show(await generateProfile(id, limits, token, provider));
      } else if (base != null) {
        const value = await regenerateSection(id, section, limits, token, provider);
        setSaveError(null);
        setEdit({ base, draft: { ...base, [section]: value }, section });
      }
    } catch (failure) {
      setError({ text: errorText(failure), focus: shown.section !== undefined });
      // A recusa pode ser porque o provedor salvo é outro: o painel passa a mostrá-lo.
      onSendFailed();
      // A geração também é recusada quando o perfil salvo mudou: a tela passa a mostrar o salvo.
      // Espera um salvamento em voo: esta leitura passa à frente da de entrada no painel.
      if (shown.section === undefined && id < 0) void read(true);
    } finally {
      setPreview(null);
      onSending(false);
    }
  }

  function askMarketing(shownProfile: ProductProfile) {
    if (saved == null) return;
    setPreview(null);
    setError(null);
    // A falha da exportação já foi vista; ao lado de textos novos pareceria falar deles.
    setExported((last) => (last !== null && "error" in last ? null : last));
    setAsked({ profile: shownProfile, provider: configOf(saved), version });
  }

  async function sendMarketing(question: Asked) {
    onSending(true);
    setError(null);
    try {
      const pack = await generateMarketing(id, language, style, question.provider, question.profile);
      setWritten({ profile: question.profile, language, style, pack });
    } catch (failure) {
      setError({ text: errorText(failure), focus: true });
      // A recusa pode ser porque o provedor ou o perfil salvos são outros: os dois são relidos.
      onSendFailed();
      void read();
    } finally {
      setAsked(null);
      onSending(false);
    }
  }

  async function exportTexts({ profile: from, language, style, pack }: Written, withProfile: boolean) {
    setExporting(true);
    setExported(null);
    try {
      const path = await exportMarketing(
        from.identity.product_name.text,
        language,
        style,
        pack,
        withProfile ? from : null,
      );
      if (path !== null) setExported({ pack, path, withProfile });
    } catch (failure) {
      const error = errorText(failure);
      // A recusa por segredo manda desmarcar a caixa destes textos: sai junto com eles, e não
      // aparece se a caixa já foi desmarcada enquanto o seletor estava aberto.
      setExported(
        error === EXPORT_SECRET
          ? includeProfileRef.current
            ? { error, pack }
            : null
          : { error },
      );
    } finally {
      setExporting(false);
    }
  }

  function toggleIncludeProfile(include: boolean) {
    setProfileFor(include && written !== null ? written.pack : null);
    includeProfileRef.current = include && written !== null;
    if (!include) {
      setExported((last) =>
        last !== null &&
        "error" in last &&
        last.error === EXPORT_SECRET &&
        last.pack === written?.pack
          ? null
          : last,
      );
    }
  }

  const question =
    asked !== null &&
    asked.version === version &&
    saved != null &&
    sameConfig(asked.provider, saved) &&
    profile != null &&
    sameContent(asked.profile, profile)
      ? asked
      : null;

  // A confirmação vale só enquanto o salvo é o da hora da prévia: uma releitura que traga outro
  // destino a tira da tela, em vez de trocar o endereço dentro da pergunta.
  const shown =
    preview !== null && preview.version === version && saved != null && sameConfig(preview.provider, saved)
      ? preview
      : null;
  // Sem perfil, ou sem ter conseguido relê-lo, não há do que partir para regenerar uma seção.
  const noBase = shown?.section !== undefined && (reading || loadError !== null || profile == null);
  // O mesmo texto que o Rust dará para o campo, sem precisar da ida ao Rust para descobrir o campo;
  // o teto de bytes vem antes, como em `profile_from_value`.
  const tooLarge = edit !== null ? profileTooLargeText(edit.draft) : null;
  const draftError =
    edit !== null && edit.section === undefined ? (tooLarge ?? profileInvalidText(edit.draft)) : null;

  return (
    <div className="mt-3 text-sm">
      <button
        type="button"
        disabled={!ready || busy || previewing || editing || saving}
        onClick={() => void ask()}
        className={BUTTON}
      >
        Ver o que será enviado
      </button>
      {shown !== null && saved != null && (
        <div className="mt-2" tabIndex={-1} ref={shown.section === undefined ? undefined : takeFocus}>
          {shown.section !== undefined && (
            <p className="mb-2 text-zinc-200">
              {`Regenerar só a seção ${SECTION_LABELS[shown.section]}. O texto do seu perfil não é enviado.`}
            </p>
          )}
          <ul className="font-mono text-xs whitespace-pre-wrap text-zinc-400">
            {shown.files.map((file) => (
              <li key={file.path}>{`${file.path} (${file.size} B)`}</li>
            ))}
          </ul>
          <Destination files={shown.files.length} view={saved} />
          <div className="mt-2 flex gap-2">
            <button
              type="button"
              disabled={!ready || busy || noBase}
              onClick={() => void send(shown)}
              className={BUTTON}
            >
              Enviar
            </button>
            <button type="button" disabled={sending} onClick={() => setPreview(null)} className={BUTTON}>
              Cancelar
            </button>
          </div>
        </div>
      )}
      {sending && <p role="status" className="mt-2 text-zinc-400">enviando...</p>}
      {error !== null && (
        <p role="status" tabIndex={-1} ref={errorBox} className="mt-2 text-amber-400">
          {error.text}
        </p>
      )}
      {loadError !== null && <p role="status" className="mt-2 text-amber-400">{loadError}</p>}
      {profile === null && <p className="mt-2 text-zinc-500">Este projeto ainda não tem perfil.</p>}
      {edit?.section !== undefined ? (
        <ProfileProposal
          section={edit.section}
          before={edit.base}
          after={edit.draft}
          saving={saving}
          error={tooLarge ?? saveError}
          blocked={tooLarge !== null}
          onAccept={() => void save(edit)}
          onCancel={cancel}
        />
      ) : edit !== null ? (
        <>
          <div className="sticky top-0 mt-2 bg-zinc-950 py-2">
            <div className="flex gap-2">
              <button
                type="button"
                disabled={saving || draftError !== null}
                onClick={() => void save(edit)}
                className={BUTTON}
              >
                Salvar
              </button>
              {/* Nunca desabilitado: é a saída da trava que o rascunho põe no `App`. */}
              <button type="button" onClick={cancel} className={BUTTON}>
                Cancelar
              </button>
            </div>
            {draftError !== null && (
              <p role="status" className="mt-2 text-amber-400">
                {draftError}
              </p>
            )}
            {saveError !== null && <p role="status" className="mt-2 text-amber-400">{saveError}</p>}
          </div>
          <ProfileEditor
            draft={edit.draft}
            disabled={saving}
            onChange={(draft) => setEdit({ ...edit, draft })}
          />
        </>
      ) : (
        profile != null && (
          <>
            {shown?.section === undefined && (
              <p className="mt-2 text-zinc-400">Gerar de novo substitui o perfil guardado.</p>
            )}
            <button
              type="button"
              disabled={sending || previewing || saving || reading}
              onClick={() => startEdit(profile)}
              className={`${BUTTON} mt-2`}
            >
              Editar
            </button>
            <MarketingPanel
              language={language}
              style={style}
              onLanguage={(next) => {
                setLanguage(next);
                setAsked(null);
              }}
              onStyle={(next) => {
                setStyle(next);
                setAsked(null);
              }}
              disabled={!ready || busy || previewing || saving || reading || loadError !== null}
              onAsk={() => askMarketing(profile)}
              question={question !== null && saved != null ? saved : null}
              confirmDisabled={!ready || busy || reading}
              cancelDisabled={sending}
              onConfirm={() => {
                if (question !== null) void sendMarketing(question);
              }}
              onCancel={() => setAsked(null)}
              pack={written !== null && sameContent(written.profile, profile) ? written.pack : null}
              exporting={exporting}
              exported={exported}
              includeProfile={includeProfile}
              onIncludeProfile={toggleIncludeProfile}
              onExport={() => {
                if (written !== null) void exportTexts(written, includeProfile);
              }}
            />
            <ProfileView
              profile={profile}
              regenerateDisabled={
                !ready || busy || previewing || saving || reading || loadError !== null
              }
              onRegenerate={(section) => void ask(section)}
            />
          </>
        )
      )}
    </div>
  );
}
