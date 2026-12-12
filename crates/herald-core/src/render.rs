//! O texto de `herald scan` (ADR 0006, "Comando" e "Códigos de saída"). Sem E/S: recebe a raiz
//! resolvida e o `Scan` e devolve o texto e o código de saída, para testar sem processo.
//! Esqueleto da fatia 1b-2: ainda sem implementação.

use crate::scan::Scan;

/// O texto de stdout: cabeçalho com a raiz, listagem do usuário, listagem do prompt e resumo.
#[must_use]
pub fn render(_root: &[u8], _scan: &Scan) -> String {
    String::new()
}

/// O código de saída da varredura: 0 completa, 3 teto excedido, 4 incompleta (2 e o uso errado
/// são da CLI, que ainda não tem um `Scan`).
#[must_use]
pub fn exit_code(_scan: &Scan) -> u8 {
    255
}
