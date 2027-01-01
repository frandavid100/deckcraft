//! The fonts a presentation's text is drawn with: the machine's, and the ones it carries.

use deckcraft_model::Presentation;

use super::{Arc, FontDb, FontFace};

/// The face of `family` closest to the style, when this machine or the presentation has the family.
/// The machine's comes first. A font that the presentation carries is for its own text alone.
pub fn known_face(p: &Presentation, family: &str, style: &str) -> Option<Arc<FontFace>> {
    let db = FontDb::global();
    if db.has_family(family) {
        return Some(db.face(family, style));
    }
    let font = p.embedded_fonts.iter().find(|f| f.typeface.trim().eq_ignore_ascii_case(family.trim()))?;
    let faces = font.read.get(|| font.faces().map(|id| FontFace::embedded(&p.media(id?)?.data)))?;
    // In `EmbeddedFont::faces`'s order; the slant matters more than the weight.
    let order = match (style.contains("Bold"), style.contains("Italic")) {
        (false, false) => [0, 1, 2, 3],
        (true, false) => [1, 0, 3, 2],
        (false, true) => [2, 3, 0, 1],
        (true, true) => [3, 2, 1, 0],
    };
    order.into_iter().find_map(|i| faces.get(i)?.clone())
}

/// The face text in `family` is drawn with: a stand-in when neither has it.
pub(crate) fn face(p: &Presentation, family: &str, style: &str) -> Arc<FontFace> {
    known_face(p, family, style).unwrap_or_else(|| FontDb::global().document_face(family, style))
}
