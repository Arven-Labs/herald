//! Reconhece, só pelo caminho, os textos que o export grava (ADR 0014):
//! `marketing/campaign-NNN/copies/<grupo>.md`, em qualquer profundidade. O texto exportado veio da
//! IA e não pode voltar à análise como se fosse do repositório; um arquivo escrito à mão nesse
//! caminho também fica de fora. Não lê o arquivo: um export interrompido, sem `campaign-info.json`,
//! também é reconhecido.

/// Os nomes que o export grava. **Só se acrescenta, nunca se remove nem se renomeia:** os exports
/// antigos continuam nos repositórios. Quem grava é o `herald-analysis` (`export.rs`), e o teste
/// `texts_exported_into_the_repository_are_not_collected_again` une os dois lados.
const COPY_FILES: [&[u8]; 9] = [
    b"headlines.md",
    b"subheadlines.md",
    b"short-descriptions.md",
    b"long-descriptions.md",
    b"ads.md",
    b"captions.md",
    b"calls-to-action.md",
    b"features.md",
    b"slogans.md",
];

/// O caminho relativo é um texto exportado pelo herald? Ignora a caixa: num disco que não a
/// diferencia, o export pode cair numa `Marketing/` que já existia.
pub(crate) fn is_export_copy(relative: &[u8]) -> bool {
    let mut parts = relative.rsplit(|b| *b == b'/');
    let (Some(name), Some(copies), Some(campaign), Some(marketing)) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    COPY_FILES
        .iter()
        .any(|copy| name.eq_ignore_ascii_case(copy))
        && copies.eq_ignore_ascii_case(b"copies")
        && is_campaign_folder(campaign)
        && marketing.eq_ignore_ascii_case(b"marketing")
        && name.is_empty()
}

/// `campaign-` seguido de três dígitos ASCII.
fn is_campaign_folder(folder: &[u8]) -> bool {
    folder.split_at_checked(9).is_some_and(|(prefix, number)| {
        prefix.eq_ignore_ascii_case(b"campaign-")
            && number.len() == 3
            && number.iter().all(u8::is_ascii_digit)
    })
}
