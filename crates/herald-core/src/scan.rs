//! A varredura (ADR 0006, fatia 1a): percorre uma pasta **sem seguir link, sem executar nada e sem
//! rodar `git`**, e devolve, para cada arquivo, se ele é `Allowed` (pode ir ao prompt) ou
//! `Ignored(motivo)`. O texto mostrado ao usuário e o escape moram em `render` e `escape`.
//!
//! Contrato de saída (`render::exit_code` o traduz em código de saída; 2 é da CLI):
//! - `Err(InvalidRoot)`: a raiz não existe ou não é pasta (código 2);
//! - `Status::CeilingExceeded`: um teto de aborto foi passado e **não há lista parcial** (código 3);
//! - `Status::Incomplete`: algo não pôde ser lido ou passou do teto do caminho; a lista sai, e o
//!   item afetado vem marcado (código 4);
//! - `Status::Complete`: a listagem está completa (código 0), **nunca "seguro para enviar"**.
//!
//! A raiz escolhida e seus ancestrais podem ser symlink (escolha do usuário, ADR 0006); dentro da
//! raiz nenhum link é seguido (ADR 0005, T5).
//!
//! Fatia 4a: para cada candidato permitido, lê o **conteúdo inteiro** limitado a `max_file_bytes + 1`
//! (não só os 8 KiB iniciais), recusa NUL/UTF-8 inválido em qualquer posição e segredo no conteúdo
//! (`Reason::SecretContent`), e usa os bytes lidos como tamanho e para os tetos. [`collect`] refaz a
//! varredura devolvendo também os textos, para o envio revalidar o que de fato lê.

use std::ffi::CString;
use std::fs::File;
use std::io::Read;
use std::os::fd::OwnedFd;
use std::path::Path;

use ignore::gitignore::Gitignore;
use rustix::fs::{fstat, openat, statat, AtFlags, Dir, FileType, Mode, OFlags, Stat, CWD};
use rustix::io::Errno;

use crate::allow::classify;
use crate::campaign::is_export_copy;
use crate::gitignore;
use crate::limits::Limits;
use crate::secrets::{contains_secret_content, is_secret_path};

/// Por que um item **não** vai ao prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// Fora da lista de permissão.
    OutsideList,
    /// O nome parece segredo (ADR 0005, T2).
    Secret,
    /// O **conteúdo** casa um padrão de segredo (ADR 0005, T2; fatia 4a).
    SecretContent,
    /// Não é texto: tem byte NUL em qualquer posição ou não é UTF-8 válido.
    NotText,
    /// Acima do teto de leitura por arquivo.
    AboveCeiling,
    /// Sem permissão ou erro de leitura.
    NoAccess,
    /// Pasta podada sem entrar (`node_modules`, `target`...).
    Pruned,
    /// Profundidade, componente ou caminho acima do teto.
    PathAboveCeiling,
    /// É um symlink (nunca seguido).
    Symlink,
    /// FIFO, dispositivo ou socket.
    SpecialFile,
    /// Pasta em outro dispositivo (ponto de montagem).
    OtherDevice,
    /// Excluído por um `.gitignore` da própria árvore (ADR 0006, fatia 1b-1).
    Gitignore,
    /// Caminho onde o export grava os textos gerados pela IA (ADR 0014): não volta à análise.
    HeraldExport,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Allowed,
    Ignored(Reason),
}

/// Qual teto de aborto foi passado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ceiling {
    Entries,
    TotalBytes,
    PermittedFiles,
    /// Itens que não contam como entrada (pastas podadas, `.git`, `.gitmodules` e pastas excluídas
    /// pelo `.gitignore`) além de `max_pruned_entries`. Pode vir no lugar de `Entries` ou de
    /// `GitignoreWork` quando mais de um teto estoura na mesma pasta: vale o que a leitura da pasta
    /// (ordem do `readdir`) achar primeiro; o código de saída é o mesmo.
    PrunedEntries,
    /// Soma dos bytes dos `.gitignore` lidos acima de `max_gitignore_total_bytes`.
    GitignoreBytes,
    /// Globs das camadas de `.gitignore` ativas ao mesmo tempo acima de `max_gitignore_globs`.
    GitignoreGlobs,
    /// Trabalho do matcher acima de `max_gitignore_work`: arquivos e pastas consultados, cada um
    /// vezes os globs das camadas ativas e os bytes do caminho.
    GitignoreWork,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Complete,
    Incomplete,
    CeilingExceeded(Ceiling),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanError {
    /// A raiz não existe ou não é uma pasta.
    InvalidRoot,
}

/// Um item da listagem: arquivo, ou pasta ignorada (podada, sem acesso, acima do teto).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    path: Vec<u8>,
    size: u64,
    decision: Decision,
}

impl Entry {
    /// Caminho relativo à raiz, componentes separados por `/`, **em bytes** (o nome não é
    /// necessariamente UTF-8).
    #[must_use]
    pub fn path(&self) -> &[u8] {
        &self.path
    }

    #[must_use]
    pub fn size(&self) -> u64 {
        self.size
    }

    #[must_use]
    pub fn decision(&self) -> Decision {
        self.decision
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scan {
    entries: Vec<Entry>,
    status: Status,
    unusable_gitignores: Vec<Vec<u8>>,
}

impl Scan {
    /// A listagem **do usuário**: tudo, com o motivo de cada `Ignored`, em ordem de caminho.
    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// A listagem **do prompt**: só o permitido. Itens excluídos não aparecem (um nome como
    /// `.env.production` já é dado, ADR 0005, T2).
    pub fn prompt_entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries
            .iter()
            .filter(|e| e.decision == Decision::Allowed)
    }

    #[must_use]
    pub fn status(&self) -> Status {
        self.status
    }

    /// Caminhos relativos (em bytes) dos `.gitignore` que não puderam ser usados por inteiro
    /// (fatia 1b-2, P-10 item 6), em ordem de bytes. Um `.gitignore` que levou a varredura ao teto
    /// (código 3) não aparece: nesse caso não há lista nenhuma.
    #[must_use]
    pub fn unusable_gitignores(&self) -> &[Vec<u8>] {
        &self.unusable_gitignores
    }
}

/// Um arquivo permitido cujo conteúdo foi lido e revalidado (fatia 4a): é o texto que pode ir ao
/// provedor. Só existe para `Decision::Allowed` devolvido por [`collect`].
#[derive(Clone, PartialEq, Eq)]
pub struct Content {
    path: Vec<u8>,
    text: String,
}

impl std::fmt::Debug for Content {
    /// O texto fica redigido: `{:?}` de um `Content`/`Collected` não pode despejar o conteúdo do
    /// repositório num log ou numa mensagem de erro.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Content")
            .field("path", &self.path)
            .field("text", &"<redigido>")
            .finish()
    }
}

impl Content {
    /// Caminho relativo à raiz, em bytes, como em [`Entry::path`].
    #[must_use]
    pub fn path(&self) -> &[u8] {
        &self.path
    }

    /// O texto UTF-8 lido do arquivo (sem byte NUL e já passado pela varredura de segredo).
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }
}

/// O resultado de [`collect`]: a listagem fresca (o mesmo [`Scan`] que [`scan`] devolveria agora)
/// e os textos dos permitidos, na ordem de caminho. O chamador **só deve enviar** quando
/// [`Collected::scan`] tiver `Status::Complete`: com `Incomplete` (`.gitignore` não lido por
/// inteiro, pasta sem acesso), a listagem pode ser **maior** do que a pretendida.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Collected {
    scan: Scan,
    contents: Vec<Content>,
}

impl Collected {
    #[must_use]
    pub fn scan(&self) -> &Scan {
        &self.scan
    }

    /// Os textos revalidados, um por `Decision::Allowed` de [`Collected::scan`], na ordem de caminho.
    #[must_use]
    pub fn contents(&self) -> &[Content] {
        &self.contents
    }

    /// Separa a listagem dos textos, para o chamador consumir os dois.
    #[must_use]
    pub fn into_parts(self) -> (Scan, Vec<Content>) {
        (self.scan, self.contents)
    }
}

/// Varre `root` com os tetos de `limits`.
///
/// # Errors
/// `InvalidRoot` se a raiz não existe ou não é pasta.
pub fn scan(root: &Path, limits: &Limits) -> Result<Scan, ScanError> {
    scan_with_hook(root, limits, &mut |_| {})
}

/// Relê a raiz e devolve a listagem fresca mais o texto dos arquivos permitidos (ADR 0005 T2;
/// fatia 4a). Refaz a varredura inteira em vez de confiar num [`Scan`] anterior: é a revalidação do
/// conteúdo efetivamente lido. **Quem chama só envia se `scan().status()` for `Status::Complete`**:
/// `Incomplete` pode ter mais arquivos permitidos do que a última listagem mostrava.
///
/// # Errors
/// `InvalidRoot` se a raiz não existe ou não é pasta.
pub fn collect(root: &Path, limits: &Limits) -> Result<Collected, ScanError> {
    let (scan, contents) = scan_inner(root, limits, true, &mut |_| {}, &mut |_| {})?;
    Ok(Collected { scan, contents })
}

/// Como `scan`, mas chama `after_listing` com o caminho relativo da pasta (vazio para a raiz)
/// **depois de listar os nomes e antes de ler qualquer arquivo dela**. É a costura dos testes de
/// "trocado depois da listagem" (TOCTOU); a produção passa um gancho vazio.
pub(crate) fn scan_with_hook(
    root: &Path,
    limits: &Limits,
    after_listing: &mut dyn FnMut(&[u8]),
) -> Result<Scan, ScanError> {
    let (scan, _) = scan_inner(root, limits, false, after_listing, &mut |_| {})?;
    Ok(scan)
}

/// `before_read` é chamado com o caminho relativo do arquivo **depois do `fstat` e antes da
/// leitura**: é a costura dos testes de "cresceu/encolheu depois do `stat`". A produção passa um
/// gancho vazio.
fn scan_inner(
    root: &Path,
    limits: &Limits,
    collect: bool,
    after_listing: &mut dyn FnMut(&[u8]),
    before_read: &mut dyn FnMut(&[u8]),
) -> Result<(Scan, Vec<Content>), ScanError> {
    // A raiz escolhida segue link (escolha do usuário, ADR 0006); de dentro dela nada é seguido.
    let root_fd =
        openat(CWD, root, DIR_FLAGS, Mode::empty()).map_err(|_| ScanError::InvalidRoot)?;
    let root_stat = fstat(&root_fd).map_err(|_| ScanError::InvalidRoot)?;
    let mut ctx = Ctx {
        limits,
        after_listing,
        before_read,
        collect,
        entries: Vec::new(),
        contents: Vec::new(),
        listed: 0,
        pruned: 0,
        permitted: 0,
        total_bytes: 0,
        incomplete: false,
        unusable_gitignores: Vec::new(),
        root_dev: dev_of(&root_stat),
        gitignores: Vec::new(),
        gitignore_bytes: 0,
        meter: gitignore::Meter::default(),
    };
    if let Err(ceiling) = walk(&mut ctx, &root_fd, b"", 0) {
        // Teto de aborto: sem lista parcial (ADR 0006).
        return Ok((
            Scan {
                entries: Vec::new(),
                status: Status::CeilingExceeded(ceiling),
                unusable_gitignores: Vec::new(),
            },
            Vec::new(),
        ));
    }
    ctx.entries.sort_by(|a, b| Ord::cmp(&a.path, &b.path));
    ctx.contents.sort_by(|a, b| Ord::cmp(&a.path, &b.path));
    ctx.unusable_gitignores.sort();
    let status = if ctx.incomplete {
        Status::Incomplete
    } else {
        Status::Complete
    };
    Ok((
        Scan {
            entries: ctx.entries,
            status,
            unusable_gitignores: ctx.unusable_gitignores,
        },
        ctx.contents,
    ))
}

const DIR_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::CLOEXEC);

/// Abre sem seguir link e sem bloquear: um FIFO trocado na hora não trava a varredura.
const FILE_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::NOFOLLOW)
    .union(OFlags::NONBLOCK)
    .union(OFlags::CLOEXEC);

/// Pastas podadas sem entrar e sem contar, sem diferenciar maiúsculas (ADR 0006, hipótese de lista).
const PRUNED: &[&[u8]] = &[
    b"node_modules",
    b"target",
    b".venv",
    b"venv",
    b"__pycache__",
];

struct Ctx<'a> {
    limits: &'a Limits,
    after_listing: &'a mut dyn FnMut(&[u8]),
    before_read: &'a mut dyn FnMut(&[u8]),
    /// `collect`: guardar os textos dos permitidos em `contents` (fatia 4a).
    collect: bool,
    entries: Vec<Entry>,
    contents: Vec<Content>,
    /// Entradas que contam para o teto, já listadas (inclui as de pastas ainda não percorridas).
    listed: usize,
    /// Itens que não contam como entrada (pastas podadas, `.git`, `.gitmodules` e pastas excluídas
    /// pelo `.gitignore`) e têm teto próprio. A pasta excluída é contada antes dos tetos de
    /// profundidade e de caminho, como a podada.
    pruned: usize,
    permitted: usize,
    total_bytes: u64,
    incomplete: bool,
    /// Caminhos relativos dos `.gitignore` que não puderam ser usados por inteiro.
    unusable_gitignores: Vec<Vec<u8>>,
    root_dev: u64,
    /// Os `.gitignore` das pastas do caminho até a pasta atual, da raiz para baixo.
    gitignores: Vec<Gitignore>,
    /// Soma dos bytes dos `.gitignore` lidos.
    gitignore_bytes: u64,
    /// Trabalho do matcher (consultas × globs ativos × bytes do caminho).
    meter: gitignore::Meter,
}

impl Ctx<'_> {
    fn push(&mut self, path: Vec<u8>, size: u64, decision: Decision) {
        self.entries.push(Entry {
            path,
            size,
            decision,
        });
    }

    fn ignore(&mut self, path: Vec<u8>, size: u64, reason: Reason) {
        self.push(path, size, Decision::Ignored(reason));
    }

    /// Não deu para olhar: o item sai marcado e a varredura inteira vira incompleta.
    fn no_access(&mut self, path: Vec<u8>, size: u64) {
        self.incomplete = true;
        self.ignore(path, size, Reason::NoAccess);
    }
}

/// Uma entrada da pasta como o `statat` sem seguir link a viu. `kind` é `None` se não deu para olhar.
struct Listed {
    name: CString,
    kind: Option<FileType>,
    size: u64,
    dev: u64,
    /// Conta para o teto de entradas (`.git`, `.gitmodules`, pasta podada e pasta excluída pelo
    /// `.gitignore` não contam).
    counts: bool,
    /// Pasta excluída por um `.gitignore` (decidida uma vez, na listagem).
    excluded: bool,
}

enum ListError {
    /// A própria pasta não pôde ser lida.
    Unreadable,
    /// Mais entradas do que o teto deixa passar (`Entries`), ou mais itens que não contam
    /// (podados, `.git`, excluídos pelo `.gitignore`) do que `max_pruned_entries` deixa (`PrunedEntries`).
    TooMany(Ceiling),
}

/// O tipo de `st_dev` muda entre plataformas (`u64` no Linux, menor em outras): converte sem
/// depender dele.
#[allow(clippy::unnecessary_cast)]
fn dev_of(st: &Stat) -> u64 {
    st.st_dev as u64
}

/// As entradas de `dir` (sem `.` e `..`), cada uma vista sem seguir link, em ordem de bytes do nome.
/// Para de ler quando passa de `room` entradas **que contam** (o que `.git`, `.gitmodules`, pastas
/// podadas e pastas excluídas pelo `.gitignore` não são): uma pasta com milhões de nomes não pode
/// gastar memória e tempo antes de o teto de entradas valer. `room` já desconta o que as pastas-pai
/// listaram. As que não contam (variantes de caixa de 7 nomes fixos, até 3.304 por pasta, e pastas
/// excluídas, de nome livre) entram no teto próprio de `max_pruned_entries`, conferido aqui
/// (`pruned_room`, o que as pastas-pai já gastaram descontado) e de novo em `walk_dir`.
fn list_dir(
    dir: &OwnedFd,
    rel: &[u8],
    stack: &[Gitignore],
    room: usize,
    pruned_room: usize,
    meter: &mut gitignore::Meter,
    limits: &Limits,
) -> Result<Vec<Listed>, ListError> {
    let mut items = Vec::new();
    let mut counted = 0usize;
    let mut uncounted = 0usize;
    for entry in Dir::read_from(dir).map_err(|_| ListError::Unreadable)? {
        let entry = entry.map_err(|_| ListError::Unreadable)?;
        let name = entry.file_name();
        if matches!(name.to_bytes(), b"." | b"..") {
            continue;
        }
        let mut item = match statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(st) => Listed {
                name: name.to_owned(),
                kind: Some(FileType::from_raw_mode(st.st_mode)),
                size: u64::try_from(st.st_size).unwrap_or(0),
                dev: dev_of(&st),
                counts: true,
                excluded: false,
            },
            Err(_) => Listed {
                name: name.to_owned(),
                kind: None,
                size: 0,
                dev: 0,
                counts: true,
                excluded: false,
            },
        };
        let bytes = item.name.to_bytes();
        let is_dir = item.kind == Some(FileType::Directory);
        // `.git` e pasta podada não são consultadas ao `.gitignore` (nem cobradas).
        if is_dir && !is_git_name(bytes) && !is_pruned(bytes) {
            let path = join(rel, bytes);
            meter
                .charge(limits, path.len())
                .map_err(ListError::TooMany)?;
            item.excluded = gitignore::excluded(stack, &path, true);
        }
        item.counts = !is_git_name(bytes) && !(is_dir && (is_pruned(bytes) || item.excluded));
        if item.counts {
            if counted >= room {
                return Err(ListError::TooMany(Ceiling::Entries));
            }
            counted += 1;
        } else {
            // O nome de uma pasta excluída pelo `.gitignore` é livre: sem este teto a lista
            // cresceria sem limite antes de `walk_dir` conferir (ADR 0006, `max_pruned_entries`).
            if uncounted >= pruned_room {
                return Err(ListError::TooMany(Ceiling::PrunedEntries));
            }
            uncounted += 1;
        }
        items.push(item);
    }
    items.sort_by(|a, b| Ord::cmp(a.name.to_bytes(), b.name.to_bytes()));
    Ok(items)
}

fn join(rel: &[u8], name: &[u8]) -> Vec<u8> {
    let mut path = Vec::with_capacity(rel.len() + 1 + name.len());
    path.extend_from_slice(rel);
    if !rel.is_empty() {
        path.push(b'/');
    }
    path.extend_from_slice(name);
    path
}

/// `.git` e `.gitmodules` nunca entram em nenhuma listagem (ADR 0005, T2 e T11).
fn is_git_name(name: &[u8]) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == b".git" || lower == b".gitmodules"
}

fn is_pruned(name: &[u8]) -> bool {
    let lower = name.to_ascii_lowercase();
    PRUNED.contains(&lower.as_slice())
}

/// Lê o `.gitignore` da pasta (antes de listá-la, porque ele decide o que conta como entrada),
/// empilha a camada, percorre e desempilha.
fn walk(ctx: &mut Ctx<'_>, dir: &OwnedFd, rel: &[u8], depth: usize) -> Result<(), Ceiling> {
    let loaded = gitignore::read(dir, rel, ctx.limits, ctx.gitignore_bytes)?;
    ctx.incomplete |= loaded.incomplete;
    if loaded.incomplete {
        let mut path = rel.to_vec();
        if !path.is_empty() {
            path.push(b'/');
        }
        path.extend_from_slice(b".gitignore");
        ctx.unusable_gitignores.push(path);
    }
    ctx.gitignore_bytes = ctx.gitignore_bytes.saturating_add(loaded.bytes);
    let globs = loaded
        .layer
        .as_ref()
        .map_or(0, |layer| u64::try_from(layer.len()).unwrap_or(u64::MAX));
    // O teto vale para a pilha ativa (a memória medida é a das camadas empilhadas), não para a
    // soma de tudo que já foi lido: pastas irmãs não se somam.
    if ctx.meter.stack_globs().saturating_add(globs) > ctx.limits.max_gitignore_globs() {
        return Err(Ceiling::GitignoreGlobs);
    }
    let pushed = loaded.layer.is_some();
    if let Some(layer) = loaded.layer {
        ctx.gitignores.push(layer);
        ctx.meter.push(globs);
    }
    let result = walk_dir(ctx, dir, rel, depth);
    if pushed {
        ctx.gitignores.pop();
        ctx.meter.pop(globs);
    }
    result
}

fn walk_dir(ctx: &mut Ctx<'_>, dir: &OwnedFd, rel: &[u8], depth: usize) -> Result<(), Ceiling> {
    let room = ctx.limits.max_entries().saturating_sub(ctx.listed);
    let pruned_room = ctx.limits.max_pruned_entries().saturating_sub(ctx.pruned);
    let items = match list_dir(
        dir,
        rel,
        &ctx.gitignores,
        room,
        pruned_room,
        &mut ctx.meter,
        ctx.limits,
    ) {
        Ok(items) => {
            ctx.listed += items.iter().filter(|i| i.counts).count();
            items
        }
        Err(ListError::TooMany(ceiling)) => return Err(ceiling),
        Err(ListError::Unreadable) => {
            ctx.incomplete = true;
            if !rel.is_empty() {
                ctx.ignore(rel.to_vec(), 0, Reason::NoAccess);
            }
            return Ok(());
        }
    };
    // Depois de listar e antes de ler qualquer arquivo: a costura do teste de "trocado depois".
    (ctx.after_listing)(rel);

    for item in &items {
        let name = item.name.to_bytes();
        if is_git_name(name) {
            ctx.pruned += 1;
            if ctx.pruned > ctx.limits.max_pruned_entries() {
                return Err(Ceiling::PrunedEntries);
            }
            continue;
        }
        let path = join(rel, name);
        let Some(kind) = item.kind else {
            ctx.no_access(path, 0);
            continue;
        };
        if kind == FileType::Directory && is_pruned(name) {
            ctx.pruned += 1;
            if ctx.pruned > ctx.limits.max_pruned_entries() {
                return Err(Ceiling::PrunedEntries);
            }
            ctx.ignore(path, 0, Reason::Pruned);
            continue;
        }
        // Como a podada, a pasta excluída não é aberta: conta no teto próprio antes de qualquer
        // teto de profundidade ou de caminho, para que nenhuma pasta de nome livre fuja da conta.
        if kind == FileType::Directory && item.excluded {
            ctx.pruned += 1;
            if ctx.pruned > ctx.limits.max_pruned_entries() {
                return Err(Ceiling::PrunedEntries);
            }
            ctx.ignore(path, 0, Reason::Gitignore);
            continue;
        }
        if depth + 1 > ctx.limits.max_depth()
            || name.len() > ctx.limits.max_component_bytes()
            || path.len() > ctx.limits.max_path_bytes()
        {
            ctx.incomplete = true;
            ctx.ignore(path, item.size, Reason::PathAboveCeiling);
            continue;
        }
        match kind {
            FileType::Symlink => ctx.ignore(path, 0, Reason::Symlink),
            FileType::Directory => descend(ctx, dir, item, path, depth)?,
            FileType::RegularFile => file(ctx, dir, item, path)?,
            _ => ctx.ignore(path, 0, Reason::SpecialFile),
        }
    }
    Ok(())
}

fn descend(
    ctx: &mut Ctx<'_>,
    dir: &OwnedFd,
    item: &Listed,
    path: Vec<u8>,
    depth: usize,
) -> Result<(), Ceiling> {
    if item.dev != ctx.root_dev {
        ctx.ignore(path, 0, Reason::OtherDevice);
        return Ok(());
    }
    match openat(
        dir,
        item.name.as_c_str(),
        DIR_FLAGS.union(OFlags::NOFOLLOW),
        Mode::empty(),
    ) {
        Ok(sub) => walk(ctx, &sub, &path, depth + 1),
        // Trocada por um link depois da listagem.
        Err(e) if e == Errno::LOOP || e == Errno::NOTDIR => {
            ctx.ignore(path, 0, Reason::Symlink);
            Ok(())
        }
        Err(_) => {
            ctx.no_access(path, 0);
            Ok(())
        }
    }
}

/// Tamanho mostrado de um arquivo que cresceu entre o `fstat` e a leitura: o do descritor agora
/// (`descriptor_len`), nunca menor que os bytes que a leitura limitada já viu (`read`).
fn grown_size(descriptor_len: Option<u64>, read: u64) -> u64 {
    descriptor_len.map_or(read, |len| len.max(read))
}

/// Decide um arquivo regular, na ordem: segredo, `.gitignore`, lista, caminho de export do herald
/// (não é aberto), abrir sem seguir link, tipo e tamanho no descritor aberto, ler o conteúdo
/// limitado a `max_file_bytes + 1`, teto, texto (NUL ou UTF-8 inválido em qualquer posição),
/// segredo no conteúdo, e só então os tetos de aborto (só arquivo permitido conta).
/// **Tamanho mostrado:** `len` lido em permitido, `não é texto` e `segredo no conteúdo`; o do
/// descritor agora quando cresceu entre o `fstat` e a leitura (nunca menor que `len`, ver
/// `grown_size`); o do `fstat`/`statat` quando o arquivo já chegava acima do teto, é especial ou há
/// erro de abertura/`fstat`. Os tetos de permitidos e de bytes contam os **bytes lidos** dos
/// permitidos.
fn file(ctx: &mut Ctx<'_>, dir: &OwnedFd, item: &Listed, path: Vec<u8>) -> Result<(), Ceiling> {
    if is_secret_path(&path) {
        ctx.ignore(path, item.size, Reason::Secret);
        return Ok(());
    }
    ctx.meter.charge(ctx.limits, path.len())?;
    if gitignore::excluded(&ctx.gitignores, &path, false) {
        ctx.ignore(path, item.size, Reason::Gitignore);
        return Ok(());
    }
    if classify(&path).is_none() {
        ctx.ignore(path, item.size, Reason::OutsideList);
        return Ok(());
    }
    let fd = match openat(dir, item.name.as_c_str(), FILE_FLAGS, Mode::empty()) {
        Ok(fd) => fd,
        // Trocado por um symlink depois da listagem: `O_NOFOLLOW` recusa com ELOOP.
        Err(e) if e == Errno::LOOP => {
            ctx.ignore(path, item.size, Reason::Symlink);
            return Ok(());
        }
        Err(_) => {
            ctx.no_access(path, item.size);
            return Ok(());
        }
    };
    if is_export_copy(&path) {
        ctx.ignore(path, item.size, Reason::HeraldExport);
        return Ok(());
    }
    let Ok(st) = fstat(&fd) else {
        ctx.no_access(path, item.size);
        return Ok(());
    };
    if FileType::from_raw_mode(st.st_mode) != FileType::RegularFile {
        ctx.ignore(path, item.size, Reason::SpecialFile);
        return Ok(());
    }
    let size = u64::try_from(st.st_size).unwrap_or(0);
    if size > ctx.limits.max_file_bytes() {
        ctx.ignore(path, size, Reason::AboveCeiling);
        return Ok(());
    }
    let file = File::from(fd);
    (ctx.before_read)(&path);
    let max = ctx.limits.max_file_bytes();
    let mut content = Vec::new();
    if (&file)
        .take(max.saturating_add(1))
        .read_to_end(&mut content)
        .is_err()
    {
        ctx.no_access(path, size);
        return Ok(());
    }
    let len = u64::try_from(content.len()).unwrap_or(u64::MAX);
    if len > max {
        // Cresceu entre o `fstat` e a leitura: o tamanho mostrado é o do descritor agora, nunca
        // menor que o que a leitura limitada já viu.
        let shown = grown_size(file.metadata().ok().map(|m| m.len()), len);
        ctx.ignore(path, shown, Reason::AboveCeiling);
        return Ok(());
    }
    if content.contains(&0) {
        ctx.ignore(path, len, Reason::NotText);
        return Ok(());
    }
    let Ok(text) = std::str::from_utf8(&content) else {
        ctx.ignore(path, len, Reason::NotText);
        return Ok(());
    };
    if contains_secret_content(text) {
        ctx.ignore(path, len, Reason::SecretContent);
        return Ok(());
    }
    ctx.permitted += 1;
    if ctx.permitted > ctx.limits.max_permitted_files() {
        return Err(Ceiling::PermittedFiles);
    }
    ctx.total_bytes = ctx.total_bytes.saturating_add(len);
    if ctx.total_bytes > ctx.limits.max_total_bytes() {
        return Err(Ceiling::TotalBytes);
    }
    if ctx.collect {
        ctx.contents.push(Content {
            path: path.clone(),
            text: text.to_owned(),
        });
    }
    ctx.push(path, len, Decision::Allowed);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;
    use crate::limits::LimitsSpec;
    use crate::testutil::Tree;

    fn limits(f: impl FnOnce(&mut LimitsSpec)) -> Limits {
        let mut spec = LimitsSpec::default();
        f(&mut spec);
        Limits::new(spec).expect("tetos válidos no teste")
    }

    fn run(tree: &Tree) -> Scan {
        scan(tree.root(), &Limits::default()).expect("a raiz é válida")
    }

    fn run_with(tree: &Tree, l: &Limits) -> Scan {
        scan(tree.root(), l).expect("a raiz é válida")
    }

    fn decision(s: &Scan, path: &str) -> Option<Decision> {
        s.entries()
            .iter()
            .find(|e| e.path() == path.as_bytes())
            .map(Entry::decision)
    }

    fn allowed(s: &Scan) -> Vec<String> {
        s.prompt_entries()
            .map(|e| String::from_utf8_lossy(e.path()).into_owned())
            .collect()
    }

    fn all_paths(s: &Scan) -> Vec<String> {
        s.entries()
            .iter()
            .map(|e| String::from_utf8_lossy(e.path()).into_owned())
            .collect()
    }

    /// Premissa de todo teste de recusa: o arquivo válido ao lado **existe** na listagem. Sem isso
    /// o teste passa sobre um scanner que não lista nada.
    fn assert_readme_allowed(s: &Scan) {
        assert_eq!(
            decision(s, "README.md"),
            Some(Decision::Allowed),
            "premissa: README.md válido deveria estar permitido; entradas: {:?}",
            all_paths(s)
        );
    }

    /// Roda a varredura numa thread: um FIFO aberto por engano trava para sempre, e aqui isso
    /// vira falha em vez de um CI pendurado.
    fn run_or_fail_if_hung(tree: &Tree) -> Scan {
        let root = tree.root().to_path_buf();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(scan(&root, &Limits::default()));
        });
        rx.recv_timeout(Duration::from_secs(20))
            .expect("a varredura travou (um FIFO foi aberto?)")
            .expect("a raiz é válida")
    }

    #[test]
    fn lists_allowed_files_with_their_sizes_in_path_order() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("package.json", b"{}");
        t.write("docs/a.md", b"# a");
        t.write("docs.txt", b"x");
        t.write("src/main.rs", b"fn main(){}");
        let s = run(&t);
        let got: Vec<(String, u64, Decision)> = s
            .entries()
            .iter()
            .map(|e| {
                (
                    String::from_utf8_lossy(e.path()).into_owned(),
                    e.size(),
                    e.decision(),
                )
            })
            .collect();
        let want = vec![
            ("README.md".to_string(), 5, Decision::Allowed),
            (
                "docs.txt".to_string(),
                1,
                Decision::Ignored(Reason::OutsideList),
            ),
            ("docs/a.md".to_string(), 3, Decision::Allowed),
            ("package.json".to_string(), 2, Decision::Allowed),
            (
                "src/main.rs".to_string(),
                11,
                Decision::Ignored(Reason::OutsideList),
            ),
        ];
        assert_eq!(got, want);
        assert_eq!(s.status(), Status::Complete);
    }

    #[test]
    fn the_prompt_list_has_only_what_is_allowed() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("src/main.rs", b"fn main(){}");
        t.write(".env.production", b"TOKEN=1");
        let s = run(&t);
        assert_readme_allowed(&s);
        assert_eq!(allowed(&s), vec!["README.md".to_string()]);
        assert_eq!(
            decision(&s, ".env.production"),
            Some(Decision::Ignored(Reason::Secret)),
            "o usuário vê o item excluído e o motivo"
        );
    }

    #[test]
    fn a_missing_root_or_a_file_as_root_is_invalid() {
        let t = Tree::new();
        t.write("README.md", b"x");
        assert!(
            scan(t.root(), &Limits::default()).is_ok(),
            "premissa: a raiz válida funciona"
        );
        assert_eq!(
            scan(&t.path("nao-existe"), &Limits::default()),
            Err(ScanError::InvalidRoot)
        );
        assert_eq!(
            scan(&t.path("README.md"), &Limits::default()),
            Err(ScanError::InvalidRoot)
        );
    }

    #[test]
    fn a_root_that_is_a_symlink_is_accepted_with_and_without_a_trailing_slash() {
        let real = Tree::new();
        real.write("README.md", b"hello");
        let holder = Tree::new();
        holder.symlink(real.root(), "link");
        let plain = scan(&holder.path("link"), &Limits::default()).expect("raiz symlink aceita");
        assert_readme_allowed(&plain);
        let mut with_slash = holder.path("link").into_os_string();
        with_slash.push("/");
        let slashed = scan(Path::new(with_slash.as_os_str()), &Limits::default())
            .expect("raiz symlink com barra final");
        assert_eq!(slashed, plain);
    }

    #[test]
    fn symlinks_inside_the_root_are_ignored_and_never_followed() {
        let outside = Tree::new();
        outside.write("secret.md", b"top secret");
        outside.write("README.md", b"outside readme");
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.symlink(&outside.path("secret.md"), "docs/leak.md");
        t.symlink(outside.root(), "docs/linked-dir");
        let s = run(&t);
        assert_readme_allowed(&s);
        assert_eq!(
            decision(&s, "docs/leak.md"),
            Some(Decision::Ignored(Reason::Symlink))
        );
        assert_eq!(
            decision(&s, "docs/linked-dir"),
            Some(Decision::Ignored(Reason::Symlink))
        );
        assert_eq!(
            allowed(&s),
            vec!["README.md".to_string()],
            "nada de fora da raiz entra"
        );
    }

    #[test]
    fn a_symlink_in_an_intermediate_component_is_not_entered() {
        let outside = Tree::new();
        outside.write("docs/inner.md", b"outside");
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.symlink(&outside.path("docs"), "docs");
        let s = run(&t);
        assert_readme_allowed(&s);
        assert_eq!(
            decision(&s, "docs"),
            Some(Decision::Ignored(Reason::Symlink))
        );
        assert_eq!(decision(&s, "docs/inner.md"), None);
    }

    #[test]
    fn a_file_swapped_for_a_symlink_after_the_listing_is_not_read() {
        let outside = Tree::new();
        outside.write("secret.md", b"top secret");
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("package.json", b"{}");
        let swap_target = outside.path("secret.md");
        let readme = t.path("README.md");
        let s = scan_with_hook(t.root(), &Limits::default(), &mut |dir| {
            if dir.is_empty() {
                std::fs::remove_file(&readme).expect("remover o README");
                std::os::unix::fs::symlink(&swap_target, &readme).expect("trocar por symlink");
            }
        })
        .expect("a raiz é válida");
        assert_eq!(
            decision(&s, "package.json"),
            Some(Decision::Allowed),
            "premissa: o arquivo não trocado continua permitido"
        );
        assert_eq!(
            decision(&s, "README.md"),
            Some(Decision::Ignored(Reason::Symlink)),
            "o symlink posto depois da listagem não é lido"
        );
    }

    #[test]
    fn a_folder_swapped_for_a_symlink_after_the_listing_is_not_entered() {
        let outside = Tree::new();
        outside.write("README.md", b"outside readme");
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("docs/a.md", b"# a");
        let docs = t.path("docs");
        let target = outside.root().to_path_buf();
        let s = scan_with_hook(t.root(), &Limits::default(), &mut |dir| {
            if dir.is_empty() {
                std::fs::remove_dir_all(&docs).expect("remover a pasta");
                std::os::unix::fs::symlink(&target, &docs).expect("trocar por symlink");
            }
        })
        .expect("a raiz é válida");
        assert_readme_allowed(&s);
        assert_eq!(
            decision(&s, "docs"),
            Some(Decision::Ignored(Reason::Symlink)),
            "a pasta trocada por um link não é seguida; entradas: {:?}",
            all_paths(&s)
        );
        assert_eq!(allowed(&s), vec!["README.md".to_string()]);
    }

    #[test]
    fn a_file_swapped_for_a_fifo_or_a_folder_after_the_listing_is_not_opened_blocking() {
        let t = Tree::new();
        t.write("package.json", b"{}");
        t.write("README.md", b"hello");
        t.write("docs/a.md", b"# a");
        let readme = t.path("README.md");
        let doc = t.path("docs/a.md");
        let root = t.root().to_path_buf();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let result = scan_with_hook(&root, &Limits::default(), &mut |dir| {
                if dir.is_empty() {
                    std::fs::remove_file(&readme).expect("remover o README");
                    rustix::fs::mknodat(
                        rustix::fs::CWD,
                        &readme,
                        rustix::fs::FileType::Fifo,
                        rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
                        0,
                    )
                    .expect("trocar por FIFO");
                } else if dir == b"docs" {
                    std::fs::remove_file(&doc).expect("remover o doc");
                    std::fs::create_dir(&doc).expect("trocar por pasta");
                }
            });
            let _ = tx.send(result);
        });
        let s = rx
            .recv_timeout(Duration::from_secs(20))
            .expect("a varredura travou: o FIFO trocado foi aberto sem NONBLOCK?")
            .expect("a raiz é válida");
        assert_eq!(
            decision(&s, "package.json"),
            Some(Decision::Allowed),
            "premissa: o arquivo não trocado continua permitido"
        );
        assert_eq!(
            decision(&s, "README.md"),
            Some(Decision::Ignored(Reason::SpecialFile)),
            "o FIFO posto depois da listagem não é lido"
        );
        assert_eq!(
            decision(&s, "docs/a.md"),
            Some(Decision::Ignored(Reason::SpecialFile)),
            "a pasta posta no lugar do arquivo não é lida como arquivo"
        );
    }

    #[test]
    fn a_fifo_is_ignored_and_the_scan_does_not_hang() {
        let t = Tree::new();
        t.write("package.json", b"{}");
        t.fifo("README.md");
        let s = run_or_fail_if_hung(&t);
        assert_eq!(decision(&s, "package.json"), Some(Decision::Allowed));
        assert_eq!(
            decision(&s, "README.md"),
            Some(Decision::Ignored(Reason::SpecialFile))
        );
    }

    #[test]
    fn an_unreadable_folder_beside_a_valid_file_makes_the_scan_incomplete() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("docs/a.md", b"# a");
        if !t.deny("docs") {
            return;
        }
        let s = run(&t);
        assert_readme_allowed(&s);
        assert_eq!(
            decision(&s, "docs"),
            Some(Decision::Ignored(Reason::NoAccess))
        );
        assert_eq!(s.status(), Status::Incomplete, "sem acesso nunca é 'limpo'");
    }

    #[test]
    fn an_unreadable_candidate_file_is_no_access_and_incomplete() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("package.json", b"{}");
        if !t.deny("package.json") {
            return;
        }
        let s = run(&t);
        assert_readme_allowed(&s);
        assert_eq!(
            decision(&s, "package.json"),
            Some(Decision::Ignored(Reason::NoAccess))
        );
        assert_eq!(s.status(), Status::Incomplete);
    }

    #[test]
    fn secret_names_that_the_list_would_allow_are_excluded_by_the_secret_rule() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        let names = [
            "docs/credentials.txt",
            "docs/Credentials.md",
            "docs/kubeconfig.md",
            "docs/id_rsa.txt",
            "docs/.env.md",
            "docs/terraform.tfstate.md",
            "README.env.md",
            "docs/prod.env.md",
            "docs/private.key.md",
            "credentials/README.md",
            ".env/README.md",
        ];
        for n in names {
            t.write(n, b"x");
        }
        let s = run(&t);
        assert_readme_allowed(&s);
        let wrong: Vec<String> = names
            .iter()
            .filter(|n| decision(&s, n) != Some(Decision::Ignored(Reason::Secret)))
            .map(|n| format!("{n}: {:?}", decision(&s, n)))
            .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
        assert_eq!(allowed(&s), vec!["README.md".to_string()]);
    }

    #[test]
    fn a_nul_in_the_first_8_kib_means_not_text_and_utf16_too() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("docs/binary.md", b"abc\0def");
        t.write("docs/utf16.md", &[0xff, 0xfe, b'h', 0, b'i', 0]);
        let s = run(&t);
        assert_readme_allowed(&s);
        assert_eq!(
            decision(&s, "docs/binary.md"),
            Some(Decision::Ignored(Reason::NotText))
        );
        assert_eq!(
            decision(&s, "docs/utf16.md"),
            Some(Decision::Ignored(Reason::NotText))
        );
    }

    #[test]
    fn a_nul_right_after_the_old_8_kib_probe_is_now_seen_and_is_not_text() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        let mut late = vec![b'a'; 8192];
        late.push(0);
        t.write("docs/late-nul.md", &late);
        let mut early = vec![b'a'; 8191];
        early.push(0);
        t.write("docs/last-checked.md", &early);
        let s = run(&t);
        assert_readme_allowed(&s);
        assert_eq!(
            decision(&s, "docs/last-checked.md"),
            Some(Decision::Ignored(Reason::NotText)),
            "o byte 8191 é visto"
        );
        assert_eq!(
            decision(&s, "docs/late-nul.md"),
            Some(Decision::Ignored(Reason::NotText)),
            "a fatia 4 lê o conteúdo inteiro: o NUL depois do byte 8192 também é visto"
        );
    }

    #[test]
    fn the_per_file_ceiling_accepts_the_exact_size_and_refuses_one_more_never_truncating() {
        let l = limits(|s| s.max_file_bytes = 10);
        let t = Tree::new();
        t.write("README.md", &[b'a'; 10]);
        t.write("docs/over.md", &[b'a'; 11]);
        let s = run_with(&t, &l);
        assert_eq!(decision(&s, "README.md"), Some(Decision::Allowed));
        assert_eq!(
            decision(&s, "docs/over.md"),
            Some(Decision::Ignored(Reason::AboveCeiling))
        );
        assert_eq!(s.status(), Status::Complete);
    }

    #[test]
    fn the_total_bytes_ceiling_aborts_with_no_partial_list_one_byte_over() {
        let l = limits(|s| s.max_total_bytes = 10);
        let ok = Tree::new();
        ok.write("README.md", &[b'a'; 5]);
        ok.write("package.json", &[b'a'; 5]);
        let s = run_with(&ok, &l);
        assert_eq!(s.status(), Status::Complete, "5 + 5 cabe em 10");
        assert_eq!(allowed(&s).len(), 2);

        let over = Tree::new();
        over.write("README.md", &[b'a'; 5]);
        over.write("package.json", &[b'a'; 6]);
        let s = run_with(&over, &l);
        assert_eq!(s.status(), Status::CeilingExceeded(Ceiling::TotalBytes));
        assert!(
            s.entries().is_empty(),
            "sem lista parcial: {:?}",
            all_paths(&s)
        );
    }

    #[test]
    fn only_allowed_files_count_toward_the_total_bytes() {
        let l = limits(|s| s.max_total_bytes = 10);
        let t = Tree::new();
        t.write("README.md", &[b'a'; 10]);
        t.write("src/big.rs", &[b'a'; 5_000]);
        let s = run_with(&t, &l);
        assert_readme_allowed(&s);
        assert_eq!(s.status(), Status::Complete);
    }

    #[test]
    fn the_permitted_files_ceiling_aborts_one_over() {
        let l = limits(|s| s.max_permitted_files = 2);
        let ok = Tree::new();
        ok.write("README.md", b"a");
        ok.write("package.json", b"a");
        assert_eq!(run_with(&ok, &l).status(), Status::Complete);

        let over = Tree::new();
        over.write("README.md", b"a");
        over.write("package.json", b"a");
        over.write("Cargo.toml", b"a");
        let s = run_with(&over, &l);
        assert_eq!(s.status(), Status::CeilingExceeded(Ceiling::PermittedFiles));
        assert!(s.entries().is_empty());
    }

    #[test]
    fn the_entries_ceiling_counts_files_and_folders_and_aborts_one_over() {
        // README.md, package.json, docs (pasta) e docs/a.md: 4 entradas.
        let build = || {
            let t = Tree::new();
            t.write("README.md", b"a");
            t.write("package.json", b"a");
            t.write("docs/a.md", b"a");
            t
        };
        let t = build();
        let s = run_with(&t, &limits(|s| s.max_entries = 4));
        assert_eq!(s.status(), Status::Complete, "4 entradas cabem em 4");
        assert_eq!(allowed(&s).len(), 3);

        let t = build();
        let s = run_with(&t, &limits(|s| s.max_entries = 3));
        assert_eq!(s.status(), Status::CeilingExceeded(Ceiling::Entries));
        assert!(s.entries().is_empty());
    }

    #[test]
    fn a_folder_with_more_entries_than_the_ceiling_aborts_while_listing_not_after() {
        let t = Tree::new();
        t.write("README.md", b"a");
        for i in 0..40 {
            t.write(&format!("docs/f{i}.md"), b"a");
        }
        let mut listed_dirs: Vec<Vec<u8>> = Vec::new();
        let s = scan_with_hook(t.root(), &limits(|s| s.max_entries = 3), &mut |d| {
            listed_dirs.push(d.to_vec());
        })
        .expect("a raiz é válida");
        assert_eq!(s.status(), Status::CeilingExceeded(Ceiling::Entries));
        assert!(
            listed_dirs.contains(&Vec::new()),
            "premissa: a raiz foi listada e passou pelo gancho: {listed_dirs:?}"
        );
        assert!(
            !listed_dirs.contains(&b"docs".to_vec()),
            "a pasta com 40 entradas foi lida inteira antes de abortar (memória e tempo sem teto): {listed_dirs:?}"
        );
    }

    #[test]
    fn listing_counts_what_sibling_folders_already_listed_not_only_what_was_descended() {
        // Teto de 5 entradas. A raiz lista 2 nomes (README.md e docs), `docs` lista 3 (a, b, c): 5
        // de 5 já listados, inclusive `b` e `c`, que ainda não foram percorridas. `docs/a` tem 2
        // arquivos. Contando só o que foi percorrido (README.md, docs, a = 3), sobrariam 2 e `a`
        // seria lida; contando o listado, sobram 0 e a listagem de `a` aborta antes do gancho.
        let t = Tree::new();
        t.write("docs/a/f1.md", b"x");
        t.write("docs/a/f2.md", b"x");
        for dir in ["b", "c"] {
            for f in ["f1.md", "f2.md", "f3.md"] {
                t.write(&format!("docs/{dir}/{f}"), b"x");
            }
        }
        t.write("README.md", b"x");
        let mut listed_dirs: Vec<Vec<u8>> = Vec::new();
        let s = scan_with_hook(t.root(), &limits(|s| s.max_entries = 5), &mut |d| {
            listed_dirs.push(d.to_vec());
        })
        .expect("a raiz é válida");
        assert_eq!(s.status(), Status::CeilingExceeded(Ceiling::Entries));
        assert!(
            listed_dirs.contains(&b"docs".to_vec()),
            "premissa: `docs` foi listada: {listed_dirs:?}"
        );
        assert!(
            !listed_dirs.contains(&b"docs/a".to_vec()),
            "`docs/a` foi listada com o teto já gasto pelos pais: {listed_dirs:?}"
        );
    }

    #[test]
    fn git_name_variants_share_the_ceiling_of_pruned_items() {
        // `.git`, `.GIT` e `.Git` nunca são listados, mas cada variante é um `statat` a mais: sem
        // teto, 1.032 variantes por pasta somariam sem fim (revisão do delta pós-auditoria).
        let t = Tree::new();
        t.write("README.md", b"a");
        for name in [".git", ".GIT", ".Git"] {
            t.write(&format!("{name}/HEAD"), b"x");
        }
        let s = run_with(&t, &limits(|s| s.max_pruned_entries = 2));
        assert_eq!(s.status(), Status::CeilingExceeded(Ceiling::PrunedEntries));
        let s = run_with(&t, &limits(|s| s.max_pruned_entries = 3));
        assert_eq!(s.status(), Status::Complete, "3 variantes cabem em 3");
        assert_eq!(allowed(&s), vec!["README.md".to_string()]);
    }

    #[test]
    fn pruned_folders_have_their_own_ceiling_exact_passes_one_more_aborts() {
        let build = |names: &[&str]| {
            let t = Tree::new();
            t.write("README.md", b"a");
            for n in names {
                t.write(&format!("{n}/x.md"), b"a");
            }
            t
        };
        let l = limits(|s| s.max_pruned_entries = 2);

        let t = build(&["node_modules", "target"]);
        let s = run_with(&t, &l);
        assert_readme_allowed(&s);
        assert_eq!(s.status(), Status::Complete, "2 podadas cabem em 2");

        let t = build(&["node_modules", "target", "venv"]);
        let s = run_with(&t, &l);
        assert_eq!(s.status(), Status::CeilingExceeded(Ceiling::PrunedEntries));
        assert!(s.entries().is_empty());
    }

    const EXPORT_NAMES: [&str; 9] = [
        "headlines.md",
        "subheadlines.md",
        "short-descriptions.md",
        "long-descriptions.md",
        "ads.md",
        "captions.md",
        "calls-to-action.md",
        "features.md",
        "slogans.md",
    ];

    const EXPORT_IGNORED: Option<Decision> = Some(Decision::Ignored(Reason::HeraldExport));

    #[test]
    fn exported_copies_are_listed_but_never_collected() {
        let t = Tree::new();
        t.write("README.md", b"a");
        let mut paths: Vec<String> = Vec::new();
        for folder in [
            "docs/marketing/campaign-001/copies",
            "a/doc/marketing/campaign-999/copies",
        ] {
            paths.extend(EXPORT_NAMES.iter().map(|name| format!("{folder}/{name}")));
        }
        // Em disco que não diferencia caixa o export pode cair numa pasta já existente.
        paths.extend(
            [
                "docs/Marketing/campaign-002/copies/ADS.md",
                "docs/marketing/campaign-003/COPIES/ads.md",
                "docs/marketing/Campaign-004/copies/ads.md",
            ]
            .map(String::from),
        );
        for path in &paths {
            t.write(path, b"texto da IA");
        }
        let got = collect(t.root(), &Limits::default()).expect("a raiz é válida");
        assert_readme_allowed(got.scan());
        let wrong: Vec<String> = paths
            .iter()
            .filter(|p| decision(got.scan(), p) != EXPORT_IGNORED)
            .map(|p| format!("{p}: {:?}", decision(got.scan(), p)))
            .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
        let collected: Vec<String> = got
            .contents()
            .iter()
            .map(|c| String::from_utf8_lossy(c.path()).into_owned())
            .collect();
        assert_eq!(collected, vec!["README.md".to_string()]);
    }

    #[test]
    fn an_exported_copy_outside_docs_stays_outside_the_list() {
        let t = Tree::new();
        t.write("README.md", b"a");
        t.write("marketing/campaign-001/copies/ads.md", b"x");
        let s = run(&t);
        assert_readme_allowed(&s);
        assert_eq!(
            decision(&s, "marketing/campaign-001/copies/ads.md"),
            Some(Decision::Ignored(Reason::OutsideList))
        );
    }

    #[test]
    fn a_path_that_only_looks_like_an_export_is_allowed() {
        let t = Tree::new();
        let paths = [
            "docs/marketing/campaign-001/brief.md",
            "docs/marketing/campaign-001/copies/notas.md",
            "docs/marketing/campaign-001/copies/ads.txt",
            "docs/marketing/campaign-001/drafts/ads.md",
            "docs/marketing/campaign-001/copies/sub/ads.md",
            "docs/marketing/campaign-001/ads.md",
            "docs/marketing/campaign-1/copies/ads.md",
            "docs/marketing/campaign-0001/copies/ads.md",
            "docs/marketing/campaign-abc/copies/ads.md",
            "docs/marketing/campaign-01a/copies/ads.md",
            "docs/marketing/launch-001/copies/ads.md",
            "docs/marketing/workshop-001/copies/ads.md",
            "docs/marketing/old/campaign-001/copies/ads.md",
            "docs/campaign-001/copies/ads.md",
            "docs/xmarketing/campaign-001/copies/ads.md",
        ];
        for path in paths {
            t.write(path, b"a");
        }
        let s = run(&t);
        let wrong: Vec<String> = paths
            .iter()
            .filter(|p| decision(&s, p) != Some(Decision::Allowed))
            .map(|p| format!("{p}: {:?}", decision(&s, p)))
            .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn an_exported_copy_is_not_read_and_does_not_count_against_the_ceilings() {
        let t = Tree::new();
        t.write("README.md", b"a");
        let copy = "docs/marketing/campaign-001/copies/ads.md";
        t.write(copy, b"password = \"hunter2-and-more\"");
        let s = run(&t);
        assert_readme_allowed(&s);
        assert_eq!(decision(&s, copy), EXPORT_IGNORED, "não é lido");

        let t = Tree::new();
        t.write("README.md", b"a");
        t.write(copy, b"texto da IA");
        let s = run_with(&t, &limits(|s| s.max_permitted_files = 1));
        assert_eq!(s.status(), Status::Complete, "o export não conta");
        assert_eq!(allowed(&s), vec!["README.md".to_string()]);
    }

    #[test]
    fn an_oversized_or_unreadable_exported_copy_is_not_opened() {
        let t = Tree::new();
        t.write("README.md", b"a");
        let big = "docs/marketing/campaign-001/copies/slogans.md";
        t.write(big, &vec![b'a'; 70_000]);
        let copy = "docs/marketing/campaign-001/copies/ads.md";
        t.write(copy, b"texto da IA");
        if !t.deny(copy) {
            return;
        }
        let s = run(&t);
        assert_readme_allowed(&s);
        assert_eq!(decision(&s, big), EXPORT_IGNORED);
        assert_eq!(decision(&s, copy), EXPORT_IGNORED);
        assert_eq!(s.status(), Status::Complete);
    }

    #[test]
    fn a_folder_that_can_be_read_but_not_entered_is_no_access_and_incomplete() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("docs/a.md", b"# a");
        // `docs` fica legível mas sem `x`. Medido no CI (a6b0c78): o `Dir::read_from` do rustix
        // reabre `.` e isso exige `x`, então a falha é da pasta (`docs`), não de cada entrada. O
        // ramo `kind: None` (`statat` que falha numa entrada que sumiu) só se alcança por corrida
        // e **não tem teste**: fica "não verificado".
        if !t.deny_enter("docs") {
            return;
        }
        let s = run(&t);
        assert_readme_allowed(&s);
        assert_eq!(
            decision(&s, "docs"),
            Some(Decision::Ignored(Reason::NoAccess))
        );
        assert_eq!(decision(&s, "docs/a.md"), None);
        assert_eq!(s.status(), Status::Incomplete);
    }

    #[test]
    fn a_mount_point_is_not_crossed() {
        use std::os::unix::fs::MetadataExt;
        let dev = std::fs::metadata("/dev").map(|m| m.dev());
        let shm = std::fs::symlink_metadata("/dev/shm").map(|m| m.dev());
        let (Ok(dev), Ok(shm)) = (dev, shm) else {
            eprintln!("PULADO: sem /dev/shm");
            assert!(std::env::var_os("CI").is_none(), "o CI tem /dev/shm");
            return;
        };
        if dev == shm {
            eprintln!("PULADO: /dev/shm não é outro dispositivo aqui");
            assert!(
                std::env::var_os("CI").is_none(),
                "no CI /dev/shm é um tmpfs"
            );
            return;
        }
        let s = scan(Path::new("/dev"), &Limits::default()).expect("/dev é uma pasta");
        assert_eq!(
            decision(&s, "shm"),
            Some(Decision::Ignored(Reason::OtherDevice)),
            "o tmpfs de /dev/shm é outro dispositivo e não é atravessado"
        );
    }

    #[test]
    fn a_path_deeper_than_the_ceiling_is_ignored_and_the_scan_is_incomplete() {
        let l = limits(|s| s.max_depth = 2);
        let t = Tree::new();
        t.write("README.md", b"a");
        t.write("docs/a.md", b"a");
        t.write("docs/sub/b.md", b"a");
        let s = run_with(&t, &l);
        assert_readme_allowed(&s);
        assert_eq!(
            decision(&s, "docs/a.md"),
            Some(Decision::Allowed),
            "profundidade 2 cabe em 2"
        );
        assert_eq!(
            decision(&s, "docs/sub/b.md"),
            Some(Decision::Ignored(Reason::PathAboveCeiling))
        );
        assert_eq!(s.status(), Status::Incomplete);
    }

    #[test]
    fn a_component_or_path_over_the_byte_ceiling_is_ignored_exact_size_passes() {
        let l = limits(|s| s.max_component_bytes = 9);
        let t = Tree::new();
        t.write("README.md", b"a"); // 9 bytes: no teto exato
        t.write("README.rst", b"a"); // 10 bytes: um a mais
        let s = run_with(&t, &l);
        assert_eq!(decision(&s, "README.md"), Some(Decision::Allowed));
        assert_eq!(
            decision(&s, "README.rst"),
            Some(Decision::Ignored(Reason::PathAboveCeiling))
        );
        assert_eq!(s.status(), Status::Incomplete);

        let l = limits(|s| s.max_path_bytes = 12);
        let t = Tree::new();
        t.write("docs/abcd.md", b"a"); // 12 bytes: no teto exato
        t.write("docs/abcde.md", b"a"); // 13 bytes: um a mais
        let s = run_with(&t, &l);
        assert_eq!(decision(&s, "docs/abcd.md"), Some(Decision::Allowed));
        assert_eq!(
            decision(&s, "docs/abcde.md"),
            Some(Decision::Ignored(Reason::PathAboveCeiling))
        );
        assert_eq!(s.status(), Status::Incomplete);
    }

    #[test]
    fn an_abort_ceiling_beats_an_incomplete_scan() {
        let l = limits(|s| s.max_permitted_files = 1);
        let t = Tree::new();
        t.write("README.md", b"a");
        t.write("package.json", b"a");
        t.write("docs/a.md", b"a");
        if !t.deny("docs") {
            return;
        }
        let s = run_with(&t, &l);
        assert_eq!(s.status(), Status::CeilingExceeded(Ceiling::PermittedFiles));
        assert!(s.entries().is_empty());
    }

    #[test]
    fn pruned_folders_are_listed_without_children_and_do_not_count_as_entries() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        for dir in [
            "node_modules",
            "Node_Modules",
            "target",
            ".venv",
            "venv",
            "__pycache__",
        ] {
            t.write(&format!("{dir}/README.md"), b"inside");
        }
        // Só README.md conta: 1 entrada. Se a poda contasse, o teto de 1 estouraria.
        let s = run_with(&t, &limits(|s| s.max_entries = 1));
        assert_readme_allowed(&s);
        assert_eq!(s.status(), Status::Complete);
        let wrong: Vec<String> = [
            "node_modules",
            "Node_Modules",
            "target",
            ".venv",
            "venv",
            "__pycache__",
        ]
        .iter()
        .filter(|d| decision(&s, d) != Some(Decision::Ignored(Reason::Pruned)))
        .map(|d| d.to_string())
        .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
        let children: Vec<String> = all_paths(&s)
            .into_iter()
            .filter(|p| p.contains('/'))
            .collect();
        assert!(
            children.is_empty(),
            "a pasta podada não é aberta: {children:?}"
        );
    }

    /// Monta um `.git` que o `git` de verdade aceita, com `core.fsmonitor` apontando para um script
    /// executável que cria um marcador. Devolve o caminho do marcador.
    fn plant_fsmonitor(t: &Tree) -> std::path::PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let marker = t.path("marker-ran");
        let script = t.path("fsmonitor.sh");
        t.write(
            "fsmonitor.sh",
            format!("#!/bin/sh\ntouch {}\n", marker.display()).as_bytes(),
        );
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
            .expect("tornar o script executável");
        t.write(
            ".git/config",
            format!(
                "[core]\n\trepositoryformatversion = 0\n\tfsmonitor = {}\n",
                script.display()
            )
            .as_bytes(),
        );
        t.write(".git/HEAD", b"ref: refs/heads/main\n");
        t.write(".git/objects/.keep", b"");
        t.write(".git/refs/.keep", b"");
        marker
    }

    /// Controle do teste abaixo: sem ele, "o marcador não apareceu" passa sobre um fixture que o
    /// próprio `git` não aceitaria (auditoria: sem `objects/`, `refs/` e `+x` o `git status` nem
    /// chega a chamar o script). Aqui o `git status` de verdade **tem** de criar o marcador.
    #[test]
    fn the_fsmonitor_fixture_is_able_to_detect_a_git_call() {
        let t = Tree::new();
        let marker = plant_fsmonitor(&t);
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(t.root())
            .arg("status")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .expect("o git precisa existir para o controle");
        assert!(
            marker.exists(),
            "o fixture não detecta uma chamada ao git; git status saiu {:?}: {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn git_folder_and_gitmodules_are_never_listed_and_no_git_hook_runs() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write(".gitmodules", b"[submodule \"x\"]\n\tpath = x\n");
        let marker = plant_fsmonitor(&t);
        let s = run(&t);
        assert_readme_allowed(&s);
        let leaked: Vec<String> = all_paths(&s)
            .into_iter()
            .filter(|p| p.starts_with(".git"))
            .filter(|p| p != ".gitignore")
            .collect();
        assert!(leaked.is_empty(), "{leaked:?}");
        assert!(
            !marker.exists(),
            "o fsmonitor do .git/config não pode rodar"
        );
    }

    #[test]
    fn hostile_names_are_kept_as_exact_bytes_for_the_escape_to_handle() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        let hostile: [&[u8]; 3] = [b"docs/a\nb.md", b"docs/\x1b[2Jc.md", b"docs/\xff\xfed.md"];
        for h in hostile {
            let p = t.root().join(OsStr::from_bytes(h));
            std::fs::create_dir_all(p.parent().expect("pai")).expect("criar docs");
            std::fs::write(p, b"x").expect("gravar");
        }
        let s = run(&t);
        assert_readme_allowed(&s);
        let missing: Vec<String> = hostile
            .iter()
            .filter(|h| {
                !s.entries()
                    .iter()
                    .any(|e| e.path() == **h && e.decision() == Decision::Allowed)
            })
            .map(|h| format!("{h:?}"))
            .collect();
        assert!(missing.is_empty(), "nome alterado ou ausente: {missing:#?}");
    }

    const SECRET_TEXT: &[u8] = b"Authorization: Bearer abcdef1234567890";

    fn collect_with_hooks(
        tree: &Tree,
        limits: &Limits,
        after_listing: &mut dyn FnMut(&[u8]),
        before_read: &mut dyn FnMut(&[u8]),
    ) -> Collected {
        let (scan, contents) = scan_inner(tree.root(), limits, true, after_listing, before_read)
            .expect("a raiz é válida");
        Collected { scan, contents }
    }

    fn collect_run(tree: &Tree) -> Collected {
        collect(tree.root(), &Limits::default()).expect("a raiz é válida")
    }

    #[test]
    fn a_file_with_secret_content_is_ignored_and_absent_from_the_prompt_list() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("docs/token.md", SECRET_TEXT);
        let s = run(&t);
        assert_readme_allowed(&s);
        assert_eq!(
            decision(&s, "docs/token.md"),
            Some(Decision::Ignored(Reason::SecretContent))
        );
        assert_eq!(allowed(&s), vec!["README.md".to_string()]);
        assert_eq!(s.status(), Status::Complete);
    }

    #[test]
    fn a_secret_after_the_old_eight_kib_probe_is_still_found() {
        let t = Tree::new();
        let mut body = vec![b'a'; 8192];
        body.push(b'\n');
        body.extend_from_slice(SECRET_TEXT);
        t.write("docs/late.md", &body);
        let s = run(&t);
        assert_eq!(
            decision(&s, "docs/late.md"),
            Some(Decision::Ignored(Reason::SecretContent)),
            "o segredo depois do byte 8192 tem de ser visto"
        );
        assert!(allowed(&s).is_empty());
    }

    #[test]
    fn late_nul_and_invalid_utf8_are_not_text_but_late_utf8_text_is() {
        let t = Tree::new();
        let mut nul = vec![b'a'; 9000];
        nul.push(0);
        let mut bad = vec![b'a'; 9000];
        bad.push(0xff);
        let good = "ação ".repeat(4000);
        t.write("docs/nul.md", &nul);
        t.write("docs/bad.md", &bad);
        t.write("docs/good.md", good.as_bytes());
        let s = run(&t);
        assert_eq!(
            decision(&s, "docs/nul.md"),
            Some(Decision::Ignored(Reason::NotText)),
            "NUL depois dos 8 KiB"
        );
        assert_eq!(
            decision(&s, "docs/bad.md"),
            Some(Decision::Ignored(Reason::NotText)),
            "UTF-8 inválido depois dos 8 KiB"
        );
        assert_eq!(decision(&s, "docs/good.md"), Some(Decision::Allowed));
    }

    #[test]
    fn a_file_excluded_for_secret_content_does_not_count_toward_the_ceilings() {
        let l = limits(|s| {
            s.max_permitted_files = 1;
            s.max_total_bytes = 3;
        });
        let t = Tree::new();
        t.write("README.md", b"abc");
        t.write("docs/token.md", SECRET_TEXT);
        let s = run_with(&t, &l);
        assert_eq!(decision(&s, "README.md"), Some(Decision::Allowed));
        assert_eq!(
            decision(&s, "docs/token.md"),
            Some(Decision::Ignored(Reason::SecretContent))
        );
        assert_eq!(
            s.status(),
            Status::Complete,
            "o arquivo excluído pelo conteúdo não consome o teto"
        );
    }

    #[test]
    fn a_file_that_grows_after_the_open_is_above_the_ceiling_and_shows_the_descriptor_size() {
        let l = limits(|s| s.max_file_bytes = 16);
        let t = Tree::new();
        t.write("README.md", b"0123456789");
        let readme = t.path("README.md");
        let (s, _) = scan_inner(t.root(), &l, false, &mut |_| {}, &mut |path| {
            if path == b"README.md" {
                let mut f = std::fs::OpenOptions::new()
                    .append(true)
                    .open(&readme)
                    .expect("abrir");
                std::io::Write::write_all(&mut f, b"0123456789").expect("crescer");
            }
        })
        .expect("a raiz é válida");
        assert_eq!(
            decision(&s, "README.md"),
            Some(Decision::Ignored(Reason::AboveCeiling))
        );
        let size = s
            .entries()
            .iter()
            .find(|e| e.path() == b"README.md")
            .map(|e| e.size());
        assert_eq!(
            size,
            Some(20),
            "o tamanho mostrado é o do arquivo que cresceu"
        );
    }

    #[test]
    fn the_total_bytes_ceiling_uses_the_bytes_read_not_the_stat_size() {
        let l = limits(|s| s.max_total_bytes = 10);
        let t = Tree::new();
        t.write("README.md", b"12345");
        let readme = t.path("README.md");
        let (s, _) = scan_inner(t.root(), &l, false, &mut |_| {}, &mut |path| {
            if path == b"README.md" {
                let mut f = std::fs::OpenOptions::new()
                    .append(true)
                    .open(&readme)
                    .expect("abrir");
                std::io::Write::write_all(&mut f, b"0123456").expect("crescer");
            }
        })
        .expect("a raiz é válida");
        assert_eq!(s.status(), Status::CeilingExceeded(Ceiling::TotalBytes));
    }

    #[test]
    fn a_file_that_shrank_after_the_open_is_allowed_with_the_bytes_read_as_size() {
        let l = limits(|s| s.max_total_bytes = 5);
        let t = Tree::new();
        t.write("README.md", b"1234567890");
        let readme = t.path("README.md");
        let (s, _) = scan_inner(t.root(), &l, false, &mut |_| {}, &mut |path| {
            if path == b"README.md" {
                std::fs::write(&readme, b"abc").expect("encolher");
            }
        })
        .expect("a raiz é válida");
        assert_eq!(decision(&s, "README.md"), Some(Decision::Allowed));
        let size = s
            .entries()
            .iter()
            .find(|e| e.path() == b"README.md")
            .map(|e| e.size());
        assert_eq!(size, Some(3));
        assert_eq!(s.status(), Status::Complete);
    }

    #[test]
    fn collect_returns_the_fresh_listing_and_the_texts_of_the_allowed_files() {
        let t = Tree::new();
        // Criados fora da ordem de caminho de propósito (package.json primeiro; docs/f09..f00 na
        // ordem inversa): sem o `sort_by` de `contents`, a ordem do `readdir` não sai a de caminho.
        t.write("package.json", b"{}");
        t.write("README.md", b"# ola");
        for i in (0..10).rev() {
            t.write(&format!("docs/f{i:02}.md"), b"x");
        }
        // `docs-extra` ordena depois de `docs` por nome, mas o caminho `docs-extra/README.md` ordena
        // antes de `docs/f00.md` (`-` < `/`): é o que faz a ordem do walk diferir da de caminho.
        t.write("docs-extra/README.md", b"extra");
        t.write("docs/token.md", SECRET_TEXT);
        t.write("docs/nul.md", b"a\0b");
        t.write("src/main.rs", b"fn main(){}");
        let c = collect_run(&t);
        assert_eq!(c.scan(), &run(&t));
        let got: Vec<(String, String)> = c
            .contents()
            .iter()
            .map(|f| {
                (
                    String::from_utf8_lossy(f.path()).into_owned(),
                    f.text().to_string(),
                )
            })
            .collect();
        let mut want = vec![
            ("README.md".to_string(), "# ola".to_string()),
            ("docs-extra/README.md".to_string(), "extra".to_string()),
        ];
        for i in 0..10 {
            want.push((format!("docs/f{i:02}.md"), "x".to_string()));
        }
        want.push(("package.json".to_string(), "{}".to_string()));
        assert_eq!(got, want);
        assert_eq!(
            decision(c.scan(), "docs/token.md"),
            Some(Decision::Ignored(Reason::SecretContent))
        );
        assert_eq!(
            decision(c.scan(), "docs/nul.md"),
            Some(Decision::Ignored(Reason::NotText))
        );
        let (scan, contents) = c.into_parts();
        assert_eq!(scan, run(&t));
        assert_eq!(contents.len(), 13);
    }

    #[test]
    fn collect_rechecks_content_changed_after_the_listing() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("package.json", b"{}");
        let before = run(&t);
        assert_readme_allowed(&before);
        t.write("README.md", SECRET_TEXT);
        let c = collect_run(&t);
        assert_eq!(
            decision(c.scan(), "README.md"),
            Some(Decision::Ignored(Reason::SecretContent)),
            "o texto de agora é que decide"
        );
        assert_eq!(
            c.contents().iter().map(|f| f.path()).collect::<Vec<_>>(),
            vec![b"package.json".as_slice()]
        );
    }

    #[test]
    fn collect_does_not_follow_a_file_swapped_for_a_symlink_after_listing() {
        let outside = Tree::new();
        outside.write("secret.md", b"outside readme");
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("package.json", b"{}");
        let readme = t.path("README.md");
        let target = outside.path("secret.md");
        let c = collect_with_hooks(
            &t,
            &Limits::default(),
            &mut |dir| {
                if dir.is_empty() {
                    std::fs::remove_file(&readme).expect("remover o README");
                    std::os::unix::fs::symlink(&target, &readme).expect("trocar por symlink");
                }
            },
            &mut |_| {},
        );
        assert_eq!(
            decision(c.scan(), "README.md"),
            Some(Decision::Ignored(Reason::Symlink))
        );
        assert_eq!(
            c.contents().iter().map(|f| f.path()).collect::<Vec<_>>(),
            vec![b"package.json".as_slice()]
        );
    }

    #[test]
    fn collect_reports_a_file_removed_after_listing_as_no_access_and_incomplete() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("package.json", b"{}");
        let readme = t.path("README.md");
        let c = collect_with_hooks(
            &t,
            &Limits::default(),
            &mut |dir| {
                if dir.is_empty() {
                    std::fs::remove_file(&readme).expect("remover o README");
                }
            },
            &mut |_| {},
        );
        assert_eq!(
            decision(c.scan(), "README.md"),
            Some(Decision::Ignored(Reason::NoAccess))
        );
        assert_eq!(c.scan().status(), Status::Incomplete);
        assert_eq!(
            c.contents().iter().map(|f| f.path()).collect::<Vec<_>>(),
            vec![b"package.json".as_slice()]
        );
    }

    #[test]
    fn grown_size_never_reports_less_than_what_was_read() {
        assert_eq!(grown_size(None, 17), 17);
        assert_eq!(grown_size(Some(20), 17), 20);
        assert_eq!(
            grown_size(Some(5), 17),
            17,
            "o arquivo encolheu depois da leitura"
        );
    }

    #[test]
    fn debug_of_a_collected_redacts_the_text() {
        let t = Tree::new();
        t.write("README.md", b"conteudo privado do repositorio");
        let c = collect_run(&t);
        let debug = format!("{c:?}");
        assert!(debug.contains("<redigido>"), "{debug}");
        assert!(
            !debug.contains("conteudo privado"),
            "o texto do arquivo vazou no Debug: {debug}"
        );
    }
}
