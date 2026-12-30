//! Escape do que o herald escreve no terminal (ADR 0006, "Escape da saída"; ADR 0005, T12).
//!
//! Lista de permitidos: só letra, número, pontuação, símbolo e o espaço ASCII passam como estão;
//! o resto vira `\u{hex}`. A barra invertida vira `\\` e bytes que não são UTF-8 viram `\xNN`
//! (minúsculo), para o escape ser injetivo: dois nomes diferentes nunca saem iguais.
//!
//! Categorias: `unicode-general-category =1.1.0` (Unicode 16.0.0). Ela não traz
//! `Default_Ignorable_Code_Point`; as 17 primeiras faixas abaixo são essa propriedade (Sessão 5;
//! o revisor da 1b-2 as conferiu contra o `ucd-16.0.0` da `regex-syntax`). **U+2800 e U+FFFC não
//! são da propriedade**: entram por acréscimo manual (a ADR 0006 os cita), e é só fail-closed.
//! Só importam as que as categorias deixariam passar (Lo e So: U+115F, U+1160, U+3164, U+FFA0,
//! U+2800, U+FFFC); as demais já escapam por serem Mn, Cf ou não atribuídas.

use std::fmt::Write;

use unicode_general_category::{get_general_category, GeneralCategory};

/// `(primeiro, último)`, inclusive.
const DEFAULT_IGNORABLE: &[(u32, u32)] = &[
    (0x00AD, 0x00AD),
    (0x034F, 0x034F),
    (0x061C, 0x061C),
    (0x115F, 0x1160),
    (0x17B4, 0x17B5),
    (0x180B, 0x180F),
    (0x200B, 0x200F),
    (0x202A, 0x202E),
    (0x2060, 0x206F),
    (0x2800, 0x2800),
    (0x3164, 0x3164),
    (0xFE00, 0xFE0F),
    (0xFEFF, 0xFEFF),
    (0xFFA0, 0xFFA0),
    (0xFFF0, 0xFFF8),
    (0xFFFC, 0xFFFC),
    (0x1BCA0, 0x1BCA3),
    (0x1D173, 0x1D17A),
    (0xE0000, 0xE0FFF),
];

/// Caractere que não aparece na tela: a tabela acima.
#[must_use]
pub fn is_invisible(c: char) -> bool {
    let cp = u32::from(c);
    DEFAULT_IGNORABLE
        .iter()
        .any(|&(lo, hi)| (lo..=hi).contains(&cp))
}

fn passes(c: char) -> bool {
    use GeneralCategory as G;
    if c == ' ' {
        return true;
    }
    if is_invisible(c) {
        return false;
    }
    matches!(
        get_general_category(c),
        G::UppercaseLetter
            | G::LowercaseLetter
            | G::TitlecaseLetter
            | G::ModifierLetter
            | G::OtherLetter
            | G::DecimalNumber
            | G::LetterNumber
            | G::OtherNumber
            | G::ConnectorPunctuation
            | G::DashPunctuation
            | G::OpenPunctuation
            | G::ClosePunctuation
            | G::InitialPunctuation
            | G::FinalPunctuation
            | G::OtherPunctuation
            | G::MathSymbol
            | G::CurrencySymbol
            | G::ModifierSymbol
            | G::OtherSymbol
    )
}

/// Escreve `bytes` (um nome ou caminho, não necessariamente UTF-8) de forma segura para o terminal.
#[must_use]
pub fn escape(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        for c in chunk.valid().chars() {
            if c == '\\' {
                out.push_str("\\\\");
            } else if passes(c) {
                out.push(c);
            } else {
                // `write!` em `String` não falha.
                let _ = write!(out, "\\u{{{:x}}}", u32::from(c));
            }
        }
        for b in chunk.invalid() {
            let _ = write!(out, "\\x{b:02x}");
        }
    }
    out
}

/// Envolve `bytes` entre FSI (U+2068) e PDI (U+2069), como um `<bdi>`, e escapa o valor: letras
/// R/AL reordenariam a frase sem o isolado, e um controle bidi do próprio valor sai escapado
/// (`\u{202e}`) e não fecha o isolado.
#[must_use]
pub fn isolated(bytes: &[u8]) -> String {
    format!("\u{2068}{}\u{2069}", String::from_utf8_lossy(bytes))
}

#[cfg(test)]
mod tests {
    use super::{escape, isolated};

    fn esc(s: &str) -> String {
        escape(s.as_bytes())
    }

    /// Desfaz o escape: `\\`, `\u{hex}` e `\xNN`. Se `escape` não for injetivo, a volta falha.
    fn unescape(text: &str) -> Vec<u8> {
        let b = text.as_bytes();
        let mut out = Vec::new();
        let mut i = 0;
        while i < b.len() {
            if b[i] != b'\\' {
                out.push(b[i]);
                i += 1;
            } else if b.get(i + 1) == Some(&b'\\') {
                out.push(b'\\');
                i += 2;
            } else if b.get(i + 1) == Some(&b'x') {
                let hex = std::str::from_utf8(&b[i + 2..i + 4]).expect("hex ascii");
                out.push(u8::from_str_radix(hex, 16).expect("\\xNN válido"));
                i += 4;
            } else if b.get(i + 1) == Some(&b'u') && b.get(i + 2) == Some(&b'{') {
                let end = i + b[i..].iter().position(|&c| c == b'}').expect("fecha }");
                let hex = std::str::from_utf8(&b[i + 3..end]).expect("hex ascii");
                let c = char::from_u32(u32::from_str_radix(hex, 16).expect("hex válido"))
                    .expect("escalar válido");
                let mut buf = [0u8; 4];
                out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
                i = end + 1;
            } else {
                panic!("escape desconhecido em {text:?}, posição {i}");
            }
        }
        out
    }

    /// Entradas e saídas esperadas, lidas da ADR 0006 ("Nomes hostis" e "Escape da saída").
    fn cases(table: &[(&str, &str)]) -> Vec<String> {
        table
            .iter()
            .filter(|(input, want)| esc(input) != *want)
            .map(|(input, want)| format!("{input:?} -> {:?}, esperado {want:?}", esc(input)))
            .collect()
    }

    #[test]
    fn isolated_wraps_the_escaped_value_between_fsi_and_pdi() {
        let hostile = "/x/\u{2068}שלום\u{202e}\u{2066}\u{2069}/a";
        let got = isolated(hostile.as_bytes());
        assert_eq!(
            got,
            "\u{2068}/x/\\u{2068}שלום\\u{202e}\\u{2066}\\u{2069}/a\u{2069}"
        );
        assert_eq!(isolated(b"README.md"), "\u{2068}README.md\u{2069}");
        assert_eq!(got.matches('\u{2068}').count(), 1);
        assert_eq!(got.matches('\u{2069}').count(), 1);
        assert!(!got.contains('\u{202e}'), "controle bidi cru: {got:?}");
    }

    #[test]
    fn plain_names_pass_unchanged() {
        let wrong = cases(&[
            ("README.md", "README.md"),
            ("docs/guia de uso.md", "docs/guia de uso.md"),
            ("docs/a  b .md", "docs/a  b .md"),
            ("café-日本語-Ω.md", "café-日本語-Ω.md"),
            ("a+b=c~(1)[2]{3}#%&@!$^*.md", "a+b=c~(1)[2]{3}#%&@!$^*.md"),
            ("© ® ™ € ☃ ½", "© ® ™ € ☃ ½"),
        ]);
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn hostile_names_are_escaped_and_never_leave_a_raw_control() {
        let wrong = cases(&[
            ("\x1b[2J", "\\u{1b}[2J"),
            ("\x1b]8;;http://x\x07", "\\u{1b}]8;;http://x\\u{7}"),
            ("a\rb", "a\\u{d}b"),
            ("a\x08b", "a\\u{8}b"),
            ("\x7f", "\\u{7f}"),
            ("\u{9b}", "\\u{9b}"),
            ("\u{85}", "\\u{85}"),
            ("\u{2028}", "\\u{2028}"),
            ("\u{2029}", "\\u{2029}"),
            ("\u{e0041}", "\\u{e0041}"),
            ("\u{202e}", "\\u{202e}"),
            ("a\nb", "a\\u{a}b"),
            ("a\tb", "a\\u{9}b"),
            ("a\0b", "a\\u{0}b"),
        ]);
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn invisible_letters_and_symbols_come_from_default_ignorable_not_memory() {
        // Lo ou So que parecem espaço: só a tabela de Default_Ignorable_Code_Point os pega.
        let wrong = cases(&[
            ("\u{3164}", "\\u{3164}"),
            ("\u{2800}", "\\u{2800}"),
            ("\u{115f}", "\\u{115f}"),
            ("\u{1160}", "\\u{1160}"),
            ("\u{ffa0}", "\\u{ffa0}"),
            ("\u{fffc}", "\\u{fffc}"),
        ]);
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn every_default_ignorable_range_is_escaped_at_both_ends_and_not_beyond() {
        // As faixas de Default_Ignorable_Code_Point 16.0.0 que a Sessão 5 registrou (17, unidas;
        // o registro diz "29 faixas", contadas no arquivo com as divisões dele) mais U+2800 e
        // U+FFFC, que a ADR 0006 cita à parte. `(primeiro, último)`.
        let ranges: [(u32, u32); 19] = [
            (0x00AD, 0x00AD),
            (0x034F, 0x034F),
            (0x061C, 0x061C),
            (0x115F, 0x1160),
            (0x17B4, 0x17B5),
            (0x180B, 0x180F),
            (0x200B, 0x200F),
            (0x202A, 0x202E),
            (0x2060, 0x206F),
            (0x3164, 0x3164),
            (0xFE00, 0xFE0F),
            (0xFEFF, 0xFEFF),
            (0xFFA0, 0xFFA0),
            (0xFFF0, 0xFFF8),
            (0x1BCA0, 0x1BCA3),
            (0x1D173, 0x1D17A),
            (0xE0000, 0xE0FFF),
            (0x2800, 0x2800),
            (0xFFFC, 0xFFFC),
        ];
        let mut wrong = Vec::new();
        for (lo, hi) in ranges {
            for cp in [lo, hi] {
                let c = char::from_u32(cp).expect("escalar");
                let got = escape(c.to_string().as_bytes());
                if !got.starts_with("\\u{") {
                    wrong.push(format!("U+{cp:04X} deveria escapar, saiu {got:?}"));
                }
            }
        }
        // Vizinhos fora das faixas que são letra, símbolo ou pontuação: passam como estão.
        for cp in [0x00AE_u32, 0x3165, 0xFFA1, 0x2801, 0xFFFD] {
            let c = char::from_u32(cp).expect("escalar");
            let got = escape(c.to_string().as_bytes());
            if got != c.to_string() {
                wrong.push(format!("U+{cp:04X} deveria passar, saiu {got:?}"));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn format_spacing_and_enclosing_marks_outside_default_ignorable_are_escaped() {
        // Cf fora de Default_Ignorable (U+0600 e U+06DD mudam a leitura do que vem depois), Mc e Me:
        // a lista de permitidos não pode ganhar `Format`, `SpacingMark` nem `EnclosingMark`.
        let wrong = cases(&[
            ("\u{600}", "\\u{600}"),
            ("\u{6dd}", "\\u{6dd}"),
            ("\u{70f}", "\\u{70f}"),
            ("\u{8e2}", "\\u{8e2}"),
            ("\u{110bd}", "\\u{110bd}"),
            ("\u{fff9}", "\\u{fff9}"),
            ("\u{fffb}", "\\u{fffb}"),
            ("\u{13430}", "\\u{13430}"),
            ("\u{903}", "\\u{903}"),
            ("\u{20dd}", "\\u{20dd}"),
        ]);
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn every_permitted_letter_number_punctuation_and_symbol_category_passes() {
        // Uma amostra de cada categoria permitida, e os vizinhos de baixo das faixas invisíveis
        // (alargar uma faixa para baixo escaparia um caractere visível).
        let wrong = cases(&[
            ("\u{ab}", "\u{ab}"),
            ("\u{bb}", "\u{bb}"),
            ("\u{1c5}", "\u{1c5}"),
            ("\u{2b0}", "\u{2b0}"),
            ("\u{2167}", "\u{2167}"),
            ("_", "_"),
            ("-", "-"),
            ("$", "$"),
            ("^", "^"),
            ("+", "+"),
            ("\u{3163}", "\u{3163}"),
            ("\u{ff9f}", "\u{ff9f}"),
            ("\u{27ff}", "\u{27ff}"),
            ("\u{115e}", "\u{115e}"),
        ]);
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn marks_separators_private_use_and_unassigned_are_escaped() {
        let wrong = cases(&[
            ("\u{a0}", "\\u{a0}"),
            ("\u{3000}", "\\u{3000}"),
            ("e\u{301}", "e\\u{301}"),
            ("\u{fe0f}", "\\u{fe0f}"),
            ("\u{e000}", "\\u{e000}"),
            ("\u{378}", "\\u{378}"),
            ("\u{200b}", "\\u{200b}"),
            ("\u{feff}", "\\u{feff}"),
        ]);
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn backslash_is_doubled_so_a_literal_escape_differs_from_the_real_character() {
        assert_eq!(esc("\\"), "\\\\");
        assert_eq!(esc("\\u{202e}"), "\\\\u{202e}");
        assert_ne!(esc("\\u{202e}"), esc("\u{202e}"));
        assert_ne!(esc("\\xff"), escape(b"\xff"));
    }

    #[test]
    fn bytes_that_are_not_utf8_come_out_as_lowercase_hex_not_replacement() {
        assert_eq!(escape(b"a\xffb"), "a\\xffb");
        assert_eq!(escape(b"\xc3"), "\\xc3");
        assert_eq!(escape(b"\xc0\x80"), "\\xc0\\x80");
        assert_eq!(escape(b"\xed\xa0\x80"), "\\xed\\xa0\\x80");
        assert_eq!(escape(b"caf\xc3\xa9\xff"), "café\\xff");
        assert_ne!(escape(b"\xff"), escape(b"\xfe"));
    }

    #[test]
    fn empty_input_is_empty_output() {
        assert_eq!(escape(b""), "");
    }

    #[test]
    fn escape_is_injective_for_every_scalar_value_and_for_invalid_bytes() {
        let mut wrong = Vec::new();
        for cp in 0..=0x10_FFFF_u32 {
            let Some(c) = char::from_u32(cp) else {
                continue;
            };
            // Cada escalar sozinho e entre duas barras, onde a ambiguidade apareceria.
            for input in [c.to_string(), format!("\\{c}\\")] {
                let back = unescape(&escape(input.as_bytes()));
                if back != input.as_bytes() {
                    wrong.push(format!("U+{cp:04X} em {input:?} não volta"));
                }
            }
        }
        for byte in 0..=255_u8 {
            for input in [vec![byte], vec![b'a', byte, b'\\']] {
                if unescape(&escape(&input)) != input {
                    wrong.push(format!("bytes {input:?} não voltam"));
                }
            }
        }
        assert!(wrong.is_empty(), "{:#?}", &wrong[..wrong.len().min(20)]);
    }

    #[test]
    fn output_never_holds_a_control_or_a_non_ascii_space() {
        let mut wrong = Vec::new();
        for cp in 0..=0x10_FFFF_u32 {
            let Some(c) = char::from_u32(cp) else {
                continue;
            };
            let out = escape(c.to_string().as_bytes());
            // `out.is_empty()`: a premissa de que algo foi escrito (um esqueleto vazio passaria).
            if out.is_empty()
                || out
                    .chars()
                    .any(|o| o.is_control() || (o.is_whitespace() && o != ' '))
            {
                wrong.push(format!("U+{cp:04X} -> {out:?}"));
            }
        }
        assert!(wrong.is_empty(), "{:#?}", &wrong[..wrong.len().min(20)]);
    }
}
