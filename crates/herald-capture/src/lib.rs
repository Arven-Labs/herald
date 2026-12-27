//! Captura de tela do herald: a fronteira da ADR 0004. `capture` abre o Chromium do sistema atrás
//! do proxy local (ADR 0005 T7, ADR 0012) e devolve o PNG, ou recusa dizendo por quê.

#![allow(dead_code, unused_variables)] // esqueleto da rodada vermelha

mod browser;
mod capture;
mod managed_policy;
mod policy;
mod proxy;

#[cfg(test)]
mod browser_tests;
#[cfg(test)]
mod capture_tests;
#[cfg(test)]
mod policy_tests;
#[cfg(test)]
mod proxy_tests;

pub use capture::{capture, Capture, CaptureError, Report};
pub use policy::{Target, TargetError};
