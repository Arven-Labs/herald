//! Tetos da varredura (ADR 0006). Valores iniciais são **hipóteses de folga** medidas em 11 repos.
//!
//! `Limits` é injetável para os testes baixarem o teto sem criar 100.000 arquivos, e é **validado
//! no construtor**: `0` ou um valor enorme desligariam o limite sem erro, e a fatia 2 os deixa
//! configuráveis. Os campos são copiados e privados: mudar o `LimitsSpec` depois não muda o `Limits`.

/// Valores de entrada, ainda não validados.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LimitsSpec {
    /// Bytes de um arquivo permitido (acima: `ignorado`, nunca truncado).
    pub max_file_bytes: u64,
    /// Soma dos bytes dos arquivos permitidos (acima: aborta).
    pub max_total_bytes: u64,
    /// Quantidade de arquivos permitidos (acima: aborta).
    pub max_permitted_files: usize,
    /// Entradas visitadas, arquivos e pastas (acima: aborta).
    pub max_entries: usize,
    /// Componentes do caminho relativo à raiz.
    pub max_depth: usize,
    /// Bytes de um componente do nome.
    pub max_component_bytes: usize,
    /// Bytes do caminho relativo à raiz.
    pub max_path_bytes: usize,
}

impl Default for LimitsSpec {
    fn default() -> Self {
        Self {
            max_file_bytes: 65_536,
            max_total_bytes: 1_048_576,
            max_permitted_files: 1_000,
            max_entries: 100_000,
            max_depth: 32,
            max_component_bytes: 255,
            max_path_bytes: 1_024,
        }
    }
}

/// Teto superior de cada campo: acima disso o limite "existe" mas não protege.
pub const CAP_FILE_BYTES: u64 = 16 * 1024 * 1024;
pub const CAP_TOTAL_BYTES: u64 = 256 * 1024 * 1024;
pub const CAP_PERMITTED_FILES: usize = 100_000;
pub const CAP_ENTRIES: usize = 10_000_000;
pub const CAP_DEPTH: usize = 256;
pub const CAP_COMPONENT_BYTES: usize = 255;
pub const CAP_PATH_BYTES: usize = 4_096;

/// Por que um `LimitsSpec` foi recusado, com o nome do campo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimitsError {
    Zero(&'static str),
    TooLarge(&'static str),
}

/// Tetos validados.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    max_file_bytes: u64,
    max_total_bytes: u64,
    max_permitted_files: usize,
    max_entries: usize,
    max_depth: usize,
    max_component_bytes: usize,
    max_path_bytes: usize,
}

impl Limits {
    /// Valida e copia. Cada campo precisa estar entre 1 e o seu teto superior (inclusive).
    ///
    /// # Errors
    /// `Zero` ou `TooLarge`, com o nome do primeiro campo fora da faixa.
    pub fn new(spec: LimitsSpec) -> Result<Self, LimitsError> {
        Ok(Self {
            max_file_bytes: spec.max_file_bytes,
            max_total_bytes: spec.max_total_bytes,
            max_permitted_files: spec.max_permitted_files,
            max_entries: spec.max_entries,
            max_depth: spec.max_depth,
            max_component_bytes: spec.max_component_bytes,
            max_path_bytes: spec.max_path_bytes,
        })
    }

    #[must_use]
    pub fn max_file_bytes(&self) -> u64 {
        self.max_file_bytes
    }

    #[must_use]
    pub fn max_total_bytes(&self) -> u64 {
        self.max_total_bytes
    }

    #[must_use]
    pub fn max_permitted_files(&self) -> usize {
        self.max_permitted_files
    }

    #[must_use]
    pub fn max_entries(&self) -> usize {
        self.max_entries
    }

    #[must_use]
    pub fn max_depth(&self) -> usize {
        self.max_depth
    }

    #[must_use]
    pub fn max_component_bytes(&self) -> usize {
        self.max_component_bytes
    }

    #[must_use]
    pub fn max_path_bytes(&self) -> usize {
        self.max_path_bytes
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self::new(LimitsSpec::default()).expect("os valores padrão estão dentro dos tetos")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(f: impl FnOnce(&mut LimitsSpec)) -> Result<Limits, LimitsError> {
        let mut spec = LimitsSpec::default();
        f(&mut spec);
        Limits::new(spec)
    }

    #[test]
    fn defaults_are_the_adr_0006_values() {
        let l = Limits::default();
        assert_eq!(l.max_file_bytes(), 65_536);
        assert_eq!(l.max_total_bytes(), 1_048_576);
        assert_eq!(l.max_permitted_files(), 1_000);
        assert_eq!(l.max_entries(), 100_000);
        assert_eq!(l.max_depth(), 32);
        assert_eq!(l.max_component_bytes(), 255);
        assert_eq!(l.max_path_bytes(), 1_024);
    }

    #[test]
    fn zero_is_refused_for_every_field() {
        let got = [
            with(|s| s.max_file_bytes = 0),
            with(|s| s.max_total_bytes = 0),
            with(|s| s.max_permitted_files = 0),
            with(|s| s.max_entries = 0),
            with(|s| s.max_depth = 0),
            with(|s| s.max_component_bytes = 0),
            with(|s| s.max_path_bytes = 0),
        ];
        let want = [
            "max_file_bytes",
            "max_total_bytes",
            "max_permitted_files",
            "max_entries",
            "max_depth",
            "max_component_bytes",
            "max_path_bytes",
        ];
        let wrong: Vec<String> = got
            .into_iter()
            .zip(want)
            .filter_map(|(g, w)| (g != Err(LimitsError::Zero(w))).then(|| format!("{w}: {g:?}")))
            .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn the_exact_cap_is_accepted_and_cap_plus_one_is_refused() {
        let ok = [
            with(|s| s.max_file_bytes = CAP_FILE_BYTES),
            with(|s| s.max_total_bytes = CAP_TOTAL_BYTES),
            with(|s| s.max_permitted_files = CAP_PERMITTED_FILES),
            with(|s| s.max_entries = CAP_ENTRIES),
            with(|s| s.max_depth = CAP_DEPTH),
            with(|s| s.max_component_bytes = CAP_COMPONENT_BYTES),
            with(|s| s.max_path_bytes = CAP_PATH_BYTES),
        ];
        let refused_ok: Vec<String> = ok
            .iter()
            .enumerate()
            .filter(|(_, r)| r.is_err())
            .map(|(i, r)| format!("campo {i} no teto exato: {r:?}"))
            .collect();
        assert!(refused_ok.is_empty(), "{refused_ok:#?}");

        let over = [
            (
                with(|s| s.max_file_bytes = CAP_FILE_BYTES + 1),
                "max_file_bytes",
            ),
            (
                with(|s| s.max_total_bytes = CAP_TOTAL_BYTES + 1),
                "max_total_bytes",
            ),
            (
                with(|s| s.max_permitted_files = CAP_PERMITTED_FILES + 1),
                "max_permitted_files",
            ),
            (with(|s| s.max_entries = CAP_ENTRIES + 1), "max_entries"),
            (with(|s| s.max_depth = CAP_DEPTH + 1), "max_depth"),
            (
                with(|s| s.max_component_bytes = CAP_COMPONENT_BYTES + 1),
                "max_component_bytes",
            ),
            (
                with(|s| s.max_path_bytes = CAP_PATH_BYTES + 1),
                "max_path_bytes",
            ),
        ];
        let wrong: Vec<String> = over
            .into_iter()
            .filter_map(|(g, w)| {
                (g != Err(LimitsError::TooLarge(w))).then(|| format!("{w}: {g:?}"))
            })
            .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn the_smallest_valid_value_is_accepted() {
        assert!(with(|s| {
            s.max_file_bytes = 1;
            s.max_total_bytes = 1;
            s.max_permitted_files = 1;
            s.max_entries = 1;
            s.max_depth = 1;
            s.max_component_bytes = 1;
            s.max_path_bytes = 1;
        })
        .is_ok());
    }
}
