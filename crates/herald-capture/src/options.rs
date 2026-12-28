//! O que se pede do print (o tamanho da tela e se vai a página inteira) e o recorte que um print de
//! página inteira usa.

pub const MIN_WIDTH: u32 = 200;
pub const MAX_WIDTH: u32 = 3840;
pub const MIN_HEIGHT: u32 = 200;
pub const MAX_HEIGHT: u32 = 2160;
/// Teto da altura de um print de página inteira: quem decide o tamanho é a página.
pub const MAX_PAGE_HEIGHT: u32 = 16384;

/// Só existe dentro dos limites.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureOptions {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) full_page: bool,
}

impl Default for CaptureOptions {
    fn default() -> Self {
        Self {
            width: 1280,
            height: 800,
            full_page: false,
        }
    }
}

impl CaptureOptions {
    /// `None` fora dos limites.
    #[must_use]
    pub fn new(width: u32, height: u32) -> Option<Self> {
        let inside =
            (MIN_WIDTH..=MAX_WIDTH).contains(&width) && (MIN_HEIGHT..=MAX_HEIGHT).contains(&height);
        inside.then_some(Self {
            width,
            height,
            full_page: false,
        })
    }

    #[must_use]
    pub fn full_page(self) -> Self {
        Self {
            full_page: true,
            ..self
        }
    }
}

/// A altura do recorte de página inteira e se o conteúdo passou do teto.
pub(crate) fn page_height(content: f64, viewport: u32) -> (u32, bool) {
    // `max` e `min` ignoram um NaN.
    let height = content.floor().max(f64::from(viewport));
    let cap = f64::from(MAX_PAGE_HEIGHT);
    (height.min(cap) as u32, height > cap)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_viewport_exists_only_inside_the_limits() {
        for (width, height) in [(200, 200), (3840, 2160), (390, 844)] {
            let options = CaptureOptions::new(width, height).expect("inside");
            assert_eq!((options.width, options.height), (width, height));
            assert!(!options.full_page);
            let whole = options.full_page();
            assert_eq!(
                (whole.width, whole.height, whole.full_page),
                (width, height, true)
            );
        }
        for (width, height) in [
            (0, 0),
            (199, 200),
            (200, 199),
            (3841, 800),
            (800, 2161),
            (u32::MAX, u32::MAX),
        ] {
            assert_eq!(CaptureOptions::new(width, height), None, "{width}x{height}");
        }
    }

    #[test]
    fn the_page_height_is_rounded_up_and_capped() {
        for (content, viewport, expected) in [
            (3000.0, 800, (3000, false)),
            (3000.5, 800, (3001, false)),
            (10.0, 800, (800, false)),
            (16384.0, 800, (16384, false)),
            (16384.5, 800, (16384, true)),
            (16385.0, 800, (16384, true)),
            (1e12, 800, (16384, true)),
            (f64::NAN, 800, (800, false)),
        ] {
            assert_eq!(page_height(content, viewport), expected, "{content}");
        }
    }
}
