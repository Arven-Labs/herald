import { useCallback, useRef, useState } from "react";
import {
  clearApiKey,
  errorText,
  getProvider,
  saveProvider,
  setApiKey,
  type ProviderConfig,
  type ProviderView,
} from "./api";

const EMPTY_DRAFT: ProviderConfig = { provider: "openai", base_url: "", model: "" };

export function configOf({ provider, base_url, model }: ProviderConfig): ProviderConfig {
  return { provider, base_url, model };
}

export function sameConfig(a: ProviderConfig, b: ProviderConfig): boolean {
  return a.provider === b.provider && a.base_url === b.base_url && a.model === b.model;
}

// O provedor é global e o estado dele mora no `App`: fechar o painel não pode esquecer um
// salvamento em voo, senão um painel novo mostraria o destino antigo como salvo.
export function useProvider() {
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
  const inFlight = useRef(false);
  // O rascunho atual fora do estado: a releitura decide sobre ele sem closure velha.
  const draftRef = useRef<ProviderConfig>(EMPTY_DRAFT);

  const reload = useCallback(async () => {
    const id = ++request.current;
    try {
      const view = await getProvider();
      if (id !== request.current) return;
      setSaved(view);
      if (view === null) return;
      const next = configOf(view);
      // Preserva o digitado só enquanto difere do relido; quando coincide, a releitura
      // sincroniza e solta o formulário (editar e desfazer não o prende).
      if (typed.current && !sameConfig(draftRef.current, next)) return;
      typed.current = false;
      draftRef.current = next;
      setDraft(next);
    } catch (failure) {
      if (id !== request.current) return;
      // Sem saber o que está salvo, nada que dependa do destino fica habilitado.
      setSaved(undefined);
      // O motivo da operação que falhou antes da releitura fica.
      setError((current) => current ?? errorText(failure));
    }
  }, []);

  // Toda operação do provedor: nada dele em paralelo, e o estado é relido no fim, com ou sem erro.
  async function operate(action: () => Promise<void>) {
    request.current++;
    inFlight.current = true;
    setPending(true);
    setError(null);
    setNotice(null);
    try {
      await action();
    } catch (failure) {
      setError(errorText(failure));
    }
    await reload();
    inFlight.current = false;
    setPending(false);
  }

  return {
    saved,
    draft,
    pending,
    error,
    notice,
    version,
    /** Relê o que está salvo. Com uma operação em voo não faz nada: ela relê ao terminar. */
    refresh() {
      if (inFlight.current) return;
      setError(null);
      setNotice(null);
      void reload();
    },
    edit(next: ProviderConfig) {
      draftRef.current = next;
      // Editar e desfazer não prende o formulário: a releitura volta a alcançá-lo.
      typed.current = saved == null || !sameConfig(next, saved);
      setDraft(next);
    },
    save() {
      setVersion((current) => current + 1);
      const target = draft;
      void operate(async () => {
        await saveProvider(target);
        // O que foi digitado durante o salvamento não é substituído pela releitura (P-17 (19));
        // se o rascunho final coincide com o que foi salvo, a releitura pode sincronizar.
        typed.current = !sameConfig(draftRef.current, target);
      });
    },
    storeKey(key: string) {
      if (saved == null) return;
      const expected = configOf(saved);
      void operate(async () => {
        setNotice((await setApiKey(key, expected)).notice);
      });
    },
    clearKey() {
      if (saved == null) return;
      const expected = configOf(saved);
      void operate(() => clearApiKey(expected));
    },
  };
}

export type Provider = ReturnType<typeof useProvider>;
