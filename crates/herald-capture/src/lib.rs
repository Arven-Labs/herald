//! Captura de tela do herald. Por enquanto só o proxy local que decide para onde o navegador pode
//! ir (ADR 0005 T7, ADR 0012). Sozinho ele não protege: quem faz o navegador passar por ele são as
//! flags e o teste positivo, da fatia 5c.

// Esqueleto da rodada vermelha: sai na implementação.
#![allow(dead_code, unused_variables, unused_imports)]

mod policy;
mod proxy;

#[cfg(test)]
mod policy_tests;
#[cfg(test)]
mod proxy_tests;

pub use policy::{Refusal, Target, TargetError};
pub use proxy::{Entry, Outcome, Proxy, Requests};
