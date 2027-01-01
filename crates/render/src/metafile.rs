//! Windows Metafile and Enhanced Metafile pictures (`image/x-wmf`, `image/x-emf`), and the PICT of
//! the old Macintosh (`image/pict`): parsed by
//! `craft-metafile` and drawn as vectors into a bitmap of the size the slide needs, so they go
//! through the same crop, tile and recolour path as any other picture.
//!
//! Text items name the font the file asks for; they are drawn with the face slide text would use
//! for that family (`FontDb::document_face`, so a missing font falls back the same way), symbol
//! fonts mapped as bullets map them, and the file's own advances (the dx array) placing each
//! character.

use std::collections::HashMap;
use std::sync::Arc;

use deckcraft_model::Presentation;

use craft_metafile::{Cap, HAlign, Item, Join, LineStyle, PlacedClip, PlacedItem, Text, Tile, VAlign};
use deckcraft_fonts::{FontDb, FontFace};
use kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape as _};
use skrifa::MetadataProvider as _;
use vello_cpu::{Pixmap, RenderContext, Resources, peniko};

/// Longest side of a metafile drawn without a target size (export, thumbnails of the picture).
pub const DEFAULT_SIDE: u32 = 1024;
/// Largest side drawn.
const MAX_SIDE: u32 = 8192;
/// Pattern cells smaller than this (output pixels) are drawn as the tile's average colour: a
/// sub-pixel pattern would only alias.
const MIN_CELL_PX: f64 = 1.5;
/// Size of text whose font gives no height (LOGFONT height 0), in text units.
const DEFAULT_EM: f64 = 12.0;

/// Is `bytes` a WMF or EMF file, or a picture of the old Macintosh (PICT)?
pub fn is_metafile(bytes: &[u8]) -> bool {
    // A PICT has no signature, only a version that follows 512 bytes of anything, so a photo could
    // hold one by chance: a file that says it is a raster picture is believed first.
    craft_metafile::is_metafile(bytes) || (craft_metafile::is_pict(bytes) && image::guess_format(bytes).is_err())
}

/// Is it a sound EMF with empty bounds? PowerPoint saves one where there was no picture to save: it
/// is not damaged, there is just nothing in it.
fn draws_nothing(bytes: &[u8]) -> bool {
    let word = |at: usize| Some(i32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    // The header record, whose bounds (left, top, right, bottom) are inclusive, and its signature.
    let empty = |[l, t, r, b]: [Option<i32>; 4]| r < l && b < t && r.is_some() && b.is_some();
    word(0) == Some(1) && bytes.get(40..44) == Some(b" EMF") && empty([word(8), word(12), word(16), word(20)])
}

/// The characters of Mac OS Roman from 0x80 on.
const MAC_ROMAN: &str = "ÄÅÇÉÑÖÜáàâäãåçéèêëíìîïñóòôöõúùûü\
†°¢£§•¶ß®©™´¨≠ÆØ∞±≤≥¥µ∂∑∏π∫ªºΩæø\
¿¡¬√ƒ≈∆«»…\u{A0}ÀÃÕŒœ–—“”‘’÷◊ÿŸ⁄€‹›ﬁﬂ\
‡·‚„‰ÂÊÁËÈÍÎÏÌÓÔ\u{F8FF}ÒÚÛÙıˆ˜¯˘˙˚¸˝˛ˇ";

/// Give the Symbol text of a PICT its codes back (as U+F000 + code, which is how WMF and EMF have
/// them). The reader takes every text for Mac OS Roman, but the bytes of Symbol are its own codes: a
/// sum sign would come out as a fraktur R.
pub(crate) fn symbol_codes(item: &mut Item) {
    let Item::Text(t) = item else { return };
    if !t.font.family.eq_ignore_ascii_case("symbol") {
        return;
    }
    let code = |c: char| {
        if c == ' ' {
            None
        } else if c.is_ascii() {
            Some(u32::from(c))
        } else {
            MAC_ROMAN.chars().zip(0x80..).find(|(m, _)| *m == c).map(|(_, b)| b)
        }
    };
    t.text = t.text.chars().map(|c| code(c).and_then(|b| char::from_u32(0xF000 | b)).unwrap_or(c)).collect();
}

/// The Unicode character for a code of the fonts that formulas use besides their letters, where the
/// bullets of `deckcraft_text::symbol_char` have none: the pieces that tall brackets are built from
/// in Symbol, and the accents and dots of MT Extra.
fn formula_char(family: &str, c: char) -> Option<char> {
    let code = match u32::from(c) {
        c @ 0xF000..=0xF0FF => c & 0xFF,
        c => c,
    };
    if family.eq_ignore_ascii_case("mt extra") {
        return Some(match code {
            0x4B => '…',
            0x4C => '⋯',
            0x4D => '⋮',
            0x4F => '⋱',
            0x68 => 'ℏ',
            0x6C => 'ℓ',
            0x6D => '∓',
            0x72 => '→',
            _ => return None,
        });
    }
    if !family.eq_ignore_ascii_case("symbol") {
        return None;
    }
    Some(match code {
        0xBD => '⏐',
        0xBE => '⎯',
        0xE6 => '⎛',
        0xE7 => '⎜',
        0xE8 => '⎝',
        0xE9 => '⎡',
        0xEA => '⎢',
        0xEB => '⎣',
        0xEC => '⎧',
        0xED => '⎨',
        0xEE => '⎩',
        0xEF => '⎪',
        0xF3 => '⌠',
        0xF4 => '⎮',
        0xF5 => '⌡',
        0xF6 => '⎞',
        0xF7 => '⎟',
        0xF8 => '⎠',
        0xF9 => '⎤',
        0xFA => '⎥',
        0xFB => '⎦',
        0xFC => '⎫',
        0xFD => '⎬',
        0xFE => '⎭',
        _ => return None,
    })
}

/// Draw the metafile `bytes` into straight RGBA with its longer side `side` px (transparent where
/// it draws nothing). Its text is drawn with the fonts of the machine and the ones that `carrier`,
/// the presentation it is in, carries. `None` when it doesn't parse or has no size.
pub fn rasterize(bytes: &[u8], side: u32, carrier: Option<&Presentation>) -> Option<image::RgbaImage> {
    let Some(mut pic) = craft_metafile::parse(bytes).ok().filter(|pic| pic.has_size()) else {
        return draws_nothing(bytes).then(|| image::RgbaImage::new(1, 1));
    };
    if craft_metafile::sniff(bytes).is_none() {
        pic.items.iter_mut().for_each(symbol_codes);
    }
    let side = side.clamp(16, MAX_SIDE) as f64;
    let (pw, ph) = (pic.width as f64, pic.height as f64);
    let k = side / pw.max(ph);
    let w = (pw * k).round().clamp(1.0, MAX_SIDE as f64) as u16;
    let h = (ph * k).round().clamp(1.0, MAX_SIDE as f64) as u16;
    let pixmaps: Vec<Option<Arc<Pixmap>>> = pic.items.iter_mut().map(|it| it.take_pixels().and_then(|(w, h, px)| premul(w, h, &px))).collect();
    // Pattern tiles shared by several fills are converted once.
    let mut tiles: HashMap<*const Tile, (Option<Arc<Pixmap>>, peniko::Color)> = HashMap::new();
    let mut ctx = RenderContext::new_with(w, h, vello_cpu::RenderSettings { num_threads: 0, ..Default::default() });
    let r = Rect::new(0.0, 0.0, w as f64, h as f64);
    ctx.push_clip_layer(&r.to_path(0.1));
    for it in pic.place(r, [0.0; 4]) {
        match it {
            PlacedItem::Path { path, fill, stroke, line, even_odd, region, clips } => {
                // A pen reaches half its width, or more at its corners and square ends.
                let reach = stroke.map_or(0.0, |(_, sw)| sw.max(1.0) * f64::from(line.miter_limit).max(2.0));
                let area = path.bounding_box().inflate(reach, reach);
                clipped(&mut ctx, area.is_finite().then_some(area), region.as_deref(), &clips, |ctx| {
                    if let Some(f) = fill {
                        ctx.set_paint(rgba(f));
                        ctx.set_fill_rule(if even_odd { peniko::Fill::EvenOdd } else { peniko::Fill::NonZero });
                        ctx.fill_path(&path);
                    }
                    // The pen's caps, joins and dashes (GDI's default: round, solid); a cosmetic
                    // (zero-width) pen is one pixel.
                    if let Some((s, sw)) = stroke {
                        ctx.set_paint(rgba(s));
                        ctx.set_stroke(pen(sw.max(1.0), &line));
                        ctx.stroke_path(&path);
                    }
                })
            }
            PlacedItem::Bitmap { index, rect, transform, region, clips } => clipped(&mut ctx, None, region.as_deref(), &clips, |ctx| {
                let Some(Some(pm)) = pixmaps.get(index) else { return };
                let (bw, bh) = (pm.width().max(1) as f64, pm.height().max(1) as f64);
                ctx.set_paint(vello_cpu::Image {
                    image: vello_cpu::ImageSource::Pixmap(pm.clone()),
                    sampler: peniko::ImageSampler::default().with_quality(peniko::ImageQuality::Medium),
                });
                let c = transform.as_coeffs();
                if c[1] == 0.0 && c[2] == 0.0 {
                    ctx.set_paint_transform(Affine::translate((rect.x0, rect.y0)) * Affine::scale_non_uniform(rect.width() / bw, rect.height() / bh));
                    ctx.fill_rect(&rect);
                } else {
                    // A turned or skewed bitmap: `transform` maps the unit square onto its place.
                    ctx.set_paint_transform(transform * Affine::scale_non_uniform(1.0 / bw, 1.0 / bh));
                    ctx.fill_path(&(transform * Rect::new(0.0, 0.0, 1.0, 1.0).to_path(0.1)));
                }
                ctx.reset_paint_transform();
            }),
            PlacedItem::Pattern { index, path, even_odd, tile, region, clips } => clipped(&mut ctx, None, region.as_deref(), &clips, |ctx| {
                let Some(Item::Pattern { tile: t, .. }) = pic.items.get(index) else { return };
                let key = Arc::as_ptr(t);
                let (pm, avg) = tiles.entry(key).or_insert_with(|| (premul(t.width, t.height, &t.rgba), average(&t.rgba))).clone();
                ctx.set_fill_rule(if even_odd { peniko::Fill::EvenOdd } else { peniko::Fill::NonZero });
                let cell = tile.determinant().abs().sqrt();
                match pm {
                    Some(pm) if cell >= MIN_CELL_PX => {
                        ctx.set_paint(vello_cpu::Image {
                            image: vello_cpu::ImageSource::Pixmap(pm),
                            sampler: peniko::ImageSampler {
                                x_extend: peniko::Extend::Repeat,
                                y_extend: peniko::Extend::Repeat,
                                quality: peniko::ImageQuality::Low,
                                alpha: 1.0,
                            },
                        });
                        ctx.set_paint_transform(tile);
                        ctx.fill_path(&path);
                        ctx.reset_paint_transform();
                    }
                    _ => {
                        ctx.set_paint(avg);
                        ctx.fill_path(&path);
                    }
                }
            }),
            PlacedItem::Text { index, transform, clip, region, clips } => clipped(&mut ctx, None, region.as_deref(), &clips, |ctx| {
                let Some(Item::Text(t)) = pic.items.get(index) else { return };
                if let Some(c) = clip {
                    ctx.push_clip_layer(&c.to_path(0.1));
                }
                draw_text(ctx, t, transform, carrier);
                if clip.is_some() {
                    ctx.pop_layer();
                }
            }),
        }
    }
    ctx.set_fill_rule(peniko::Fill::NonZero);
    ctx.pop_layer();
    ctx.flush();
    let mut px = vec![0u8; w as usize * h as usize * 4];
    if let Some(pm) = vello_cpu::PixmapMut::new(w, h, &mut px) {
        ctx.render(pm, &mut Resources::new());
    }
    // Premultiplied to straight.
    for p in px.as_chunks_mut::<4>().0 {
        let a = p[3] as u32;
        if a != 0 && a != 255 {
            for c in p.iter_mut().take(3) {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    image::RgbaImage::from_raw(w as u32, h as u32, px)
}

/// Is `path` an upright rectangle that leaves at least a pixel around `area`?
fn surrounds(path: &BezPath, area: Rect) -> bool {
    let mut corners = [Point::ZERO; 5];
    let mut n = 0;
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) if n == 0 => corners[0] = p,
            PathEl::LineTo(p) if (1..5).contains(&n) => corners[n] = p,
            PathEl::ClosePath if n >= 4 => continue,
            _ => return false,
        }
        n += 1;
    }
    let [a, b, c, d, e] = corners;
    let upright = (a.y == b.y && b.x == c.x && c.y == d.y && d.x == a.x) || (a.x == b.x && b.y == c.y && c.x == d.x && d.y == a.y);
    let r = Rect::from_points(a, c);
    let area = area.inflate(1.0, 1.0);
    (n == 4 || (n == 5 && e == a)) && upright && r.x0 <= area.x0 && r.y0 <= area.y0 && r.x1 >= area.x1 && r.y1 >= area.y1
}

/// Draws `draw`, which paints within `area` if that is known, inside the device-context clip and
/// every clip path. No region is the default clip. Each clip costs a layer, and some drawings set the
/// same one for each of their thousands of lines: what falls outside is skipped, and a clip around
/// all of `area` changes nothing.
fn clipped(ctx: &mut RenderContext, area: Option<Rect>, region: Option<&BezPath>, clips: &[Arc<PlacedClip>], draw: impl FnOnce(&mut RenderContext)) {
    let misses = |path: &BezPath| area.is_some_and(|area| area.inflate(1.0, 1.0).intersect(path.bounding_box()).is_zero_area());
    if region.is_some_and(misses) || clips.iter().any(|c| misses(&c.path)) {
        return;
    }
    let cuts = |path: &BezPath| !area.is_some_and(|area| surrounds(path, area));
    let region = region.filter(|r| cuts(r));
    let clips: Vec<_> = clips.iter().filter(|c| cuts(&c.path)).collect();
    if let Some(region) = region {
        ctx.push_clip_layer(region);
    }
    for c in &clips {
        ctx.set_fill_rule(if c.even_odd { peniko::Fill::EvenOdd } else { peniko::Fill::NonZero });
        ctx.push_clip_layer(&c.path);
    }
    if !clips.is_empty() {
        ctx.set_fill_rule(peniko::Fill::NonZero);
    }
    draw(ctx);
    for _ in 0..clips.len() + usize::from(region.is_some()) {
        ctx.pop_layer();
    }
}

/// A GDI pen as a stroke `width` wide (target units): its caps, joins, miter limit and dashes.
fn pen(width: f64, line: &LineStyle) -> kurbo::Stroke {
    let cap = match line.cap {
        Cap::Round => kurbo::Cap::Round,
        Cap::Square => kurbo::Cap::Square,
        Cap::Flat => kurbo::Cap::Butt,
    };
    let join = match line.join {
        Join::Round => kurbo::Join::Round,
        Join::Bevel => kurbo::Join::Bevel,
        Join::Miter => kurbo::Join::Miter,
    };
    let stroke = kurbo::Stroke::new(width).with_caps(cap).with_join(join).with_miter_limit(f64::from(line.miter_limit));
    // A dash pattern with no length would never advance: such a pen draws solid.
    let dash: Vec<f64> = line.dash.iter().map(|d| f64::from(*d)).collect();
    if dash.iter().all(|d| d.is_finite() && *d >= 0.0) && dash.iter().sum::<f64>() > 0.0 { stroke.with_dashes(0.0, dash) } else { stroke }
}

/// One glyph placed in text space (x along the baseline from the string's start, font units at
/// `scale` text units each).
struct Glyph {
    face: Arc<FontFace>,
    gid: u32,
    x: f64,
    y: f64,
}

/// Draws a text item; `m` maps its text space to the output.
fn draw_text(ctx: &mut RenderContext, t: &Text, m: Affine, carrier: Option<&Presentation>) {
    let db = FontDb::global();
    let font = &t.font;
    let family = if font.family.trim().is_empty() { "Arial" } else { font.family.trim() };
    let (bold, italic) = (font.weight >= 600, font.italic);
    let style = match (bold, italic) {
        (true, true) => "Bold Italic",
        (true, false) => "Bold",
        (false, true) => "Italic",
        (false, false) => "Regular",
    };
    let face = carrier.map_or_else(|| db.document_face(family, style), |p| deckcraft_text::face(p, family, style));
    let upem = face.upem.max(1.0);
    let (asc, desc) = win_metrics(&face);
    // LOGFONT height: negative is the em, positive the cell (ascent plus descent).
    let h = f64::from(font.height);
    let em = if h < 0.0 {
        -h
    } else if h > 0.0 {
        h * upem / (asc + desc).max(1.0)
    } else {
        DEFAULT_EM
    };
    let k = em / upem;
    if !k.is_finite() || k <= 0.0 {
        return;
    }
    // Characters as drawn: symbol fonts (Wingdings…) map like bullets; each character takes the
    // face that has it.
    let chars: Vec<char> = t
        .text
        .chars()
        .map(|c| {
            // A space has no look-alike: as a symbol it would come out as a bullet.
            if matches!(c, ' ' | '\u{F020}') {
                return ' ';
            }
            if let Some(u) = formula_char(family, c) {
                // The font itself, when it is there, draws its own; else any font that has the character.
                let own = char::from_u32(0xF000 | (u32::from(c) & 0xFF)).filter(|own| face.family.eq_ignore_ascii_case(family) && face.covers(*own));
                let drawn = own.or_else(|| db.cascade(&[u], std::slice::from_ref(&face), style).covers(u).then_some(u));
                if let Some(drawn) = drawn {
                    return drawn;
                }
            }
            deckcraft_text::symbol_char(&face, family, c).unwrap_or(c)
        })
        .collect();
    let faces: Vec<Arc<FontFace>> = chars
        .iter()
        .map(|c| {
            if c.is_whitespace() || c.is_control() || face.covers(*c) { face.clone() } else { db.cascade(&[*c], std::slice::from_ref(&face), style) }
        })
        .collect();
    // Shape runs of one face; record each glyph's pen position and its character.
    let mut shaped: Vec<(Glyph, usize)> = Vec::with_capacity(chars.len());
    let mut char_pen: Vec<f64> = vec![0.0; chars.len() + 1];
    let mut pen = 0.0;
    let mut i = 0;
    while i < chars.len() {
        let Some(f) = faces.get(i).cloned() else { break };
        let mut j = i + 1;
        while faces.get(j).is_some_and(|g| g.id() == f.id()) {
            j += 1;
        }
        let run: String = chars.get(i..j).unwrap_or(&[]).iter().collect();
        // Byte offset in the run → character index in the string.
        let byte_char: Vec<usize> = run.char_indices().map(|(b, _)| b).collect();
        let ku = f.upem.max(1.0);
        for g in deckcraft_fonts::shape(&f, &run, &[], |c| c) {
            let ci = i + byte_char.partition_point(|b| *b < g.cluster).min(j - i - 1);
            let s = em / ku;
            shaped.push((Glyph { face: f.clone(), gid: g.gid, x: pen + f64::from(g.x_offset) * s, y: -f64::from(g.y_offset) * s }, ci));
            pen += f64::from(g.x_advance) * s;
            if let Some(p) = char_pen.get_mut(ci + 1) {
                *p = pen;
            }
        }
        i = j;
    }
    // Character start pens: a character's start is the previous one's end.
    for ci in 1..char_pen.len() {
        let prev = char_pen.get(ci - 1).copied().unwrap_or(0.0);
        if let Some(p) = char_pen.get_mut(ci)
            && *p < prev
        {
            *p = prev;
        }
    }
    // The file's advances place each character; glyphs keep their offset within their character.
    let use_dx = !t.dx.is_empty() && t.dx.len() == chars.len();
    let mut width = pen;
    let mut x_scale = 1.0;
    if use_dx {
        let mut starts = Vec::with_capacity(chars.len() + 1);
        let mut x = 0.0;
        for d in &t.dx {
            starts.push(x);
            x += f64::from(*d);
        }
        width = x;
        for (g, ci) in &mut shaped {
            let (start, pen_start) = (starts.get(*ci).copied().unwrap_or(0.0), char_pen.get(*ci).copied().unwrap_or(0.0));
            g.x = start + (g.x - pen_start);
        }
    } else if font.width > 0.0 {
        // A LOGFONT width narrows or widens the font against its average character width.
        let avg = avg_char_width(&face) * k;
        if avg > 0.0 {
            x_scale = (f64::from(font.width) / avg).clamp(0.05, 20.0);
            width *= x_scale;
            for (g, _) in &mut shaped {
                g.x *= x_scale;
            }
        }
    }
    let x0 = match t.h_align {
        HAlign::Left => 0.0,
        HAlign::Center => -width / 2.0,
        HAlign::Right => -width,
    };
    let (a, d) = (asc * k, desc * k);
    let base = match t.v_align {
        VAlign::Baseline => 0.0,
        VAlign::Top => a,
        VAlign::Bottom => -d,
    };
    let at = m * Affine::translate((x0, base));
    ctx.set_fill_rule(peniko::Fill::NonZero);
    if let Some(bg) = t.background
        && width > 0.0
    {
        ctx.set_paint(rgba(bg));
        ctx.fill_path(&(at * Rect::new(0.0, -a, width, d).to_path(0.1)));
    }
    let color = rgba(t.color);
    ctx.set_paint(color);
    for (g, _) in &shaped {
        let path = db.outline(&g.face, g.gid);
        if path.elements().is_empty() {
            continue;
        }
        let s = em / g.face.upem.max(1.0);
        let skew = if italic && !g.face.italic { Affine::new([1.0, 0.0, -0.2, 1.0, 0.0, 0.0]) } else { Affine::IDENTITY };
        let gm = at * Affine::translate((g.x, g.y)) * Affine::scale_non_uniform(x_scale, 1.0) * skew * Affine::scale(s);
        let sc = scale_of(gm);
        if !sc.is_finite() || sc > 1e5 {
            continue;
        }
        let p: BezPath = gm * path.as_ref().clone();
        if p.elements().len() > 10_000 || p.bounding_box().width() > 1e6 || p.bounding_box().height() > 1e6 {
            continue;
        }
        ctx.fill_path(&p);
        if bold && g.face.weight < 600.0 {
            ctx.set_stroke(kurbo::Stroke::new(em * 0.025 * scale_of(at)).with_join(kurbo::Join::Round));
            ctx.stroke_path(&p);
        }
    }
    // Underline and strike-out: the font's own positions and thickness.
    let metrics = face.skrifa().map(|f| f.metrics(skrifa::instance::Size::unscaled(), face.location()));
    let deco = |on: bool, d: Option<skrifa::metrics::Decoration>, fallback: (f64, f64)| -> Option<Rect> {
        if !on || width <= 0.0 {
            return None;
        }
        let (off, th) = d.map_or(fallback, |d| (f64::from(d.offset) * k, f64::from(d.thickness) * k));
        let th = if th > 0.0 { th } else { em / 20.0 };
        // Offsets are y-up from the baseline; text space is y-down.
        Some(Rect::new(0.0, -off - th / 2.0, width, -off + th / 2.0))
    };
    let lines = [
        deco(font.underline, metrics.as_ref().and_then(|m| m.underline), (-em * 0.1, em / 20.0)),
        deco(font.strike, metrics.as_ref().and_then(|m| m.strikeout), (em * 0.26, em / 20.0)),
    ];
    for r in lines.into_iter().flatten() {
        ctx.fill_path(&(at * r.to_path(0.1)));
    }
}

/// Mean scale of an affine transform's linear part.
fn scale_of(m: Affine) -> f64 {
    m.determinant().abs().sqrt()
}

/// The face's Windows ascent and descent (OS/2 `usWinAscent`/`usWinDescent`, as GDI measures the
/// cell), in font units; the typographic ones when the font has no OS/2 table.
fn win_metrics(face: &FontFace) -> (f64, f64) {
    use skrifa::raw::TableProvider as _;
    let os2 = face.skrifa().and_then(|f| f.os2().ok()).map(|o| (f64::from(o.us_win_ascent()), f64::from(o.us_win_descent())));
    match os2 {
        Some((a, d)) if a + d > 0.0 => (a, d),
        _ => (face.ascent.max(0.0), face.descent.max(0.0)),
    }
}

/// OS/2 `xAvgCharWidth` in font units (half an em without it).
fn avg_char_width(face: &FontFace) -> f64 {
    use skrifa::raw::TableProvider as _;
    face.skrifa().and_then(|f| f.os2().ok()).map(|o| f64::from(o.x_avg_char_width())).filter(|w| *w > 0.0).unwrap_or(face.upem * 0.5)
}

fn rgba(c: [u8; 4]) -> peniko::Color {
    peniko::Color::from_rgba8(c[0], c[1], c[2], c[3])
}

/// The average colour of straight RGBA pixels (alpha-weighted).
fn average(px: &[u8]) -> peniko::Color {
    let (mut r, mut g, mut b, mut a, mut n) = (0u64, 0u64, 0u64, 0u64, 0u64);
    for p in px.as_chunks::<4>().0 {
        let w = u64::from(p[3]);
        r += u64::from(p[0]) * w;
        g += u64::from(p[1]) * w;
        b += u64::from(p[2]) * w;
        a += w;
        n += 1;
    }
    if a == 0 || n == 0 {
        return peniko::Color::from_rgba8(0, 0, 0, 0);
    }
    peniko::Color::from_rgba8((r / a) as u8, (g / a) as u8, (b / a) as u8, (a / n) as u8)
}

/// Straight RGBA rows to a premultiplied pixmap.
fn premul(w: u32, h: u32, px: &[u8]) -> Option<Arc<Pixmap>> {
    if w == 0 || h == 0 || w > u16::MAX as u32 || h > u16::MAX as u32 || px.len() < w as usize * h as usize * 4 {
        return None;
    }
    let data = px
        .as_chunks::<4>()
        .0
        .iter()
        .take(w as usize * h as usize)
        .map(|p| {
            let a = p[3] as u16;
            let m = |c: u8| ((c as u16 * a + 127) / 255) as u8;
            vello_cpu::color::PremulRgba8 { r: m(p[0]), g: m(p[1]), b: m(p[2]), a: p[3] }
        })
        .collect();
    Some(Arc::new(Pixmap::from_parts(data, w as u16, h as u16)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clip_around_everything_drawn_is_left_out() {
        let page = Rect::new(0.0, 0.0, 100.0, 50.0);
        for area in [Rect::new(1.0, 1.0, 99.0, 49.0), Rect::new(20.0, 10.0, 20.0, 40.0)] {
            assert!(surrounds(&page.to_path(0.1), area), "{area:?}");
        }
        // Its edge may show, or it is not an upright rectangle.
        assert!(!surrounds(&page.to_path(0.1), Rect::new(0.5, 1.0, 99.0, 49.0)));
        let around = page.inflate(500.0, 500.0);
        assert!(surrounds(&around.to_path(0.1), page));
        assert!(!surrounds(&(Affine::rotate(0.1) * around.to_path(0.1)), page));
        assert!(!surrounds(&kurbo::Circle::new((50.0, 25.0), 500.0).to_path(0.1), page));
        assert!(!surrounds(&BezPath::new(), page));
    }
}
