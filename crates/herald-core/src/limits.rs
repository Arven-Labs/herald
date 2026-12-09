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
    /// Pastas podadas (`node_modules`, `target`...), nomes `.git`/`.gitmodules` e pastas excluídas
    /// pelo `.gitignore`. Não contam como entrada, mas cada um custa um `statat` e uma linha na
    /// listagem: sem teto, as 3.304 variantes de caixa por pasta e as pastas de nome livre de um
    /// `.gitignore` hostil somariam sem fim. O padrão de 10.000 é hipótese, sem medição.
    pub max_pruned_entries: usize,
    /// Bytes de um `.gitignore` (acima: tratado como ausente, a varredura sai incompleta).
    pub max_gitignore_bytes: u64,
    /// Soma dos bytes de todos os `.gitignore` lidos (acima: aborta). Cada um custa até ~0,2 s para
    /// montar o matcher (medição da fatia 1b-1), então sem este teto um repo com milhares de pastas
    /// e um `.gitignore` grande em cada uma travaria o import.
    pub max_gitignore_total_bytes: u64,
    /// Globs das camadas de `.gitignore` ATIVAS ao mesmo tempo, isto é, da raiz até a pasta atual
    /// (acima: aborta); pastas irmãs não se somam. Cada glob é uma regex própria: 13.000 em uma
    /// pilha de 16 camadas passaram de 2 GB de memória (medição da fatia 1b-1). Hipótese: 10.000.
    pub max_gitignore_globs: u64,
    /// Trabalho do matcher: cada arquivo e cada pasta consultados custam
    /// `globs ativos × (bytes do caminho + 20)` pontos (acima: aborta). **Medido só para globs
    /// `?.md`** no runner do GitHub: ~16 ns por glob e por byte (1.000 globs, 2.000 arquivos: 1,2 s
    /// com caminho de ~17 B, 30 s com ~900 B), então 3.000.000.000 são ~50 s para esse padrão. Não
    /// medidos: padrões com retrocesso (`*a*a*b`), classes, e o tamanho do padrão (uma linha de
    /// alternância de 64 KiB custou ~17 µs por consulta, ~30 vezes o que a fórmula cobra). Um repo
    /// hostil pode gastar esse tempo de CPU antes do aborto (custo assumido). Hipótese.
    pub max_gitignore_work: u64,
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
            max_pruned_entries: 10_000,
            max_gitignore_bytes: 65_536,
            max_gitignore_total_bytes: 1_048_576,
            max_gitignore_globs: 10_000,
            max_gitignore_work: 3_000_000_000,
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
pub const CAP_PRUNED_ENTRIES: usize = 1_000_000;
pub const CAP_GITIGNORE_BYTES: u64 = 16 * 1024 * 1024;
pub const CAP_GITIGNORE_TOTAL_BYTES: u64 = 256 * 1024 * 1024;
pub const CAP_GITIGNORE_GLOBS: u64 = 1_000_000;
pub const CAP_GITIGNORE_WORK: u64 = 100_000_000_000;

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
    max_pruned_entries: usize,
    max_gitignore_bytes: u64,
    max_gitignore_total_bytes: u64,
    max_gitignore_globs: u64,
    max_gitignore_work: u64,
}

impl Limits {
    /// Valida e copia. Cada campo precisa estar entre 1 e o seu teto superior (inclusive).
    ///
    /// # Errors
    /// `Zero` ou `TooLarge`, com o nome do primeiro campo fora da faixa.
    pub fn new(spec: LimitsSpec) -> Result<Self, LimitsError> {
        check("max_file_bytes", spec.max_file_bytes, CAP_FILE_BYTES)?;
        check("max_total_bytes", spec.max_total_bytes, CAP_TOTAL_BYTES)?;
        check_len(
            "max_permitted_files",
            spec.max_permitted_files,
            CAP_PERMITTED_FILES,
        )?;
        check_len("max_entries", spec.max_entries, CAP_ENTRIES)?;
        check_len("max_depth", spec.max_depth, CAP_DEPTH)?;
        check_len(
            "max_component_bytes",
            spec.max_component_bytes,
            CAP_COMPONENT_BYTES,
        )?;
        check_len("max_path_bytes", spec.max_path_bytes, CAP_PATH_BYTES)?;
        check_len(
            "max_pruned_entries",
            spec.max_pruned_entries,
            CAP_PRUNED_ENTRIES,
        )?;
        check(
            "max_gitignore_bytes",
            spec.max_gitignore_bytes,
            CAP_GITIGNORE_BYTES,
        )?;
        check(
            "max_gitignore_total_bytes",
            spec.max_gitignore_total_bytes,
            CAP_GITIGNORE_TOTAL_BYTES,
        )?;
        check(
            "max_gitignore_globs",
            spec.max_gitignore_globs,
            CAP_GITIGNORE_GLOBS,
        )?;
        check(
            "max_gitignore_work",
            spec.max_gitignore_work,
            CAP_GITIGNORE_WORK,
        )?;
        Ok(Self {
            max_file_bytes: spec.max_file_bytes,
            max_total_bytes: spec.max_total_bytes,
            max_permitted_files: spec.max_permitted_files,
            max_entries: spec.max_entries,
            max_depth: spec.max_depth,
            max_component_bytes: spec.max_component_bytes,
            max_path_bytes: spec.max_path_bytes,
            max_pruned_entries: spec.max_pruned_entries,
            max_gitignore_bytes: spec.max_gitignore_bytes,
            max_gitignore_total_bytes: spec.max_gitignore_total_bytes,
            max_gitignore_globs: spec.max_gitignore_globs,
            max_gitignore_work: spec.max_gitignore_work,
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

    #[must_use]
    pub fn max_pruned_entries(&self) -> usize {
        self.max_pruned_entries
    }

    #[must_use]
    pub fn max_gitignore_bytes(&self) -> u64 {
        self.max_gitignore_bytes
    }

    #[must_use]
    pub fn max_gitignore_total_bytes(&self) -> u64 {
        self.max_gitignore_total_bytes
    }

    #[must_use]
    pub fn max_gitignore_globs(&self) -> u64 {
        self.max_gitignore_globs
    }

    #[must_use]
    pub fn max_gitignore_work(&self) -> u64 {
        self.max_gitignore_work
    }
}

/// `0` desliga o limite sem erro e um valor enorme também: os dois são recusados com o nome do campo.
fn check(field: &'static str, value: u64, cap: u64) -> Result<(), LimitsError> {
    if value == 0 {
        Err(LimitsError::Zero(field))
    } else if value > cap {
        Err(LimitsError::TooLarge(field))
    } else {
        Ok(())
    }
}

fn check_len(field: &'static str, value: usize, cap: usize) -> Result<(), LimitsError> {
    check(
        field,
        u64::try_from(value).unwrap_or(u64::MAX),
        u64::try_from(cap).unwrap_or(u64::MAX),
    )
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
        assert_eq!(l.max_pruned_entries(), 10_000);
        assert_eq!(l.max_gitignore_bytes(), 65_536);
        assert_eq!(l.max_gitignore_total_bytes(), 1_048_576);
        assert_eq!(l.max_gitignore_globs(), 10_000);
        assert_eq!(l.max_gitignore_work(), 3_000_000_000);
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
            with(|s| s.max_pruned_entries = 0),
            with(|s| s.max_gitignore_bytes = 0),
            with(|s| s.max_gitignore_total_bytes = 0),
            with(|s| s.max_gitignore_globs = 0),
            with(|s| s.max_gitignore_work = 0),
        ];
        let want = [
            "max_file_bytes",
            "max_total_bytes",
            "max_permitted_files",
            "max_entries",
            "max_depth",
            "max_component_bytes",
            "max_path_bytes",
            "max_pruned_entries",
            "max_gitignore_bytes",
            "max_gitignore_total_bytes",
            "max_gitignore_globs",
            "max_gitignore_work",
        ];
        let wrong: Vec<String> = got
            .into_iter()
            .zip(want)
            .filter(|&(g, w)| g != Err(LimitsError::Zero(w)))
            .map(|(g, w)| format!("{w}: {g:?}"))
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
            with(|s| s.max_pruned_entries = CAP_PRUNED_ENTRIES),
            with(|s| s.max_gitignore_bytes = CAP_GITIGNORE_BYTES),
            with(|s| s.max_gitignore_total_bytes = CAP_GITIGNORE_TOTAL_BYTES),
            with(|s| s.max_gitignore_globs = CAP_GITIGNORE_GLOBS),
            with(|s| s.max_gitignore_work = CAP_GITIGNORE_WORK),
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
            (
                with(|s| s.max_pruned_entries = CAP_PRUNED_ENTRIES + 1),
                "max_pruned_entries",
            ),
            (
                with(|s| s.max_gitignore_bytes = CAP_GITIGNORE_BYTES + 1),
                "max_gitignore_bytes",
            ),
            (
                with(|s| s.max_gitignore_total_bytes = CAP_GITIGNORE_TOTAL_BYTES + 1),
                "max_gitignore_total_bytes",
            ),
            (
                with(|s| s.max_gitignore_globs = CAP_GITIGNORE_GLOBS + 1),
                "max_gitignore_globs",
            ),
            (
                with(|s| s.max_gitignore_work = CAP_GITIGNORE_WORK + 1),
                "max_gitignore_work",
            ),
        ];
        let wrong: Vec<String> = over
            .into_iter()
            .filter(|&(g, w)| g != Err(LimitsError::TooLarge(w)))
            .map(|(g, w)| format!("{w}: {g:?}"))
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
            s.max_pruned_entries = 1;
            s.max_gitignore_bytes = 1;
            s.max_gitignore_total_bytes = 1;
            s.max_gitignore_globs = 1;
            s.max_gitignore_work = 1;
        })
        .is_ok());
    }
}
