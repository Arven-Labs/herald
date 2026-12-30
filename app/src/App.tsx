import { useCallback, useEffect, useRef, useState } from "react";
import {
  importFolder,
  listProjects,
  openProject,
  removeProject,
  type ImportReply,
  type ProjectList,
  type ProjectView,
} from "./api";
import { CapturePanel } from "./CapturePanel";
import { FIELDS, parseLimits, type FieldValue, type LimitsInput } from "./limits";
import { ProfilePanel } from "./ProfilePanel";
import { useProvider } from "./useProvider";

const WAITING = "aguardando a escolha da pasta...";
const OPENING = "varrendo o projeto...";
const EMPTY_LIST = "Nenhum projeto registrado ainda.";
const LIST_READ_FAILED = "não foi possível ler a lista de projetos";
const LIST_UPDATE_FAILED = "não foi possível atualizar a lista de projetos";

// Tela da importação e da lista de projetos registrados. Tudo que vem do Rust entra por JSX
// (`{result}` num <pre>, nome e raiz na lista), nunca como HTML: nome de arquivo de repositório não
// confiável é só texto aqui (ADR 0005, T3 e T8). A janela não manda caminho: o seletor de pasta abre
// no Rust, e um projeto registrado se abre pelo id.
export function App() {
  const form = useRef<HTMLFormElement>(null);
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState("");
  const [projects, setProjects] = useState<ProjectView[]>([]);
  // Aviso fixo que vem da lista (registro recusado), o da última remoção (transitório, limpo no
  // início da ação seguinte) e o que vem da importação ou da abertura (teto cheio, registro
  // indisponível): são independentes, e todos os que estiverem aparecem.
  const [listNotice, setListNotice] = useState<string | null>(null);
  const [removeNotice, setRemoveNotice] = useState<string | null>(null);
  const [replyNotice, setReplyNotice] = useState<string | null>(null);
  const [listProblem, setListProblem] = useState<string | null>(null);
  // O projeto do painel do perfil é guardado inteiro: o painel não depende da lista, que pode ser
  // trocada por uma releitura que não traga o projeto (registro indisponível na montagem ou outro
  // processo removeu) enquanto um envio está em voo.
  const [panelProject, setPanelProject] = useState<ProjectView | null>(null);
  const [opening, setOpening] = useState(0);
  const [sending, setSending] = useState(false);
  // Remoção em voo: desabilita todos os Remover, para não disparar duas remoções concorrentes.
  const [removing, setRemoving] = useState(false);
  // Rascunho do perfil aberto: trocar de projeto ou remover este o jogaria fora.
  const [editing, setEditing] = useState(false);
  const provider = useProvider();
  // Salvamentos de perfil em voo por projeto: a releitura ao entrar ou voltar ao painel espera
  // a gravação mesmo que o painel tenha desmontado (Remover que falha e reabrir; P-17 (29)).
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
    pendingSaves.current.set(id, Promise.resolve());
    const clear = () => {
      if (pendingSaves.current.get(id) === request) pendingSaves.current.delete(id);
    };
    void request.then(clear, clear);
  }, []);

  // O provedor e o perfil só são lidos aqui: abrir o app não toca no chaveiro. Clicar de novo no
  // projeto aberto relê os dois, que é a saída depois de um erro de leitura.
  function openPanel(project: ProjectView) {
    setPanelProject(project);
    setOpening((current) => current + 1);
    provider.refresh();
  }

  // A lista normal (não-remoção) substitui o aviso transitório da remoção e preserva o aviso de
  // estado da lista. `projects: null` = registro não lido: preserva a lista atual (e, se a remoção
  // foi gravada, tira só a linha removida); lista lida e vazia continua esvaziando a tela.
  const showList = useCallback((list: ProjectList, removal = false, removedId?: number) => {
    if (list.projects !== null) {
      setProjects(list.projects);
    } else if (list.removed && removedId !== undefined) {
      setProjects((current) => current.filter((project) => project.id !== removedId));
    }
    if (removal) {
      setRemoveNotice(list.notice);
    } else {
      setListNotice(list.notice);
      setRemoveNotice(null);
    }
    setListProblem(null);
  }, []);

  // Só a resposta (ou o erro) da requisição mais recente vale: uma releitura antiga não pode
  // ressuscitar um projeto removido, nem um remover antigo apagar um projeto importado depois.
  const listSeq = useRef(0);
  // O `remove_project` em voo, para uma leitura iniciada depois dele esperar o DELETE commitar no
  // Rust antes de chamar `list_projects` (o `listSeq` só ordena pelo início no JS; P-14 (1)).
  const removalInFlight = useRef<Promise<void> | null>(null);
  const updateList = useCallback(
    async (
      read: () => Promise<ProjectList>,
      failure: string,
      removal = false,
      removedId?: number,
    ) => {
      const seq = ++listSeq.current;
      if (!removal && removalInFlight.current) {
        // `updateList` absorve o erro da remoção, então o promise resolve em sucesso e falha.
        await removalInFlight.current;
      }
      try {
        const list = await read();
        if (seq === listSeq.current) showList(list, removal, removedId);
      } catch {
        if (seq === listSeq.current) setListProblem(failure);
      }
    },
    [showList],
  );

  const refresh = useCallback(
    () => updateList(listProjects, LIST_READ_FAILED),
    [updateList],
  );

  useEffect(() => {
    void refresh();
  }, [refresh]);

  function readFields(): FieldValue[] {
    return FIELDS.map((name) => {
      const input = form.current?.elements.namedItem(name);
      if (!(input instanceof HTMLInputElement)) {
        throw new Error(`erro interno da tela: o campo ${name} não foi lido`);
      }
      return { name, value: input.value, badInput: input.validity.badInput };
    });
  }

  // Importar e abrir dividem tudo: tetos, espera, texto devolvido e aviso. `reread` diz se a lista
  // precisa ser relida depois (importar registra; abrir só muda a lista se o projeto sumiu).
  async function perform(
    waiting: string,
    action: (limits: LimitsInput) => Promise<ImportReply>,
    reread: (reply: ImportReply) => boolean,
  ) {
    setBusy(true);
    setResult(waiting);
    setRemoveNotice(null);
    setReplyNotice(null);
    try {
      const reply = await action(parseLimits(readFields()));
      setResult(reply.text);
      setReplyNotice(reply.notice);
      if (reread(reply)) await refresh();
    } catch (error) {
      setResult(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
    }
  }

  const run = () => perform(WAITING, importFolder, () => true);
  const open = (id: number) =>
    perform(OPENING, (limits) => openProject(id, limits), (reply) => reply.kind === "project_not_found");

  async function remove(id: number) {
    // O painel fecha antes de o Rust responder.
    setPanelProject((current) => (current?.id === id ? null : current));
    setRemoveNotice(null);
    setRemoving(true);
    const removal = updateList(() => removeProject(id), LIST_UPDATE_FAILED, true, id);
    removalInFlight.current = removal;
    try {
      await removal;
    } finally {
      if (removalInFlight.current === removal) removalInFlight.current = null;
      setRemoving(false);
    }
  }

  const showEmpty =
    projects.length === 0 && listNotice === null && removeNotice === null && listProblem === null;

  return (
    <main className="min-h-screen bg-zinc-950 p-6 text-zinc-100">
      <h1 className="text-xl font-semibold">herald</h1>
      <p className="mt-2 text-sm text-zinc-400">
        Escolha uma pasta para ver o que o herald leria dela. Tetos em branco usam o padrão do núcleo.
      </p>
      <section className="mt-4">
        <h2 className="text-sm font-semibold text-zinc-300">Projetos registrados</h2>
        {listNotice !== null && <p role="status" className="mt-1 text-sm text-amber-400">{listNotice}</p>}
        {removeNotice !== null && <p role="status" className="mt-1 text-sm text-amber-400">{removeNotice}</p>}
        {listProblem !== null && <p role="status" className="mt-1 text-sm text-amber-400">{listProblem}</p>}
        {showEmpty && <p className="mt-1 text-sm text-zinc-500">{EMPTY_LIST}</p>}
        {projects.length > 0 && (
          <ul aria-label="Projetos registrados" className="mt-2 space-y-2">
            {projects.map((project) => (
              <li
                key={project.id}
                className="flex items-center justify-between gap-3 rounded border border-zinc-800 bg-zinc-900 px-3 py-2"
              >
                <span className="min-w-0">
                  <span className="block truncate text-sm font-medium">{project.name}</span>
                  <span className="block truncate font-mono text-xs text-zinc-400">{project.root}</span>
                </span>
                <span className="flex shrink-0 gap-2">
                  <button
                    type="button"
                    aria-label={`Abrir ${project.name}`}
                    disabled={busy}
                    onClick={() => void open(project.id)}
                    className="rounded bg-indigo-600 px-3 py-1 text-xs font-medium text-white hover:bg-indigo-500 disabled:opacity-50"
                  >
                    Abrir
                  </button>
                  <button
                    type="button"
                    aria-label={`Perfil de ${project.name}`}
                    disabled={sending || editing}
                    onClick={() => openPanel(project)}
                    className="rounded border border-zinc-700 px-3 py-1 text-xs text-zinc-300 hover:bg-zinc-800 disabled:opacity-50"
                  >
                    Perfil
                  </button>
                  <button
                    type="button"
                    aria-label={`Remover ${project.name}`}
                    disabled={removing || ((sending || editing) && panelProject?.id === project.id)}
                    onClick={() => void remove(project.id)}
                    className="rounded border border-zinc-700 px-3 py-1 text-xs text-zinc-300 hover:bg-zinc-800 disabled:opacity-50"
                  >
                    Remover
                  </button>
                </span>
              </li>
            ))}
          </ul>
        )}
      </section>
      {panelProject !== null && (
        <ProfilePanel
          project={panelProject}
          provider={provider}
          opening={opening}
          busy={busy}
          sending={sending}
          readLimits={() => parseLimits(readFields())}
          onSending={setSending}
          onEditing={setEditing}
          waitForSave={waitForSave}
          onSaveStarted={onSaveStarted}
        />
      )}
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
        onClick={() => void run()}
        className="mt-4 rounded bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-500 disabled:opacity-50"
      >
        Escolher pasta e varrer
      </button>
      {replyNotice !== null && <p role="status" className="mt-3 text-sm text-amber-400">{replyNotice}</p>}
      <pre className="mt-4 overflow-auto rounded border border-zinc-800 bg-zinc-900 p-3 font-mono text-xs whitespace-pre-wrap">
        {result}
      </pre>
      <CapturePanel />
    </main>
  );
}
