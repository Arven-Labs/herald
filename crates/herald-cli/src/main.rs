//! CLI do herald. Na fatia 0 só imprime a versão; `herald scan <pasta>` entra na fatia 1 (ADR 0006).

fn main() {
    println!("herald {}", herald_core::version());
}
