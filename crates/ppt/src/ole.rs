//! Objects of other programs (a sheet, an equation, a chart) kept in the presentation: the object
//! itself goes along with the picture the slide shows of it.

use deckcraft_model::style::{ColorBase, Compound, Dash, PictureFill};
use deckcraft_model::{Fill, Line, Xfrm};

use crate::cfb::u32_at;
use crate::doc::{cstring, rt};
use crate::record::Rec;

/// Most bytes of all the objects of a file together, once expanded.
pub const MAX_OBJECTS: usize = 256 << 20;

const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
pub const CONTENT_TYPE: &str = "application/vnd.openxmlformats-officedocument.oleObject";

/// An embedded object (`ExOleEmbedContainer`).
#[derive(Clone, Debug)]
pub struct Object<'a> {
    pub id: u32,
    /// The object that holds its storage, as the edits' directories name it.
    pub persist: u32,
    /// The program it is of, as `Excel.Sheet.8`.
    pub program: String,
    pub icon: bool,
    /// Its storage (`ExOleObjStg`), once found.
    pub storage: Option<Rec<'a>>,
}

/// The embedded objects the document lists. Linked ones, and the controls of a form, are not
/// among them.
pub fn objects<'a>(document: &Rec<'a>) -> Vec<Object<'a>> {
    let Some(list) = document.child(rt::EX_OBJ_LIST) else { return vec![] };
    let object = |r: Rec<'a>| {
        let atom = r.child(rt::EX_OLE_OBJ_ATOM)?;
        let program = r.children_of(rt::CSTRING).find(|c| c.instance == 2).map(|c| cstring(c.data)).unwrap_or_default();
        let plain = program.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
        // DVASPECT_ICON.
        let icon = atom.u32(0) == Some(4);
        Some(Object { id: atom.u32(8)?, persist: atom.u32(16)?, program: if plain { program } else { String::new() }, icon, storage: None })
    };
    list.children_of(rt::EX_OLE_EMBED).filter_map(object).collect()
}

/// The bytes of a storage, if they are a compound file of at most `room` bytes.
pub fn storage(r: &Rec, room: usize) -> Option<Vec<u8>> {
    let bytes = if r.instance == 1 {
        // Its size once expanded, then a zlib stream, in some files without its closing checksum.
        let size = u32_at(r.data, 0)? as usize;
        if size > room {
            return None;
        }
        let out = miniz_oxide::inflate::decompress_to_vec_with_limit(r.data.get(6..)?, size).unwrap_or_else(|e| e.output);
        (out.len() == size).then_some(out)?
    } else {
        (r.data.len() <= room).then(|| r.data.to_vec())?
    };
    crate::cfb::sniff(&bytes).then_some(bytes)
}

/// The relationships of [`frame`]: the object and its picture.
pub const OBJECT: &str = "rId1";
pub const PICTURE: &str = "rId2";

pub fn relationship(kind: &str) -> String {
    format!("{RELATIONSHIPS}/{kind}")
}

/// The `p:graphicFrame` of an object in a `.pptx`, or `None` if its picture (there may be none) has something that an
/// object's can't have here: then it stays a picture, which looks as it should.
pub fn frame(object: &Object, at: &Xfrm, picture: Option<&PictureFill>, fill: Option<&Fill>, line: Option<&Line>) -> Option<String> {
    let plain = |p: &PictureFill| *p == PictureFill { media: p.media, ..Default::default() };
    if !picture.is_none_or(plain) || at.rot != 0.0 || at.flip_h || at.flip_v {
        return None;
    }
    let (behind, around) = (solid(fill)?, outline(line)?);
    if picture.is_none() && (behind != NO_FILL || !around.contains(NO_FILL)) {
        return None;
    }
    let emu = |v: f64| (v * 12700.0).round().clamp(-2.0e9, 2.0e9) as i64;
    let (x, y, w, h) = (emu(at.x), emu(at.y), emu(at.w.max(0.0)), emu(at.h.max(0.0)));
    let program = if object.program.is_empty() { String::new() } else { format!(r#" progId="{}""#, object.program) };
    let icon = if object.icon { r#" showAsIcon="1""# } else { "" };
    let name = &object.program;
    let place = format!(r#"<a:off x="{x}" y="{y}"/><a:ext cx="{w}" cy="{h}"/>"#);
    let picture = picture.map(|_| {
        format!(
        r#"<p:pic><p:nvPicPr><p:cNvPr id="0" name=""/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="{PICTURE}"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm>{place}</a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>{behind}{around}</p:spPr></p:pic>"#
        )
    });
    // `spid` has the object saved with the stand-in that PowerPoint needs for a missing picture.
    let (missing, picture) = if let Some(p) = picture { ("", p) } else { (r#" spid="""#, String::new()) };
    let ole = format!(r#"<p:oleObj name="{name}"{missing}{icon} r:id="{OBJECT}" imgW="{w}" imgH="{h}"{program}><p:embed/>{picture}</p:oleObj>"#);
    let main = "http://schemas.openxmlformats.org/presentationml/2006";
    Some(format!(
        r#"<p:graphicFrame xmlns:p="{main}/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="{RELATIONSHIPS}"><p:nvGraphicFramePr><p:cNvPr id="0" name=""/><p:cNvGraphicFramePr><a:graphicFrameLocks noChangeAspect="1"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr><p:xfrm>{place}</p:xfrm><a:graphic><a:graphicData uri="{main}/ole">{ole}</a:graphicData></a:graphic></p:graphicFrame>"#
    ))
}

const NO_FILL: &str = "<a:noFill/>";

/// A fill of one colour, or none; `None` for any other.
fn solid(fill: Option<&Fill>) -> Option<String> {
    match fill {
        None | Some(Fill::None) => Some(NO_FILL.into()),
        Some(Fill::Solid { color }) => match color.base {
            ColorBase::Rgb { rgb } if color.mods.is_empty() && rgb.a == 255 => {
                Some(format!(r#"<a:solidFill><a:srgbClr val="{:02X}{:02X}{:02X}"/></a:solidFill>"#, rgb.r, rgb.g, rgb.b))
            }
            _ => None,
        },
        Some(_) => None,
    }
}

fn outline(line: Option<&Line>) -> Option<String> {
    let fill = solid(line.and_then(|l| l.fill.as_ref()))?;
    let width = line.and_then(|l| l.width).unwrap_or(0.75);
    let compound = match line.and_then(|l| l.compound) {
        None | Some(Compound::Single) => String::new(),
        Some(c) => format!(r#" cmpd="{}""#, c.xml()),
    };
    let dash = match line.and_then(|l| l.dash.as_ref()) {
        Some(Dash::Preset { name }) if name != "solid" => format!(r#"<a:prstDash val="{name}"/>"#),
        _ => String::new(),
    };
    Some(format!(r#"<a:ln w="{}"{compound}>{fill}{dash}</a:ln>"#, (width * 12700.0).round().clamp(0.0, 20_116_800.0) as i64))
}
