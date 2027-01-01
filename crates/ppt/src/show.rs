//! How a slide comes in and goes, and the named selections of slides ([MS-PPT] §2.4.17, §2.6.6).

use std::collections::HashMap;

use deckcraft_color::Rgba;
use deckcraft_model::anim::TRANSITIONS;
use deckcraft_model::{CustomShow, ShowSettings, SlideId, Transition};

use crate::doc::{cstring, rt};
use crate::record::Rec;
use crate::sound::Added;

/// A slide's transition and its automatic timing (`SlideShowSlideInfoAtom`), if it has either.
pub fn transition(slide: &Rec, sounds: &HashMap<u32, Added>) -> Option<Transition> {
    let info = slide.child(rt::SLIDE_SHOW_SLIDE_INFO)?;
    let flags = info.u16(10)?;
    // fManualAdvance and fAutoAdvance.
    let on_click = flags & 0x1 != 0;
    let after = (flags & 0x400 != 0).then(|| info.u32(0)).flatten().filter(|&ms| ms <= MAX_TIME);
    let (kind, option) = effect(info.u8(9)?, info.u8(8)?);
    // fSound, fLoopSound and fStopSound.
    let sound = (flags & 0x10 != 0).then(|| info.u32(4)).flatten().and_then(|id| sounds.get(&id)).map(|s| s.0);
    let stop_sound = flags & 0x100 != 0;
    if kind == "none" && on_click && after.is_none() && sound.is_none() && !stop_sound {
        return None;
    }
    let usual = TRANSITIONS.iter().find(|t| t.0 == kind).map_or(1000, |t| t.3);
    // The three speeds last what they do in a .pptx.
    let duration_ms = match info.u8(12) {
        Some(0) => usual.max(1000),
        Some(1) => 750,
        _ => 500,
    };
    Some(Transition {
        kind: kind.into(),
        option: option.into(),
        duration_ms,
        advance_on_click: on_click,
        advance_after_ms: after,
        sound,
        sound_loop: sound.is_some() && flags & 0x40 != 0,
        stop_sound,
        ..Default::default()
    })
}

/// Longest wait for the next slide: a day, as a .pptx is read.
const MAX_TIME: u32 = 86_400_000;

/// The transition and its option for an `effectType` and `effectDirection`.
fn effect(kind: u8, direction: u8) -> (&'static str, &'static str) {
    // Sides, then corners, by where things move.
    let to = ["l", "u", "r", "d", "lu", "ru", "ld", "rd"].get(usize::from(direction)).copied().unwrap_or("l");
    let of_two = |first, second| if direction == 1 { second } else { first };
    match kind {
        0 if direction == 1 => ("cut", "throughBlack"),
        1 => ("random", ""),
        2 => ("blinds", of_two("vert", "horz")),
        3 => ("checker", of_two("horz", "vert")),
        4 => ("cover", to),
        5 => ("dissolve", ""),
        6 => ("fade", "throughBlack"),
        7 => ("uncover", to),
        8 => ("randomBar", of_two("horz", "vert")),
        9 | 10 => ("wipe", to),
        11 => ("shape", of_two("out", "in")),
        13 => ("split", ["horzOut", "horzIn", "vertOut", "vertIn"].get(usize::from(direction)).copied().unwrap_or("horzOut")),
        17 => ("shape", "diamond"),
        18 => ("shape", "plus"),
        19 => ("clock", "wedge"),
        20 => ("push", if direction < 4 { to } else { "l" }),
        21 => ("comb", of_two("horz", "vert")),
        22 => ("zoom", "rotate"),
        23 => ("fade", "smoothly"),
        26 => ("clock", "clockwise"),
        27 => ("shape", "circle"),
        _ => ("none", ""),
    }
}

/// How the presentation is shown (`SlideShowDocInfoAtom`).
pub fn settings(document: &Rec) -> Option<ShowSettings> {
    let info = document.child(rt::SLIDE_SHOW_DOC_INFO)?;
    let flags = info.u16(76)?;
    let on = |bit: u16| flags & (1 << bit) != 0;
    let named = || Some(cstring(info.data.get(12..76)?)).filter(|name| !name.is_empty());
    let range = || info.u16(8).zip(info.u16(10)).filter(|&(from, to)| from > 0 && to >= from).map(|(from, to)| (from.into(), to.into()));
    let mut out = ShowSettings {
        use_timings: on(0),
        without_animation: on(1),
        range: on(2).then(range).flatten(),
        custom_show: (on(3) && !on(2)).then(named).flatten(),
        without_narration: on(6),
        loop_until_esc: on(7),
        ..Default::default()
    };
    if on(4) || on(5) {
        out.show_type = if on(5) { "kiosk" } else { "browsed" }.into();
    }
    // A `ColorIndexStruct` with a colour of its own, not one of the scheme's.
    if info.u8(3) == Some(0xFE)
        && let (Some(r), Some(g), Some(b)) = (info.u8(0), info.u8(1), info.u8(2))
    {
        out.pen_color = Rgba::rgb(r, g, b);
    }
    Some(out)
}

/// The named selections of slides (`NamedShowsContainer`). Slides that are not in the file are left
/// out, and so is a selection with none.
pub fn custom_shows(document: &Rec, slides: &HashMap<u32, SlideId>) -> Vec<CustomShow> {
    let Some(list) = document.child(rt::NAMED_SHOWS) else { return vec![] };
    let show = |r: Rec| {
        let name = cstring(r.child(rt::CSTRING)?.data);
        let ids = r.child(rt::NAMED_SHOW_SLIDES)?;
        let slides: Vec<SlideId> = (0..ids.data.len() / 4).filter_map(|i| slides.get(&ids.u32(i * 4)?).copied()).collect();
        (!slides.is_empty()).then_some(CustomShow { name, slides })
    };
    list.children_of(rt::NAMED_SHOW).filter_map(show).collect()
}
