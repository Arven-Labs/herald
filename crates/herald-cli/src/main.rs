//! CLI do herald. Esqueleto da fatia 1b-2: `herald scan <pasta>` ainda não existe (ADR 0006); só
//! imprime a versão.

fn main() {
    println!("herald {}", herald_core::version());
}
