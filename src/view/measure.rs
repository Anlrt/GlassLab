use crate::{layout::MeasureText, optics::Vec2};
use ab_glyph::{Font, FontArc, PxScale, PxScaleFont, ScaleFont};
use std::{borrow::Cow, io};

/// CPU measurements for single-line [`super::Canvas::text`] labels.
/// Clones share parsed font data. No atlas, window or GPU is needed.
#[derive(Clone, Debug)]
pub struct TextMetrics {
    faces: [FontArc; 2],
}

fn parse_font(bytes: Vec<u8>, weight: &str) -> io::Result<FontArc> {
    match FontArc::try_from_vec(bytes) {
        Ok(font) if font.height_unscaled() > 0. => Ok(font),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Invalid {weight} font"),
        )),
    }
}

impl TextMetrics {
    /// Load the same system faces as [`super::Studio::new`] on Windows.
    pub fn segoe_ui() -> io::Result<Self> {
        let [regular, semibold] = super::segoe_ui()?;
        Self::with_fonts(regular, semibold)
    }

    /// Parse two host-supplied font files without looking up system fonts.
    pub fn with_fonts(regular: Vec<u8>, semibold: Vec<u8>) -> io::Result<Self> {
        Ok(Self {
            faces: [
                parse_font(regular, "regular")?,
                parse_font(semibold, "semibold")?,
            ],
        })
    }

    // Keep pixel rounding, atlas size limits and point conversion identical
    // for the CPU layout pass and the glyphs rasterised by the brush.
    pub(super) fn scaled(&self, size: f32, bold: bool, scale: f32) -> (u32, PxScaleFont<&FontArc>) {
        let px = (size * scale).round().clamp(7., 180.) as u32;
        let font = &self.faces[bold as usize];
        let f = font.as_scaled(
            font.pt_to_px_scale(px as f32 * 0.75)
                .unwrap_or(PxScale::from(px as f32)),
        );
        (px, f)
    }

    /// Advance width and line height in logical points at the drawing's
    /// pixels per point. Includes spaces and excludes animated distortion.
    /// Empty labels and invalid sizes or scales return zero.
    pub fn measure_text(&self, text: &str, size: f32, bold: bool, scale: f32) -> Vec2 {
        if text.is_empty() || !valid(size, scale) {
            return Vec2::ZERO;
        }
        let (_, f) = self.scaled(size, bold, scale);
        let width = text.chars().map(|ch| f.h_advance(f.glyph_id(ch))).sum();
        Vec2::new(width, f.height()) / scale
    }

    /// Fit a single line by advance width in logical points. Returns the
    /// borrowed label when it fits, or an empty string if even “…” is too
    /// wide. Truncation uses UTF-8 character boundaries.
    pub fn ellipsize<'a>(
        &self,
        text: &'a str,
        size: f32,
        bold: bool,
        scale: f32,
        max_width: f32,
    ) -> Cow<'a, str> {
        if text.is_empty() || !valid(size, scale) || max_width.is_nan() || max_width <= 0. {
            return Cow::Borrowed("");
        }
        let (_, f) = self.scaled(size, bold, scale);
        let dots = f.h_advance(f.glyph_id('…'));
        let mut width = 0.;
        let mut end = 0;
        for (i, ch) in text.char_indices() {
            if (width + dots) / scale <= max_width {
                end = i;
            }
            width += f.h_advance(f.glyph_id(ch));
            if width / scale > max_width {
                if dots / scale > max_width {
                    return Cow::Borrowed("");
                }
                return Cow::Owned(format!("{}…", &text[..end]));
            }
        }
        Cow::Borrowed(text)
    }
}

fn valid(size: f32, scale: f32) -> bool {
    size.is_finite() && size > 0. && scale.is_finite() && scale >= 0.001
}

impl MeasureText for TextMetrics {
    fn measure_text(&self, text: &str, size: f32, bold: bool, scale: f32) -> Vec2 {
        self.measure_text(text, size, bold, scale)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_fonts_report_the_weight_without_a_device() {
        for (data, weight) in [
            (Vec::new(), "regular"),
            (b"not a font".to_vec(), "semibold"),
        ] {
            let err = parse_font(data, weight).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidData);
            assert!(err.to_string().contains(weight));
        }
    }

    #[cfg(windows)]
    #[test]
    fn device_names_stay_within_the_tile_after_dpi_changes() {
        let fonts = TextMetrics::segoe_ui().unwrap();
        for scale in [1., 1.25, 1.5, 2.] {
            for name in [
                "Гостиная — беспроводная гарнитура",
                "DualSense Wireless Controller",
            ] {
                let fit = fonts.ellipsize(name, 15., false, scale, 80.);
                assert!(fit.ends_with('…'));
                assert!(fonts.measure_text(&fit, 15., false, scale).x <= 80.);
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn labels_use_ink_rounding_and_fit_utf8_without_allocating_when_unchanged() {
        let metrics = TextMetrics::segoe_ui().unwrap();
        for (text, prefix, bold) in [("Громкость", "Гро", true), ("Volume", "Vol", false)]
        {
            let measure = |s| MeasureText::measure_text(&metrics, s, 17., bold, 1.25);
            let fit = |w| metrics.ellipsize(text, 17., bold, 1.25, w);
            let size = measure(text);
            assert_eq!(size, metrics.measure_text(text, 21., bold, 1.) / 1.25);
            assert!(size.y > 0.);
            assert!(matches!(fit(size.x), Cow::Borrowed(s) if s == text));
            let expected = format!("{prefix}…");
            let limit = measure(&expected).x;
            assert_eq!(fit(limit), expected);
            assert_eq!(fit(measure("…").x - 0.01), "");
        }
    }
}
