//! Captura de tela do herald: a fronteira da ADR 0004. `capture` abre o Chromium do sistema atrás
//! do proxy local (ADR 0005 T7, ADR 0012) e devolve o PNG, ou recusa dizendo por quê.

mod browser;
mod capture;
mod managed_policy;
mod options;
mod policy;
mod proxy;
mod write;

#[cfg(test)]
mod browser_tests;
#[cfg(test)]
mod capture_tests;
#[cfg(test)]
mod policy_tests;
#[cfg(test)]
mod proxy_tests;

pub use capture::{capture, Capture, CaptureError, Report};
pub use options::{CaptureOptions, MAX_HEIGHT, MAX_PAGE_HEIGHT, MAX_WIDTH, MIN_HEIGHT, MIN_WIDTH};
pub use policy::{Target, TargetError};
pub use write::write_png_new;
