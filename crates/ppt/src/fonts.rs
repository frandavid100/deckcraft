//! The typefaces a presentation carries ([MS-PPT] §2.9.8 to §2.9.10). Each face is an Embedded
//! OpenType file, which is also what a `.pptx` holds, so its bytes are kept as they are.

use std::fmt::Write;

use deckcraft_model::{EmbeddedFont, Presentation};

use crate::doc::rt;
use crate::record::Rec;

/// Most bytes of one face, and of all of them together.
const MAX_FACE: usize = 32 << 20;
const MAX_FACES: usize = 256 << 20;
/// Most typefaces kept, as in a `.pptx`.
const MAX_FONTS: usize = 64;

/// Adds the typefaces of the document to the presentation.
pub fn add(p: &mut Presentation, document: &Rec) {
    let Some(list) = document.child(rt::ENVIRONMENT).and_then(|e| e.child(rt::FONT_COLLECTION)) else { return };
    let mut room = MAX_FACES;
    let mut font = EmbeddedFont::default();
    // The faces of a typeface come after its name.
    for r in list.children() {
        match r.kind {
            rt::FONT_ENTITY => {
                keep(p, std::mem::take(&mut font));
                let name: Vec<u16> = (0..32).filter_map(|i| r.u16(i * 2)).take_while(|&u| u != 0).collect();
                font.typeface = String::from_utf16_lossy(&name);
                font.charset = r.u8(64);
                font.pitch_family = r.u8(67);
            }
            rt::FONT_DATA if is_eot(r.data) && r.data.len() <= MAX_FACE => {
                let face = match r.instance {
                    0 => &mut font.regular,
                    1 => &mut font.bold,
                    2 => &mut font.italic,
                    3 => &mut font.bold_italic,
                    _ => continue,
                };
                let Some(left) = room.checked_sub(r.data.len()) else { continue };
                let name = format!("font{}.fntdata", p.media.len().saturating_add(1));
                *face = p.add_media(&name, "application/x-fontdata", r.data.to_vec());
                room = left;
                if font.panose.is_none() {
                    font.panose = r.data.get(16..26).map(|panose| {
                        panose.iter().fold(String::new(), |mut hex, b| {
                            let _ = write!(hex, "{b:02X}");
                            hex
                        })
                    });
                }
            }
            _ => {}
        }
    }
    keep(p, font);
}

fn keep(p: &mut Presentation, font: EmbeddedFont) {
    if !font.typeface.trim().is_empty() && font.faces().iter().any(Option::is_some) && p.embedded_fonts.len() < MAX_FONTS {
        p.embedded_fonts.push(font);
    }
}

/// An Embedded OpenType file: its magic number, and its size first.
fn is_eot(data: &[u8]) -> bool {
    data.get(34..36) == Some(b"LP") && data.get(..4).is_some_and(|size| size == (data.len() as u32).to_le_bytes())
}
