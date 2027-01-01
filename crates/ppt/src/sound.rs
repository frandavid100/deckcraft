//! The sounds and the clips of a presentation ([MS-PPT] §2.4.16, §2.10). The short sounds are in
//! the file; a video, and a long sound, is a file elsewhere that it names.

use deckcraft_model::MediaId;

use crate::doc::{cstring, rt};
use crate::record::Rec;

/// Most bytes of all the sounds of a file together.
pub const MAX_SOUNDS: usize = 256 << 20;

/// A sound the file holds (`SoundContainer`).
pub struct Sound<'a> {
    pub id: u32,
    pub name: String,
    pub data: &'a [u8],
}

/// The sounds of the document that are WAV files.
pub fn sounds<'a>(document: &Rec<'a>) -> Vec<Sound<'a>> {
    let Some(list) = document.child(rt::SOUNDS) else { return vec![] };
    let sound = |r: Rec<'a>| {
        let string = |instance| r.children_of(rt::CSTRING).find(|c| c.instance == instance).map(|c| cstring(c.data)).unwrap_or_default();
        let data = r.child(rt::SOUND_DATA)?.data;
        let wave = data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WAVE");
        let name = Some(string(0)).filter(|n| !n.is_empty()).unwrap_or_else(|| "sound.wav".into());
        wave.then_some(Sound { id: string(2).parse().ok()?, name, data })
    };
    list.children_of(rt::SOUND).filter_map(sound).collect()
}

/// A sound of the file once it is among the presentation's media, with its name.
pub type Added = (MediaId, String);

/// A video or a sound that a shape plays.
#[derive(Clone, Debug)]
pub struct Clip {
    pub id: u32,
    pub video: bool,
    pub from: From,
    pub repeats: bool,
    pub rewinds: bool,
}

#[derive(Clone, Debug)]
pub enum From {
    /// A sound of the file, by its id.
    Sound(u32),
    /// A file elsewhere.
    File(String),
}

/// The clips the document lists. A track of a CD is not among them: a `.pptx` has no such file.
pub fn clips(document: &Rec) -> Vec<Clip> {
    let Some(list) = document.child(rt::EX_OBJ_LIST) else { return vec![] };
    let clip = |r: Rec| {
        let video = matches!(r.kind, rt::EX_VIDEO | rt::EX_AVI_MOVIE | rt::EX_MCI_MOVIE);
        // A movie has the video inside.
        let r = if video { r.child(rt::EX_VIDEO).unwrap_or(r) } else { r };
        let from = match r.kind {
            rt::EX_WAV_EMBEDDED => From::Sound(r.child(rt::EX_WAV_EMBEDDED_ATOM)?.u32(0)?),
            rt::EX_VIDEO | rt::EX_AVI_MOVIE | rt::EX_MCI_MOVIE | rt::EX_MIDI | rt::EX_WAV_LINK => {
                From::File(address(&cstring(r.child(rt::CSTRING)?.data))?)
            }
            _ => return None,
        };
        let atom = r.child(rt::EX_MEDIA_ATOM)?;
        let flags = atom.u16(4)?;
        Some(Clip { id: atom.u32(0)?, video, from, repeats: flags & 1 != 0, rewinds: flags & 2 != 0 })
    };
    list.children().filter_map(clip).collect()
}

/// The path of a file as a `.pptx` names it, which is as a URL.
fn address(path: &str) -> Option<String> {
    let path = path.trim();
    let whole = path.starts_with("\\\\") || path.as_bytes().get(1) == Some(&b':');
    // One that is a URL already has its odd characters written out.
    let escaped = if path.contains("://") { path.to_string() } else { path.replace('%', "%25").replace('#', "%23") };
    let escaped = escaped.replace(' ', "%20");
    (!path.is_empty()).then(|| if whole { format!("file:///{escaped}") } else { escaped })
}
