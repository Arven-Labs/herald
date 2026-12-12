//! Escape do que o herald escreve no terminal (ADR 0006, "Escape da saída"; ADR 0005, T12).
//!
//! Lista de permitidos: só letra, número, pontuação, símbolo e o espaço ASCII passam como estão;
//! o resto vira `\u{hex}`. Esqueleto da fatia 1b-2: ainda sem implementação.

/// Escreve `bytes` (um nome ou caminho, não necessariamente UTF-8) de forma segura para o terminal.
#[must_use]
pub fn escape(_bytes: &[u8]) -> String {
    String::new()
}
