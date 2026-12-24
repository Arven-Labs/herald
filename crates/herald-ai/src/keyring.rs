//! Chaveiro do sistema (Linux Secret Service) para a chave de API (ADR 0009, T9 da ADR 0005).
//!
//! A chave é guardada por provedor com o serviço fixo [`SERVICE`] e a conta que o chamador passa no
//! lugar do usuário (o herald usa `provedor@esquema://host[:porta]`, ADR 0010). Itens
//! novos vão para a coleção padrão; a leitura, a atualização e o apagamento procuram em todas as
//! coleções (comportamento da store 2.0.0). O chaveiro é aberto uma vez em [`Keyring::system`]; sem
//! Secret Service a abertura falha fechada com [`Error::Unavailable`] e o chamador (fatia 4c)
//! segue sem gravar a chave, pedindo-a a cada sessão. Nenhum texto do `zbus`/`keyring-core` sai
//! daqui, e a chave nunca aparece em erro ou `Debug`.

use std::fmt;
use std::sync::Arc;

use keyring_core::{CredentialStore, Entry, Error as CoreError};
use zbus_secret_service_keyring_store::Store;

/// Serviço fixo das entradas do herald no chaveiro.
pub const SERVICE: &str = "herald";

/// Erros do chaveiro. Texto fixo; nunca o texto da dependência nem a chave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// O chaveiro não inicializou (sem Secret Service) ou a conexão caiu.
    Unavailable,
    /// O chaveiro existe, mas está bloqueado ou recusou o acesso.
    Locked,
    /// Resposta inesperada do chaveiro.
    Failed,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::Unavailable => "o chaveiro do sistema está indisponível",
            Self::Locked => "o chaveiro do sistema está bloqueado ou recusou o acesso",
            Self::Failed => "não foi possível usar o chaveiro do sistema",
        };
        f.write_str(text)
    }
}

impl std::error::Error for Error {}

/// Chaveiro aberto do sistema. As operações são síncronas: fora do executor async (a fatia 4c
/// deve chamá-las de uma thread bloqueante, não de um comando async do Tauri).
pub struct Keyring {
    store: Arc<CredentialStore>,
}

impl Keyring {
    /// Abre o Secret Service e devolve o chaveiro; sem ele, falha fechado com `Unavailable`.
    ///
    /// # Errors
    /// `Unavailable` quando o `Store::new` da store do Linux não conecta (sem D-Bus/daemon).
    pub fn system() -> Result<Self, Error> {
        let store = Store::new().map_err(|_| Error::Unavailable)?;
        let store: Arc<CredentialStore> = store;
        Ok(Self { store })
    }

    fn entry(&self, provider: &str) -> Result<Entry, Error> {
        Entry::new_in_store(&self.store, SERVICE, provider).map_err(|_| Error::Failed)
    }

    /// Lê a chave da conta; não ter chave é `Ok(None)`, não erro.
    ///
    /// # Errors
    /// `Unavailable`, `Locked` ou `Failed` vindo do chaveiro.
    pub fn get(&self, provider: &str) -> Result<Option<String>, Error> {
        let entry = self.entry(provider)?;
        match entry.get_password() {
            Ok(key) => Ok(Some(key)),
            Err(CoreError::NoEntry) => Ok(None),
            Err(error) => Err(map_error(&error)),
        }
    }

    /// Grava (ou substitui) a chave da conta.
    ///
    /// # Errors
    /// `Unavailable`, `Locked` ou `Failed` vindo do chaveiro; a chave não é gravada.
    pub fn set(&self, provider: &str, key: &str) -> Result<(), Error> {
        let entry = self.entry(provider)?;
        entry.set_password(key).map_err(|error| map_error(&error))
    }

    /// Apaga a chave da conta; não haver chave é `Ok(())`.
    ///
    /// # Errors
    /// `Unavailable`, `Locked` ou `Failed` vindo do chaveiro.
    pub fn remove(&self, provider: &str) -> Result<(), Error> {
        let entry = self.entry(provider)?;
        match entry.delete_credential() {
            Ok(()) | Err(CoreError::NoEntry) => Ok(()),
            Err(error) => Err(map_error(&error)),
        }
    }

    /// Chaveiro sobre uma store já aberta, só para testes (`cfg(test)` ou feature `testing`,
    /// habilitada em dev-dependencies da casca). A produção usa [`Keyring::system`], que abre o
    /// Secret Service e falha fechado sem ele.
    #[cfg(any(test, feature = "testing"))]
    #[must_use]
    pub fn from_store(store: Arc<CredentialStore>) -> Self {
        Self { store }
    }
}

/// Traduz os erros do `keyring-core` para os três textos fixos do herald.
fn map_error(error: &CoreError) -> Error {
    match error {
        CoreError::NoStorageAccess(_) => Error::Locked,
        CoreError::PlatformFailure(_) => Error::Unavailable,
        _ => Error::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    const CHILD_ENV: &str = "HERALD_AI_KEYRING_CHILD";

    fn mock_keyring() -> (Keyring, Arc<keyring_core::mock::Store>) {
        let store = keyring_core::mock::Store::new().unwrap();
        let trait_store: Arc<CredentialStore> = store.clone();
        (Keyring::from_store(trait_store), store)
    }

    fn mock_cred(
        store: &Arc<keyring_core::mock::Store>,
        provider: &str,
    ) -> Arc<keyring_core::mock::Cred> {
        let trait_store: Arc<CredentialStore> = store.clone();
        let _ = Entry::new_in_store(&trait_store, SERVICE, provider).unwrap();
        let guard = store.inner.lock().unwrap();
        let creds = guard.borrow();
        creds
            .iter()
            .find(|cred| cred.specifiers.0 == SERVICE && cred.specifiers.1 == provider)
            .cloned()
            .expect("credencial do mock")
    }

    fn sem_acesso() -> CoreError {
        CoreError::NoStorageAccess(Box::new(std::io::Error::other("detalhe")))
    }

    fn falha_plataforma() -> CoreError {
        CoreError::PlatformFailure(Box::new(std::io::Error::other("detalhe")))
    }

    #[test]
    fn stores_reads_replaces_and_removes_a_key_per_provider() {
        let (keyring, store) = mock_keyring();
        let trait_store: Arc<CredentialStore> = store.clone();
        assert_eq!(keyring.get("openai").unwrap(), None);
        keyring.set("openai", "chave-a").unwrap();
        keyring.set("ollama", "chave-b").unwrap();
        assert_eq!(keyring.get("openai").unwrap().as_deref(), Some("chave-a"));
        assert_eq!(keyring.get("ollama").unwrap().as_deref(), Some("chave-b"));
        keyring.set("openai", "chave-c").unwrap();
        assert_eq!(keyring.get("openai").unwrap().as_deref(), Some("chave-c"));

        let raw = Entry::new_in_store(&trait_store, SERVICE, "openai").unwrap();
        assert_eq!(raw.get_password().unwrap(), "chave-c");
        let outro = Entry::new_in_store(&trait_store, "outro", "openai").unwrap();
        assert!(matches!(outro.get_password(), Err(CoreError::NoEntry)));

        keyring.remove("openai").unwrap();
        assert_eq!(keyring.get("openai").unwrap(), None);
        assert_eq!(keyring.get("ollama").unwrap().as_deref(), Some("chave-b"));
        keyring.remove("openai").unwrap();
    }

    #[test]
    fn errors_reach_each_operation() {
        let (keyring, store) = mock_keyring();
        keyring.set("openai", "chave-boa").unwrap();
        let cred = mock_cred(&store, "openai");
        let mut errados = Vec::new();

        cred.set_error(sem_acesso());
        let obtido = keyring.get("openai").unwrap_err();
        if obtido != Error::Locked {
            errados.push(format!("get NoStorageAccess: {obtido:?}"));
        }
        cred.set_error(falha_plataforma());
        let obtido = keyring.set("openai", "outra").unwrap_err();
        if obtido != Error::Unavailable {
            errados.push(format!("set PlatformFailure: {obtido:?}"));
        }
        cred.set_error(CoreError::BadEncoding(vec![0xff]));
        let obtido = keyring.remove("openai").unwrap_err();
        if obtido != Error::Failed {
            errados.push(format!("remove BadEncoding: {obtido:?}"));
        }
        cred.set_error(sem_acesso());
        let obtido = keyring.set("openai", "outra").unwrap_err();
        if obtido != Error::Locked {
            errados.push(format!("set NoStorageAccess: {obtido:?}"));
        }
        cred.set_error(falha_plataforma());
        let obtido = keyring.get("openai").unwrap_err();
        if obtido != Error::Unavailable {
            errados.push(format!("get PlatformFailure: {obtido:?}"));
        }
        cred.set_error(CoreError::Invalid("campo".into(), "motivo".into()));
        let obtido = keyring.remove("openai").unwrap_err();
        if obtido != Error::Failed {
            errados.push(format!("remove Invalid: {obtido:?}"));
        }
        cred.set_error(sem_acesso());
        let obtido = keyring.remove("openai").unwrap_err();
        if obtido != Error::Locked {
            errados.push(format!("remove NoStorageAccess: {obtido:?}"));
        }
        cred.set_error(falha_plataforma());
        let obtido = keyring.remove("openai").unwrap_err();
        if obtido != Error::Unavailable {
            errados.push(format!("remove PlatformFailure: {obtido:?}"));
        }
        assert!(errados.is_empty(), "{errados:#?}");
        assert_eq!(keyring.get("openai").unwrap().as_deref(), Some("chave-boa"));
    }

    #[test]
    fn maps_errors_without_store_text() {
        let inner = || -> keyring_core::error::PlatformError {
            Box::new(std::io::Error::other("detalhe-interno-do-store"))
        };
        let mut errados = Vec::new();
        let casos: Vec<(CoreError, Error)> = vec![
            (CoreError::NoStorageAccess(inner()), Error::Locked),
            (CoreError::PlatformFailure(inner()), Error::Unavailable),
            (CoreError::BadEncoding(vec![1, 2]), Error::Failed),
            (
                CoreError::Invalid("campo".into(), "motivo".into()),
                Error::Failed,
            ),
            (CoreError::TooLong("campo".into(), 1), Error::Failed),
            (CoreError::NoDefaultStore, Error::Failed),
            (
                CoreError::NotSupportedByStore("motivo".into()),
                Error::Failed,
            ),
        ];
        for (entrada, esperado) in casos {
            let obtido = map_error(&entrada);
            if obtido != esperado {
                errados.push(format!(
                    "{:?} -> {:?}, esperado {:?}",
                    entrada, obtido, esperado
                ));
            }
            let texto = format!("{obtido} {obtido:?}");
            if texto.contains("detalhe-interno-do-store") {
                errados.push(format!("vazou texto do store: {texto}"));
            }
        }
        assert!(errados.is_empty(), "{errados:#?}");
        assert_eq!(
            Error::Unavailable.to_string(),
            "o chaveiro do sistema está indisponível"
        );
        assert_eq!(
            Error::Locked.to_string(),
            "o chaveiro do sistema está bloqueado ou recusou o acesso"
        );
        assert_eq!(
            Error::Failed.to_string(),
            "não foi possível usar o chaveiro do sistema"
        );
    }

    #[test]
    fn system_keyring_without_dbus_fails_closed() {
        if std::env::var_os(CHILD_ENV).is_some() {
            let erro = Keyring::system().err().expect("sem D-Bus deve falhar");
            assert_eq!(erro, Error::Unavailable);
            assert_eq!(erro.to_string(), "o chaveiro do sistema está indisponível");
            let segundo = Keyring::system().err().expect("2ª chamada também falha");
            assert_eq!(segundo, Error::Unavailable);
            println!("FILHO_OK");
            return;
        }
        let exe = std::env::current_exe().unwrap();
        let saida = Command::new(exe)
            .args([
                "--exact",
                "keyring::tests::system_keyring_without_dbus_fails_closed",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CHILD_ENV, "1")
            .env(
                "DBUS_SESSION_BUS_ADDRESS",
                "unix:path=/tmp/herald-ai-sessao-inexistente",
            )
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&saida.stdout);
        let stderr = String::from_utf8_lossy(&saida.stderr);
        assert!(
            saida.status.success() && stdout.contains("FILHO_OK"),
            "filho falhou: status={:?}\nstdout={stdout}\nstderr={stderr}",
            saida.status
        );
    }
}
