//! Cliente de chat compatível com OpenAI e chaveiro do sistema (ADR 0009, fatia 4b).
//!
//! É biblioteca e não conhece o Tauri nem o `herald-core`. O cliente (`openai`) fala só
//! `POST /chat/completions` em endpoints compatíveis com OpenAI (OpenAI e Ollama local, P-03):
//! chave de API fora de log, erro e `Debug`; sem redirecionamento; timeout e teto de resposta
//! contados nos bytes recebidos; erros fixos, sem ecoar corpo nem URL. O `keyring` guarda a
//! chave por conta (o herald usa `provedor@origem`) no Secret Service, falhando fechado quando não
//! há chaveiro (T9, ADR 0005).

#[cfg(not(target_os = "linux"))]
compile_error!(
    "herald-ai só suporta Linux (Secret Service; ADR 0006/0009: Windows e macOS são P-08 f)"
);

pub mod keyring;
pub mod openai;
