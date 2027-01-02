//! End-to-end tests over `.ppt` files built here from records (never files made by PowerPoint).
#![allow(clippy::unwrap_used)]

use deckcraft_model::text::{Action, Align, Bullet, Hyperlink, RunKind, TextDir};
use deckcraft_model::{Background, Fill, PhType, Presentation, Rgba, ShapeKind, Slide};

use crate::doc::rt;
use crate::draw::prop;
use crate::record::build::{atom, container};
use crate::text::tests::{cf_bytes, pf_bytes};

fn le32(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn fopt(entries: &[(u16, u32)]) -> Vec<u8> {
    let mut b = vec![];
    for (id, op) in entries {
        b.extend_from_slice(&id.to_le_bytes());
        b.extend_from_slice(&op.to_le_bytes());
    }
    atom(rt::FOPT, entries.len() as u16, &b)
}

fn fsp(shape_type: u16, spid: u32, flags: u32) -> Vec<u8> {
    atom(rt::FSP, shape_type, &le32(&[spid, flags]))
}

/// A client anchor in master units: top, left, right, bottom.
fn anchor(t: i16, l: i16, r: i16, b: i16) -> Vec<u8> {
    atom(rt::CLIENT_ANCHOR, 0, &[t, l, r, b].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>())
}

fn text_box(text_type: u32, text: &str, extra: &[Vec<u8>]) -> Vec<u8> {
    let mut kids = vec![atom(rt::TEXT_HEADER, 0, &text_type.to_le_bytes()), atom(rt::TEXT_CHARS, 0, &utf16(text))];
    kids.extend_from_slice(extra);
    container(rt::CLIENT_TEXTBOX, 0, &kids)
}

fn placeholder(kind: u8) -> Vec<u8> {
    container(rt::CLIENT_DATA, 0, &[atom(rt::PLACEHOLDER_ATOM, 0, &[0, 0, 0, 0, kind, 0, 0, 0])])
}

fn drawing(background: Option<Vec<u8>>, shapes: &[Vec<u8>]) -> Vec<u8> {
    let patriarch = container(rt::SP_CONTAINER, 0, &[atom(rt::FSPGR, 1, &[0; 16]), fsp(0, 1024, 0x5)]);
    let mut tree = vec![patriarch];
    tree.extend_from_slice(shapes);
    let mut dg = vec![container(rt::SPGR_CONTAINER, 0, &tree)];
    dg.extend(background);
    container(rt::DRAWING, 0, &[container(rt::DG_CONTAINER, 0, &dg)])
}

fn solid_background(rgb: u32) -> Vec<u8> {
    container(rt::SP_CONTAINER, 0, &[fsp(1, 1025, 0x400 | 0x800), fopt(&[(prop::FILL_COLOR, rgb), (prop::FILL_BOOLS, 0x0010_0010)])])
}

fn slide_atom(geom: u32, master_id: u32, flags: u16) -> Vec<u8> {
    let mut b = geom.to_le_bytes().to_vec();
    b.extend_from_slice(&[0; 8]);
    b.extend_from_slice(&le32(&[master_id, 0]));
    b.extend_from_slice(&flags.to_le_bytes());
    b.extend_from_slice(&[0; 2]);
    atom(rt::SLIDE_ATOM, 0, &b)
}

/// A master text style with one level: a paragraph and a character exception.
fn master_style(instance: u16, pf: &[u8], cf: &[u8]) -> Vec<u8> {
    atom(rt::TEXT_MASTER_STYLE, instance, &[&1u16.to_le_bytes()[..], pf, cf].concat())
}

const MASTER_ID: u32 = 0x8000_0001;
const SLIDE_ID: u32 = 256;
const TITLE_MASTER_ID: u32 = 0x8000_0002;

fn master() -> Vec<u8> {
    master_with(&[])
}

/// The test master with `shapes` after its decoration.
fn master_with(shapes: &[Vec<u8>]) -> Vec<u8> {
    // Background, text, shadow, title, fill, accent, hyperlink, followed hyperlink.
    let scheme: Vec<u8> = [0xFFFFFFu32, 0x000000, 0x808080, 0x000099, 0x00CC00, 0x0000FF, 0x00FF00, 0xFF0000]
        .iter()
        .flat_map(|c| [(c >> 16) as u8, (c >> 8) as u8, *c as u8, 0])
        .collect();
    let decoration = container(
        rt::SP_CONTAINER,
        0,
        &[
            fsp(1, 1026, 0xA00),
            fopt(&[(prop::FILL_COLOR, 0x0800_0004), (prop::FILL_BOOLS, 0x0010_0010), (prop::LINE_BOOLS, 0x0008_0000)]),
            anchor(0, 0, 5760, 400),
        ],
    );
    container(
        rt::MAIN_MASTER,
        0,
        &[
            slide_atom(1, 0, 0),
            atom(rt::COLOR_SCHEME, 1, &scheme),
            master_style(0, &pf_bytes(1, false), &cf_bytes(true, 0, 44, [0x11, 0x22, 0x33])),
            master_style(1, &pf_bytes(0, true), &cf_bytes(false, 0, 28, [0, 0, 0])),
            drawing(Some(solid_background(0x0000_00FF)), &[&[decoration][..], shapes].concat()),
        ],
    )
}

fn slide() -> Vec<u8> {
    let title = container(
        rt::SP_CONTAINER,
        0,
        &[fsp(1, 2049, 0xA00), fopt(&[(prop::ANCHOR_TEXT, 1)]), anchor(400, 500, 5260, 1200), placeholder(0x0D), text_box(0, "Hello\rWorld", &[])],
    );
    let picture = container(rt::SP_CONTAINER, 0, &[fsp(75, 2050, 0xA00), fopt(&[(prop::PIB, 1)]), anchor(1600, 800, 2400, 2400)]);
    let group = container(
        rt::SPGR_CONTAINER,
        0,
        &[
            container(rt::SP_CONTAINER, 0, &[atom(rt::FSPGR, 1, &le32(&[0, 0, 1000, 1000])), fsp(0, 2051, 0x201), anchor(1600, 3000, 4000, 3200)]),
            container(
                rt::SP_CONTAINER,
                0,
                &[
                    fsp(3, 2052, 0x2),
                    fopt(&[(prop::FILL_COLOR, 0x0000_FF00), (prop::LINE_WIDTH, 25400)]),
                    atom(rt::CHILD_ANCHOR, 0, &le32(&[500, 0, 1000, 500])),
                ],
            ),
        ],
    );
    // "Page *": the star is a slide number field. The first four characters are bold.
    let mut style = vec![];
    style.extend_from_slice(&7u32.to_le_bytes());
    style.extend_from_slice(&0u16.to_le_bytes());
    style.extend_from_slice(&pf_bytes(2, false));
    for (n, bold) in [(4u32, true), (3, false)] {
        style.extend_from_slice(&n.to_le_bytes());
        style.extend_from_slice(&cf_bytes(bold, 1, 12, [0xAB, 0xCD, 0xEF]));
    }
    let footer = container(
        rt::SP_CONTAINER,
        0,
        &[
            fsp(202, 2053, 0xA00),
            anchor(4000, 500, 2000, 4200),
            text_box(4, "Page *", &[atom(rt::STYLE_TEXT_PROP, 0, &style), atom(rt::SLIDE_NUMBER_MC, 0, &5u32.to_le_bytes())]),
        ],
    );
    // A hidden slide (SlideShowSlideInfoAtom fHidden).
    let mut info = vec![0u8; 16];
    info[10] = 0x4;
    container(
        rt::SLIDE,
        0,
        &[slide_atom(1, MASTER_ID, 0x7), atom(rt::SLIDE_SHOW_SLIDE_INFO, 0, &info), drawing(None, &[title, picture, group, footer])],
    )
}

fn notes() -> Vec<u8> {
    let number = container(rt::SP_CONTAINER, 0, &[fsp(1, 3073, 0xA00), anchor(0, 0, 100, 100), placeholder(0x08), text_box(2, "*", &[])]);
    let body = container(
        rt::SP_CONTAINER,
        0,
        &[fsp(1, 3074, 0xA00), anchor(100, 0, 4000, 4000), placeholder(0x0C), text_box(2, "Say hello\rThen wave", &[])],
    );
    // A number copied from the notes master: the type of the notes, but no placeholder (it was taken for the notes).
    let field = atom(rt::SLIDE_NUMBER_MC, 0, &0u32.to_le_bytes());
    let copied = container(rt::SP_CONTAINER, 0, &[fsp(1, 3075, 0xA00), anchor(0, 200, 100, 300), text_box(2, "*", &[field])]);
    container(rt::NOTES, 0, &[atom(rt::NOTES_ATOM, 0, &le32(&[SLIDE_ID, 0])), drawing(None, &[number, copied, body])])
}

fn png() -> Vec<u8> {
    let mut buf = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255])).write_to(&mut buf, image::ImageFormat::Png).unwrap();
    buf.into_inner()
}

/// The streams of a one-slide presentation, with `edit` choosing the current user's header token.
fn streams(token: u32) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    streams_listing(token, 1)
}

/// The test document with its slide listed `times` times in the slide list.
fn streams_listing(token: u32, times: usize) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    streams_of(token, times, slide(), None)
}

/// The test document with `slide` as its slide and, when given, a title master (persist id 5,
/// slide id `TITLE_MASTER_ID`) listed after the main master.
fn streams_of(token: u32, times: usize, slide: Vec<u8>, title_master: Option<Vec<u8>>) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    streams_with_outline(token, times, slide, title_master, &[])
}

/// As [`streams_of`], with `outline` (text blocks: header, characters, styles) following the
/// slide's persist atom in the slide list.
fn streams_with_outline(token: u32, times: usize, slide: Vec<u8>, title_master: Option<Vec<u8>>, outline: &[Vec<u8>]) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    streams_with_document(token, times, master(), slide, title_master, outline, &[])
}

/// As [`streams_with_outline`], with `master` as the main master and `extra` records at the end of
/// the document container.
fn streams_with_document(
    token: u32,
    times: usize,
    master: Vec<u8>,
    slide: Vec<u8>,
    title_master: Option<Vec<u8>>,
    outline: &[Vec<u8>],
    extra: &[Vec<u8>],
) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    streams_after(&[], token, times, master, slide, title_master, [outline, extra])
}

/// The test document with `master` and `slide` whose first record is `first`, read before others
/// of its kind.
fn streams_with_first(first: &[u8], master: Vec<u8>, slide: Vec<u8>) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    streams_after(first, 0xE391_C05F, 1, master, slide, None, [&[], &[]])
}

fn streams_after(
    first: &[u8],
    token: u32,
    times: usize,
    master: Vec<u8>,
    slide: Vec<u8>,
    title_master: Option<Vec<u8>>,
    [outline, extra]: [&[Vec<u8>]; 2],
) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let pictures = atom(0xF01E, 0x6E0, &[&[0u8; 17][..], &png()].concat());
    let mut fbse = vec![0u8; 36];
    fbse[0] = 6;
    fbse[1] = 6;
    fbse[20..24].copy_from_slice(&(pictures.len() as u32).to_le_bytes());
    let bstore = container(rt::BSTORE, 1, &[atom(rt::FBSE, 6, &fbse)]);
    let mut font = utf16("Arial");
    font.resize(68, 0);
    let mut wing = utf16("Wingdings");
    wing.resize(68, 0);
    let mut doc_atom = le32(&[5760, 4320, 4320, 5760, 1, 2, 0, 0]);
    doc_atom.extend_from_slice(&1u16.to_le_bytes());
    doc_atom.resize(40, 0);
    let persist = |id: u32| {
        atom(
            rt::SLIDE_PERSIST_ATOM,
            0,
            &le32(&[
                id,
                0,
                0,
                if id == 2 {
                    MASTER_ID
                } else if id == 5 {
                    TITLE_MASTER_ID
                } else if id == 3 {
                    SLIDE_ID
                } else {
                    SLIDE_ID + 1
                },
                0,
            ]),
        )
    };
    let parts = [
        atom(rt::DOCUMENT_ATOM, 0, &doc_atom),
        container(rt::ENVIRONMENT, 0, &[container(rt::FONT_COLLECTION, 0, &[atom(rt::FONT_ENTITY, 0, &font), atom(rt::FONT_ENTITY, 1, &wing)])]),
        container(rt::DRAWING_GROUP, 0, &[container(rt::DGG_CONTAINER, 0, &[bstore])]),
        container(rt::SLIDE_LIST_WITH_TEXT, 1, &if title_master.is_some() { vec![persist(2), persist(5)] } else { vec![persist(2)] }),
        container(rt::SLIDE_LIST_WITH_TEXT, 0, &[vec![persist(3); times], outline.to_vec()].concat()),
        container(rt::SLIDE_LIST_WITH_TEXT, 2, &[persist(4)]),
    ];
    let document = container(rt::DOCUMENT, 0, &[&[first.to_vec()], &parts[..], extra].concat());
    let mut stream = vec![];
    let mut offsets = vec![];
    let parts: Vec<Vec<u8>> = [document, master, slide, notes()].into_iter().chain(title_master).collect();
    for part in &parts {
        offsets.push(stream.len() as u32);
        stream.extend_from_slice(part);
    }
    let dir_at = stream.len() as u32;
    let mut dir = vec![1u32 | ((parts.len() as u32) << 20)];
    dir.extend_from_slice(&offsets);
    stream.extend_from_slice(&atom(rt::PERSIST_DIRECTORY, 0, &le32(&dir)));
    let edit_at = stream.len() as u32;
    let mut edit = le32(&[0, 0x0300_03F4, 0, dir_at, 1, 5]);
    edit.extend_from_slice(&[0; 4]);
    stream.extend_from_slice(&atom(rt::USER_EDIT, 0, &edit));
    let current_user = atom(rt::CURRENT_USER, 0, &le32(&[0x14, token, edit_at, 0, 0]));
    (current_user, stream, pictures)
}

fn file_with(token: u32) -> Vec<u8> {
    let (cu, doc, pics) = streams(token);
    crate::cfb::build(&[("Current User", &cu), ("PowerPoint Document", &doc), ("Pictures", &pics)])
}

fn file() -> Vec<u8> {
    file_with(0xE391_C05F)
}

#[test]
fn imports_a_presentation() {
    let bytes = file();
    assert!(crate::sniff(&bytes));
    let p = crate::import(&bytes).unwrap();
    assert_eq!((p.slide_size.width, p.slide_size.height), (720.0, 540.0));
    assert_eq!(p.slides.len(), 1);
    let s = &p.slides[0];
    assert!(s.hidden);
    assert_eq!(s.notes.text(), "Say hello\nThen wave");
    check_title_placeholder(s);
    check_picture(&p, s);
    check_group(s);
    check_text_box(s);
    check_master(&p, s);
}

fn check_title_placeholder(s: &Slide) {
    // The title placeholder: its box, its text and the master's title style.
    let title = &s.shapes[0];
    assert_eq!(title.ph_type(), Some(PhType::Title));
    let x = title.xfrm.unwrap();
    assert_eq!((x.x, x.y, x.w, x.h), (62.5, 50.0, 595.0, 100.0));
    assert_eq!(title.fill, Some(Fill::None));
    let t = title.text.as_ref().unwrap();
    assert_eq!(t.text(), "Hello\nWorld");
    assert_eq!(t.body.anchor, Some(deckcraft_model::text::Anchor::Middle));
    let p0 = &t.paragraphs[0];
    assert_eq!(p0.props.align, Some(Align::Center));
    assert_eq!(p0.props.bullet, Some(Bullet::None));
    let r = &p0.runs[0].props;
    assert_eq!((r.size, r.bold, r.font.as_deref()), (Some(44.0), Some(true), Some("Arial")));
    assert_eq!(r.fill, Some(Fill::solid(deckcraft_model::ColorRef::rgb(Rgba::rgb(0x11, 0x22, 0x33)))));
    assert_eq!(s.title(), "Hello\nWorld");
}

fn check_picture(p: &Presentation, s: &Slide) {
    // The picture.
    let ShapeKind::Picture { fill } = &s.shapes[1].kind else { panic!("not a picture: {:?}", s.shapes[1].kind) };
    let media = p.media.iter().find(|m| m.id == fill.media).unwrap();
    assert_eq!(media.content_type, "image/png");
    assert!(media.data.starts_with(b"\x89PNG"));
}

fn check_group(s: &Slide) {
    // The group: children in slide points, the child space the group's own box.
    let g = &s.shapes[2];
    let ShapeKind::Group { children, child } = &g.kind else { panic!("not a group") };
    let gx = g.xfrm.unwrap();
    assert_eq!((gx.x, gx.y, gx.w, gx.h), (375.0, 200.0, 125.0, 200.0));
    assert_eq!((child.x, child.y, child.w, child.h), (gx.x, gx.y, gx.w, gx.h));
    let e = children[0].xfrm.unwrap();
    assert_eq!((e.x, e.y, e.w, e.h, e.flip_h), (437.5, 200.0, 62.5, 100.0, false));
    assert_eq!(children[0].geom.preset_name(), Some("ellipse"));
    assert_eq!(children[0].fill, Some(Fill::solid(deckcraft_model::ColorRef::rgb(Rgba::rgb(0, 0xFF, 0)))));
    assert_eq!(children[0].line.as_ref().and_then(|l| l.width), Some(2.0));
}

fn check_text_box(s: &Slide) {
    // The text box: runs split at the format change, the star a slide number field.
    let tb = s.shapes[3].text.as_ref().unwrap();
    let runs = &tb.paragraphs[0].runs;
    assert_eq!(tb.paragraphs[0].props.align, Some(Align::Right));
    assert_eq!(runs.len(), 3, "{runs:?}");
    assert_eq!((runs[0].text.as_str(), runs[0].props.bold), ("Page", Some(true)));
    assert_eq!((runs[1].text.as_str(), runs[1].props.bold), (" ", Some(false)));
    assert_eq!(runs[2].kind, RunKind::Field { field: "slidenum".into() });
    assert_eq!(runs[0].props.font.as_deref(), Some("Wingdings"));
    assert_eq!(s.shapes[3].fill, Some(Fill::None));
}

fn check_master(p: &Presentation, s: &Slide) {
    // The master: its background, colours and decoration.
    let m = &p.masters[0];
    assert_eq!(m.background, Some(Background::Fill { fill: Fill::solid(deckcraft_model::ColorRef::rgb(Rgba::rgb(0xFF, 0, 0))) }));
    assert_eq!(m.theme.colors.get(deckcraft_model::SchemeSlot::Accent1), Rgba::rgb(0, 0xCC, 0));
    assert!(m.shapes.iter().any(|sh| sh.ph.is_none() && sh.fill == Some(Fill::solid(deckcraft_model::ColorRef::rgb(Rgba::rgb(0, 0xCC, 0))))));
    assert_eq!(m.title_style.level(0).and_then(|l| l.run.size), Some(44.0));
    assert!(p.layout(s.layout).is_some());
}

/// A slide listed many times is one slide: a hostile file can't make the importer convert one
/// big drawing again for every listing (180k listings of a 100k-shape slide fit in ~10 MB).
#[test]
fn a_slide_listed_again_is_imported_once() {
    let (cu, doc, pics) = streams_listing(0xE391_C05F, 3);
    let bytes = crate::cfb::build(&[("Current User", &cu), ("PowerPoint Document", &doc), ("Pictures", &pics)]);
    let p = crate::import(&bytes).unwrap();
    assert_eq!(p.slides.len(), 1);
    assert_eq!(
        p.slides[0].notes.text(),
        "Say hello
Then wave"
    );
}

/// A text box holding `n` one-character formatting runs (a character and a line break, alternating),
/// as a legacy .ppt file.
fn file_with_character_runs(n: usize) -> Vec<u8> {
    let text: String = (0..n).map(|i| if i % 2 == 0 { 'a' } else { '\u{0B}' }).collect();
    let mut style = vec![];
    style.extend_from_slice(&(n as u32 + 1).to_le_bytes());
    style.extend_from_slice(&0u16.to_le_bytes());
    style.extend_from_slice(&0u32.to_le_bytes()); // a paragraph exception with no fields
    for _ in 0..=n {
        style.extend_from_slice(&1u32.to_le_bytes());
        style.extend_from_slice(&0u32.to_le_bytes()); // a character exception with no fields
    }
    let shape = container(
        rt::SP_CONTAINER,
        0,
        &[fsp(202, 2060, 0xA00), anchor(0, 0, 1000, 1000), text_box(1, &text, &[atom(rt::STYLE_TEXT_PROP, 0, &style)])],
    );
    let slide = container(rt::SLIDE, 0, &[slide_atom(1, MASTER_ID, 0x7), drawing(None, &[shape])]);
    let (cu, doc, pics) = streams_of(0xE391_C05F, 1, slide, None);
    crate::cfb::build(&[("Current User", &cu), ("PowerPoint Document", &doc), ("Pictures", &pics)])
}

/// Text with very many formatting runs is laid into runs in about linear time. Each lookup used to
/// scan the run starts from the beginning, so the cost grew with runs²: 640k one-character runs
/// (about 6 MB of file) took 75 s that way in a debug build, and about 2 s with binary search.
///
/// The test compares two sizes in the same process instead of timing one against a fixed limit, so
/// a slow or busy host (the FreeBSD CI VM took 20 to 31 s for the 640k file, mostly in the kernel,
/// where a quiet one takes 2 s) slows both alike. Four times the runs take about four times as long
/// when the work is linear and sixteen times as long when it is quadratic. Each size is the best of
/// three imports, so a stall in one of them doesn't decide the result.
#[test]
fn many_character_runs_are_not_quadratic() {
    const SMALL: usize = 40_000;
    const LARGE: usize = 4 * SMALL;
    let best_of_three = |n: usize| {
        let bytes = file_with_character_runs(n);
        let mut best = std::time::Duration::MAX;
        let mut breaks = 0;
        for _ in 0..3 {
            let t = std::time::Instant::now();
            let p = crate::import(&bytes).unwrap();
            best = best.min(t.elapsed());
            let runs = &p.slides[0].shapes[0].text.as_ref().unwrap().paragraphs[0].runs;
            breaks = runs.iter().filter(|r| r.kind == RunKind::Break).count();
        }
        (best, breaks)
    };
    let (small, small_breaks) = best_of_three(SMALL);
    let (large, large_breaks) = best_of_three(LARGE);
    assert_eq!((small_breaks, large_breaks), (SMALL / 2, LARGE / 2));
    assert!(large < small * 10, "{LARGE} runs took {large:?}, {SMALL} runs took {small:?}: more than 10x for 4x the runs");
}

/// A slide naming a master that doesn't exist falls back to the first main master, every time. The
/// fallback used to be the lowest index in a HashMap where a title master ties with its main
/// master, so the slide took the "Title Master" layout on some opens and not on others.
#[test]
fn a_slide_with_an_unknown_master_falls_back_the_same_way_every_time() {
    let title_master = container(rt::SLIDE, 0, &[slide_atom(0, MASTER_ID, 0x7), drawing(None, &[])]);
    let slide = container(rt::SLIDE, 0, &[slide_atom(1, 0x8000_0099, 0x7), drawing(None, &[])]);
    let (cu, doc, pics) = streams_of(0xE391_C05F, 1, slide, Some(title_master));
    let bytes = crate::cfb::build(&[("Current User", &cu), ("PowerPoint Document", &doc), ("Pictures", &pics)]);
    for _ in 0..30 {
        let p = crate::import(&bytes).unwrap();
        assert_eq!(p.masters[0].layouts.iter().filter(|l| l.name == "Title Master").count(), 1, "the title master became a layout");
        let (_, layout) = p.layout(p.slides[0].layout).unwrap();
        assert_ne!(layout.name, "Title Master");
    }
}

/// A damaged Current User record doesn't make a PowerPoint 97 file "too old": the newest edit is
/// found by scanning the document stream instead. A file with no edit record at all, behind a
/// token that isn't PowerPoint 97's, is still reported as too old.
#[test]
fn a_damaged_current_user_falls_back_to_the_scan() {
    let (cu, doc, pics) = streams(0xE391_C05F);
    let open = |cu: &[u8], doc: &[u8]| crate::import(&crate::cfb::build(&[("Current User", cu), ("PowerPoint Document", doc), ("Pictures", &pics)]));
    // Truncated after the header and two bytes, so the token can't be read.
    let truncated = atom(rt::CURRENT_USER, 0, &[0x14, 0]);
    assert_eq!(open(&truncated, &doc).unwrap().slides.len(), 1);
    // A corrupted token.
    let corrupted = atom(rt::CURRENT_USER, 0, &le32(&[0x14, 0xDEAD_BEEF, 0, 0, 0]));
    assert_eq!(open(&corrupted, &doc).unwrap().slides.len(), 1);
    assert!(matches!(open(&corrupted, &atom(rt::DOCUMENT_ATOM, 0, &[0; 40])), Err(crate::PptError::TooOld)));
    // An intact token that points at no edit still gets the scan, and a stream without one is damaged.
    assert!(matches!(open(&cu, &atom(rt::DOCUMENT_ATOM, 0, &[0; 40])), Err(crate::PptError::Damaged(_))));
}

/// Persist directories nested inside one another are not each read to the end of the stream. A chain
/// of edits, each naming a directory header 8 bytes after the last one, made every edit reparse the
/// rest of the stream (4095 edits × the filler): about 48 s for this 64 MiB stream in a debug build.
/// Within the shared budget it takes milliseconds, and the file is reported as damaged.
#[test]
fn nested_persist_directories_are_read_within_the_stream() {
    const FILLER: usize = 1 << 26;
    const EDITS: u32 = 4095;
    let (_, mut stream, _) = streams(0xE391_C05F);
    let mut prev = stream.len() as u32 - 36; // the test document's own UserEditAtom (8 + 28 bytes)
    let base = stream.len() as u32;
    for _ in 0..EDITS {
        // A PersistDirectoryAtom header whose length runs past the end (clipped to the stream).
        stream.extend_from_slice(&0u16.to_le_bytes());
        stream.extend_from_slice(&rt::PERSIST_DIRECTORY.to_le_bytes());
        stream.extend_from_slice(&0xFFFF_FFF0u32.to_le_bytes());
    }
    stream.resize(stream.len() + FILLER, 0);
    for k in 0..EDITS {
        let at = stream.len() as u32;
        let mut edit = le32(&[0, 0x0300_03F4, prev, base + 8 * k, 1, 5]);
        edit.extend_from_slice(&[0; 4]);
        stream.extend_from_slice(&atom(rt::USER_EDIT, 0, &edit));
        prev = at;
    }
    let cu = atom(rt::CURRENT_USER, 0, &le32(&[0x14, 0xE391_C05F, prev, 0, 0]));
    // The streams are read directly: the test file builder can't hold a stream this size.
    let t = std::time::Instant::now();
    let _ = crate::doc::read(&cu, &stream);
    assert!(t.elapsed() < std::time::Duration::from_secs(20), "{:?}", t.elapsed());
}

#[test]
fn an_encrypted_presentation_says_so() {
    assert!(matches!(crate::import(&file_with(0xF3D1_C4DF)), Err(crate::PptError::Encrypted)));
}

#[test]
fn other_files_are_not_ppt() {
    assert!(!crate::sniff(b"PK\x03\x04"));
    assert!(!crate::sniff(&crate::cfb::build(&[("WordDocument", b"x")])));
    assert!(matches!(crate::import(b"not a presentation"), Err(crate::PptError::NotPpt)));
    assert!(matches!(crate::import(&crate::cfb::build(&[("Workbook", b"x")])), Err(crate::PptError::NotPpt)));
}

/// Damaged input never panics, loops or allocates without bound: every 4-byte word of the
/// document stream set to hostile values, and truncations of it.
#[test]
fn hostile_documents_never_panic() {
    let (cu, doc, pics) = streams(0xE391_C05F);
    for at in (0..doc.len().saturating_sub(4)).step_by(3) {
        for v in [0u32, 1, 0x7FFF_FFFF, 0xFFFF_FFFF, 0x0000_FFFF, 0xF00F_000F] {
            let mut d = doc.clone();
            d[at..at + 4].copy_from_slice(&v.to_le_bytes());
            let f = crate::cfb::build(&[("Current User", &cu), ("PowerPoint Document", &d), ("Pictures", &pics)]);
            let _ = crate::import(&f);
        }
    }
    for cut in (0..doc.len()).step_by(7) {
        let f = crate::cfb::build(&[("Current User", &cu), ("PowerPoint Document", &doc[..cut]), ("Pictures", &pics[..cut.min(pics.len())])]);
        let _ = crate::import(&f);
    }
}

/// File > Open on a `.ppt` gives an untitled-to-disk copy: Save asks where to save instead of
/// writing DeckCraft's own format under the `.ppt` name.
#[test]
fn the_app_opens_a_ppt_and_save_asks_for_a_new_name() {
    let dir = std::env::temp_dir().join(format!("deckcraft-ppt-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Lecture.ppt");
    std::fs::write(&path, file()).unwrap();
    let mut s = deckcraft_engine::Session::new();
    let r = s.execute("file.open", &serde_json::json!({"path": path.to_string_lossy()})).unwrap();
    assert_eq!(r["slides"], 1);
    let st = s.doc().unwrap();
    assert_eq!(st.path, None);
    assert_eq!(st.title(), "Lecture");
    let saved = s.execute("file.save", &serde_json::json!({})).unwrap();
    assert_eq!(saved["needsPath"], true);
    // Saved as .pptx, it opens again with its slide.
    let out = dir.join("Lecture.pptx");
    s.execute("file.saveAs", &serde_json::json!({"path": out.to_string_lossy()})).unwrap();
    let back = deckcraft_engine::cmd::file::open_presentation("Lecture.pptx", &std::fs::read(&out).unwrap()).unwrap();
    assert_eq!(back.slides.len(), 1);
    assert_eq!(back.slides[0].shapes[0].text.as_ref().unwrap().text(), "Hello\nWorld");
    std::fs::remove_dir_all(&dir).ok();

    // Password-protected: the same message as for a .pptx.
    let err = deckcraft_engine::cmd::file::open_presentation("Locked.ppt", &file_with(0xF3D1_C4DF)).unwrap_err().to_string();
    assert!(err.contains("Locked.ppt is password-protected"), "{err}");
}

/// A slide shape that inherits from a master shape (`hspMaster`) takes it from its own master.
/// Master shapes used to be remembered by shape id alone, so a title master reusing the main
/// master's shape id (here 1026, red instead of the scheme's green) replaced it for every slide.
#[test]
fn a_master_shape_id_is_looked_up_in_the_slides_own_master() {
    let red = container(
        rt::SP_CONTAINER,
        0,
        &[fsp(1, 1026, 0xA00), fopt(&[(prop::FILL_COLOR, 0x0000_00FF), (prop::FILL_BOOLS, 0x0010_0010)]), anchor(0, 0, 100, 100)],
    );
    let title_master = container(rt::SLIDE, 0, &[slide_atom(0, MASTER_ID, 0x7), drawing(None, &[red])]);
    let inheriting = container(rt::SP_CONTAINER, 0, &[fsp(1, 2049, 0xA00), fopt(&[(prop::HSP_MASTER, 1026)]), anchor(0, 0, 100, 100)]);
    let slide = container(rt::SLIDE, 0, &[slide_atom(1, MASTER_ID, 0x7), drawing(None, &[inheriting])]);
    let (cu, doc, pics) = streams_of(0xE391_C05F, 1, slide, Some(title_master));
    let p = crate::import(&crate::cfb::build(&[("Current User", &cu), ("PowerPoint Document", &doc), ("Pictures", &pics)])).unwrap();
    assert_eq!(p.slides[0].shapes[0].fill, Some(Fill::solid(deckcraft_model::ColorRef::rgb(Rgba::rgb(0, 0xCC, 0)))));
}

/// A run's shadow bit (TextCFException fontStyle bit 4) gives the run a shadow in the colour
/// scheme's shadow colour (grey in the test scheme). It used to be read and then dropped.
#[test]
fn a_shadowed_run_keeps_its_shadow() {
    let mut style = vec![];
    style.extend_from_slice(&7u32.to_le_bytes());
    style.extend_from_slice(&0u16.to_le_bytes());
    style.extend_from_slice(&pf_bytes(0, false));
    for (n, shadow) in [(3u32, true), (4, false)] {
        style.extend_from_slice(&n.to_le_bytes());
        style.extend_from_slice(&0x10u32.to_le_bytes()); // mask: shadow
        style.extend_from_slice(&(if shadow { 0x10u16 } else { 0 }).to_le_bytes());
    }
    let tb = container(
        rt::SP_CONTAINER,
        0,
        &[fsp(202, 2049, 0xA00), anchor(0, 0, 1000, 1000), text_box(4, "Hi you", &[atom(rt::STYLE_TEXT_PROP, 0, &style)])],
    );
    let slide = container(rt::SLIDE, 0, &[slide_atom(1, MASTER_ID, 0x7), drawing(None, &[tb])]);
    let (cu, doc, pics) = streams_of(0xE391_C05F, 1, slide, None);
    let p = crate::import(&crate::cfb::build(&[("Current User", &cu), ("PowerPoint Document", &doc), ("Pictures", &pics)])).unwrap();
    let runs = &p.slides[0].shapes[0].text.as_ref().unwrap().paragraphs[0].runs;
    assert_eq!(runs[0].text, "Hi ");
    let shadow = runs[0].props.shadow.as_ref().expect("the first run is shadowed");
    assert_eq!(shadow.color, deckcraft_model::ColorRef::rgb(Rgba::rgb(0x80, 0x80, 0x80)));
    assert!(runs[1].props.shadow.is_none());
}

/// `tests/fixtures/old-talk.pps`: a one-slide `.pps` built here from records, for tests in other
/// crates that need real 97–2003 bytes (`ui-egui`'s show-on-open test). Run this test with
/// `DECKCRAFT_WRITE_PPT_FIXTURE=1` to rebuild the file after changing the builders.
#[test]
fn the_pps_fixture_is_a_built_presentation() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/old-talk.pps");
    if std::env::var_os("DECKCRAFT_WRITE_PPT_FIXTURE").is_some() {
        let title =
            container(rt::SP_CONTAINER, 0, &[fsp(1, 2049, 0xA00), anchor(400, 500, 5260, 1200), placeholder(0x0D), text_box(0, "Old talk", &[])]);
        let slide = container(rt::SLIDE, 0, &[slide_atom(1, MASTER_ID, 0x7), drawing(None, &[title])]);
        let (cu, doc, pics) = streams_of(0xE391_C05F, 1, slide, None);
        std::fs::write(path, crate::cfb::build(&[("Current User", &cu), ("PowerPoint Document", &doc), ("Pictures", &pics)])).unwrap();
    }
    let p = crate::import(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(p.slides.len(), 1);
    assert!(!p.slides[0].hidden);
    let title = p.slides[0].shapes[0].text.as_ref().unwrap();
    assert_eq!(title.paragraphs[0].runs[0].text, "Old talk");
}

/// A placeholder whose client text box holds only an `OutlineTextRefAtom` takes its text and
/// formatting from that block of the slide list ([MS-PPT] OfficeArtClientTextbox allows the
/// reference alone). A text box that also has a header but no characters falls back the same way.
#[test]
fn placeholder_text_can_come_from_the_slide_list() {
    let mut style = vec![];
    style.extend_from_slice(&7u32.to_le_bytes()); // the text and its closing paragraph mark
    style.extend_from_slice(&0u16.to_le_bytes());
    style.extend_from_slice(&pf_bytes(1, false));
    for (n, bold) in [(2u32, true), (5, false)] {
        style.extend_from_slice(&n.to_le_bytes());
        style.extend_from_slice(&cf_bytes(bold, 0, 40, [0x12, 0x34, 0x56]));
    }
    let outline = [
        atom(rt::TEXT_HEADER, 0, &0u32.to_le_bytes()),
        atom(rt::TEXT_CHARS, 0, &utf16("Hi all")),
        atom(rt::STYLE_TEXT_PROP, 0, &style),
        atom(rt::TEXT_HEADER, 0, &1u32.to_le_bytes()),
        atom(rt::TEXT_CHARS, 0, &utf16("Second block")),
    ];
    let reference = |n: u32| atom(rt::OUTLINE_TEXT_REF, 0, &n.to_le_bytes());
    let only_ref = container(
        rt::SP_CONTAINER,
        0,
        &[fsp(1, 2049, 0xA00), anchor(400, 500, 5260, 1200), placeholder(0x0D), container(rt::CLIENT_TEXTBOX, 0, &[reference(0)])],
    );
    let header_and_ref = container(
        rt::SP_CONTAINER,
        0,
        &[
            fsp(1, 2050, 0xA00),
            anchor(1300, 500, 5260, 3000),
            placeholder(0x0E),
            container(rt::CLIENT_TEXTBOX, 0, &[atom(rt::TEXT_HEADER, 0, &1u32.to_le_bytes()), reference(1)]),
        ],
    );
    let slide = container(rt::SLIDE, 0, &[slide_atom(1, MASTER_ID, 0x7), drawing(None, &[only_ref, header_and_ref])]);
    let (cu, doc, pics) = streams_with_outline(0xE391_C05F, 1, slide, None, &outline);
    let p = crate::import(&crate::cfb::build(&[("Current User", &cu), ("PowerPoint Document", &doc), ("Pictures", &pics)])).unwrap();
    let shapes = &p.slides[0].shapes;
    let title = shapes[0].text.as_ref().expect("the title has the outline text");
    let runs = &title.paragraphs[0].runs;
    assert_eq!((runs[0].text.as_str(), runs[0].props.bold), ("Hi", Some(true)));
    assert_eq!((runs[1].text.as_str(), runs[1].props.bold), (" all", Some(false)));
    assert_eq!(runs[0].props.size, Some(40.0));
    assert_eq!(title.paragraphs[0].props.align, Some(Align::Center));
    let body = shapes[1].text.as_ref().expect("the body has the second block");
    assert_eq!(body.paragraphs[0].runs[0].text, "Second block");
}

/// The newest edit wins: a later edit's persist directory that gives the slide's persist id a new
/// slide replaces the old one.
#[test]
fn a_later_edit_replaces_a_slide() {
    let (_, mut stream, pics) = streams(0xE391_C05F);
    let first_edit = stream.len() as u32 - 36; // the test document's UserEditAtom (8 + 28 bytes)
    let title = container(rt::SP_CONTAINER, 0, &[fsp(1, 2049, 0xA00), anchor(400, 500, 5260, 1200), placeholder(0x0D), text_box(0, "Edited", &[])]);
    let slide_at = stream.len() as u32;
    stream.extend_from_slice(&container(rt::SLIDE, 0, &[slide_atom(1, MASTER_ID, 0x7), drawing(None, &[title])]));
    // Persist id 3 (the slide) only.
    let dir_at = stream.len() as u32;
    stream.extend_from_slice(&atom(rt::PERSIST_DIRECTORY, 0, &le32(&[3 | (1 << 20), slide_at])));
    let edit_at = stream.len() as u32;
    let mut edit = le32(&[0, 0x0300_03F4, first_edit, dir_at, 1, 5]);
    edit.extend_from_slice(&[0; 4]);
    stream.extend_from_slice(&atom(rt::USER_EDIT, 0, &edit));
    let cu = atom(rt::CURRENT_USER, 0, &le32(&[0x14, 0xE391_C05F, edit_at, 0, 0]));
    let p = crate::import(&crate::cfb::build(&[("Current User", &cu), ("PowerPoint Document", &stream), ("Pictures", &pics)])).unwrap();
    assert_eq!(p.slides.len(), 1);
    assert_eq!(p.slides[0].shapes[0].text.as_ref().unwrap().paragraphs[0].runs[0].text, "Edited");
    // The master, from the first edit's directory, is still there.
    assert_eq!(p.masters.len(), 1);
}

/// An edit whose "previous edit" points back at itself cuts the older edits off the chain, and
/// with them the document, master and notes (#1137 review: such a file opened as an empty deck).
/// Every edit in the stream is read instead, the newest still winning.
#[test]
fn a_broken_edit_chain_is_recovered_from_every_edit() {
    let (_, mut stream, pics) = streams(0xE391_C05F);
    let title = container(rt::SP_CONTAINER, 0, &[fsp(1, 2049, 0xA00), anchor(400, 500, 5260, 1200), placeholder(0x0D), text_box(0, "Edited", &[])]);
    let slide_at = stream.len() as u32;
    stream.extend_from_slice(&container(rt::SLIDE, 0, &[slide_atom(1, MASTER_ID, 0x7), drawing(None, &[title])]));
    let dir_at = stream.len() as u32;
    stream.extend_from_slice(&atom(rt::PERSIST_DIRECTORY, 0, &le32(&[3 | (1 << 20), slide_at])));
    let edit_at = stream.len() as u32;
    let mut edit = le32(&[0, 0x0300_03F4, edit_at, dir_at, 1, 5]);
    edit.extend_from_slice(&[0; 4]);
    stream.extend_from_slice(&atom(rt::USER_EDIT, 0, &edit));
    let cu = atom(rt::CURRENT_USER, 0, &le32(&[0x14, 0xE391_C05F, edit_at, 0, 0]));
    let (p, lost) =
        crate::import_checked(&crate::cfb::build(&[("Current User", &cu), ("PowerPoint Document", &stream), ("Pictures", &pics)])).unwrap();
    assert_eq!(p.slides.len(), 1);
    assert_eq!(p.slides[0].shapes[0].text.as_ref().unwrap().paragraphs[0].runs[0].text, "Edited");
    assert_eq!(p.masters.len(), 1);
    assert!(lost.is_empty(), "{lost:?}");
}

/// A slide the list names but whose object is gone is reported as lost, so the app and the CLI
/// say so instead of opening a deck that silently misses it.
#[test]
fn a_slide_without_its_object_is_reported_lost() {
    let (cu, mut stream, pics) = streams(0xE391_C05F);
    // The persist directory (ids 1–4: document, master, slide, notes) ends just before the
    // 36-byte edit; point the slide's entry past the end of the stream.
    let slide_entry = stream.len() - 36 - 8;
    stream[slide_entry..slide_entry + 4].copy_from_slice(&0xFFFF_FFF0u32.to_le_bytes());
    let bytes = crate::cfb::build(&[("Current User", &cu), ("PowerPoint Document", &stream), ("Pictures", &pics)]);
    let (p, lost) = crate::import_checked(&bytes).unwrap();
    assert!(p.slides.is_empty());
    assert_eq!(lost, vec![format!("slide {SLIDE_ID}")]);

    let mut s = deckcraft_engine::Session::new();
    let data = deckcraft_engine::cmd::base64_encode(&bytes);
    let r = s.execute("file.openBytes", &serde_json::json!({"name": "Damaged.ppt", "data": data})).unwrap();
    assert_eq!(r["lostSlides"].as_array().map(Vec::len), Some(1));
    assert!(s.doc().unwrap().title().ends_with("(Repaired)"));
}

/// Two more signs of an encrypted file besides the Current User token: an edit record long enough
/// to hold `encryptSessionPersistIdRef`, and a `CryptSession` object in the persist directory.
#[test]
fn encryption_is_found_in_the_edit_and_the_persist_directory() {
    let open = |doc: &[u8], pics: &[u8]| {
        let cu = atom(rt::CURRENT_USER, 0, &le32(&[0x14, 0xE391_C05F, doc.len() as u32 - 36, 0, 0]));
        crate::import(&crate::cfb::build(&[("Current User", &cu), ("PowerPoint Document", doc), ("Pictures", pics)]))
    };
    let (_, stream, pics) = streams(0xE391_C05F);
    assert!(open(&stream, &pics).is_ok());
    // The edit record with a fifth reference: 28 bytes become 32. The Current User points at the
    // new last record, 40 bytes from the end.
    let mut long_edit = stream.clone();
    let edit_at = long_edit.len() - 36;
    long_edit.truncate(edit_at);
    let mut edit = le32(&[0, 0x0300_03F4, 0, 0, 1, 5]);
    edit[12..16].copy_from_slice(&stream[edit_at + 8 + 12..edit_at + 8 + 16]); // offsetPersistDirectory
    edit.extend_from_slice(&[0; 4]);
    edit.extend_from_slice(&6u32.to_le_bytes()); // encryptSessionPersistIdRef
    long_edit.extend_from_slice(&atom(rt::USER_EDIT, 0, &edit));
    let cu = atom(rt::CURRENT_USER, 0, &le32(&[0x14, 0xE391_C05F, edit_at as u32, 0, 0]));
    let r = crate::import(&crate::cfb::build(&[("Current User", &cu), ("PowerPoint Document", &long_edit), ("Pictures", &pics)]));
    assert!(matches!(r, Err(crate::PptError::Encrypted)), "{:?}", r.err());
    // A CryptSession container given a persist id by a later edit.
    let mut crypt = stream.clone();
    let first_edit = crypt.len() as u32 - 36;
    let session_at = crypt.len() as u32;
    crypt.extend_from_slice(&container(rt::CRYPT_SESSION, 0, &[atom(0x0FFF, 0, &[0; 8])]));
    let dir_at = crypt.len() as u32;
    crypt.extend_from_slice(&atom(rt::PERSIST_DIRECTORY, 0, &le32(&[9 | (1 << 20), session_at])));
    let mut edit = le32(&[0, 0x0300_03F4, first_edit, dir_at, 1, 9]);
    edit.extend_from_slice(&[0; 4]);
    crypt.extend_from_slice(&atom(rt::USER_EDIT, 0, &edit));
    assert!(matches!(open(&crypt, &pics), Err(crate::PptError::Encrypted)));
}

/// A colour scheme record whose fill colour (index 4) is `fill`, the rest as the test master's.
fn scheme_with_fill(fill: [u8; 3]) -> Vec<u8> {
    let mut colors: Vec<u8> = [0xFFFFFFu32, 0x000000, 0x808080, 0x000099, 0, 0x0000FF, 0x00FF00, 0xFF0000]
        .iter()
        .flat_map(|c| [(c >> 16) as u8, (c >> 8) as u8, *c as u8, 0])
        .collect();
    colors[16..19].copy_from_slice(&fill);
    atom(rt::COLOR_SCHEME, 1, &colors)
}

/// A shape filled with the scheme's fill colour.
fn scheme_filled(spid: u32) -> Vec<u8> {
    container(
        rt::SP_CONTAINER,
        0,
        &[fsp(1, spid, 0xA00), fopt(&[(prop::FILL_COLOR, 0x0800_0004), (prop::FILL_BOOLS, 0x0010_0010)]), anchor(0, 0, 100, 100)],
    )
}

/// A title master becomes a layout of its main master, with its own background and shapes, and
/// without the master's shapes when it doesn't follow them. A slide of the title master uses that
/// layout. A slide that follows nothing keeps its own background and scheme and hides the
/// master's shapes.
#[test]
fn title_masters_and_slides_that_dont_follow_the_master() {
    let title_master =
        container(rt::SLIDE, 0, &[slide_atom(0, MASTER_ID, 0x0), drawing(Some(solid_background(0x0000_FF00)), &[scheme_filled(3000)])]);
    let on_title = container(rt::SLIDE, 0, &[slide_atom(0, TITLE_MASTER_ID, 0x7), drawing(None, &[])]);
    let (cu, doc, pics) = streams_of(0xE391_C05F, 1, on_title, Some(title_master));
    let p = crate::import(&crate::cfb::build(&[("Current User", &cu), ("PowerPoint Document", &doc), ("Pictures", &pics)])).unwrap();
    let (_, layout) = p.layout(p.slides[0].layout).unwrap();
    assert_eq!(layout.name, "Title Master");
    assert_eq!(layout.background, Some(Background::Fill { fill: Fill::solid(deckcraft_model::ColorRef::rgb(Rgba::rgb(0, 0xFF, 0))) }));
    assert!(!layout.show_master_shapes);
    assert!(layout.shapes.iter().any(|sh| sh.ph.is_none()), "the title master's own shape");
    assert_eq!(p.slides[0].background, None, "the slide follows its master's background");

    let alone = container(
        rt::SLIDE,
        0,
        &[slide_atom(1, MASTER_ID, 0x0), scheme_with_fill([0x11, 0x22, 0xCC]), drawing(Some(solid_background(0x0000_00FF)), &[scheme_filled(2049)])],
    );
    let (cu, doc, pics) = streams_of(0xE391_C05F, 1, alone, None);
    let p = crate::import(&crate::cfb::build(&[("Current User", &cu), ("PowerPoint Document", &doc), ("Pictures", &pics)])).unwrap();
    let s = &p.slides[0];
    assert_eq!(s.background, Some(Background::Fill { fill: Fill::solid(deckcraft_model::ColorRef::rgb(Rgba::rgb(0xFF, 0, 0))) }));
    assert!(!s.show_master_shapes);
    assert_eq!(s.shapes[0].fill, Some(Fill::solid(deckcraft_model::ColorRef::rgb(Rgba::rgb(0x11, 0x22, 0xCC)))), "the slide's own scheme");
}

fn open_streams((cu, doc, pics): (Vec<u8>, Vec<u8>, Vec<u8>)) -> Presentation {
    crate::import(&crate::cfb::build(&[("Current User", &cu), ("PowerPoint Document", &doc), ("Pictures", &pics)])).unwrap()
}

/// A picture frame that says nothing about its fill or line draws neither (#1137 review): the
/// drawing defaults' fill would cover a picture's transparent parts, or an OLE chart's preview.
#[test]
fn a_picture_frame_has_no_fill_or_line_of_its_own() {
    let p = crate::import(&file()).unwrap();
    let picture = &p.slides[0].shapes[1];
    assert!(matches!(picture.kind, ShapeKind::Picture { .. }));
    assert_eq!(picture.fill, Some(Fill::None));
    assert_eq!(picture.line.as_ref().map(|l| l.fill.clone()), Some(Some(Fill::None)));
}

/// A picture fill whose blip is held in the shape's own `fillBlip` property (complex, with fBid),
/// as table cells with a picture have it (#1137 review), shows that picture.
#[test]
fn a_picture_held_in_the_fill_property_is_read() {
    let blip = atom(0xF01E, 0x6E0, &[&[0u8; 17][..], &png()].concat());
    let mut entries = vec![];
    for (id, op) in [(prop::FILL_TYPE, 3u32), (0xC000 | prop::FILL_BLIP, blip.len() as u32), (prop::FILL_BOOLS, 0x0010_0010)] {
        entries.extend_from_slice(&id.to_le_bytes());
        entries.extend_from_slice(&op.to_le_bytes());
    }
    entries.extend_from_slice(&blip);
    let cell = container(rt::SP_CONTAINER, 0, &[fsp(1, 2049, 0xA00), atom(rt::FOPT, 3, &entries), anchor(400, 500, 2000, 1200)]);
    let slide = container(rt::SLIDE, 0, &[slide_atom(1, MASTER_ID, 0x7), drawing(None, &[cell])]);
    let p = open_streams(streams_of(0xE391_C05F, 1, slide, None));
    let Some(Fill::Picture(fill)) = &p.slides[0].shapes[0].fill else { panic!("{:?}", p.slides[0].shapes[0].fill) };
    let media = p.media.iter().find(|m| m.id == fill.media).unwrap();
    assert!(media.data.starts_with(b"\x89PNG"));
}

/// The headers and footers the document sets for its slides (#1137 review: the date, footer and
/// slide number were missing) become the slide's footer placeholders, placed and styled as the
/// master's are on every layout.
#[test]
fn headers_and_footers_become_footer_placeholders() {
    let cstring = |instance: u16, s: &str| atom(rt::CSTRING, instance, &utf16(s));
    // fHasDate | fHasUserDate | fHasSlideNumber | fHasFooter. The footer string ends in a NUL, as
    // some writers add one: the text stops there.
    let flags: u16 = 0x01 | 0x04 | 0x08 | 0x20;
    let hf = container(
        rt::HEADERS_FOOTERS,
        3,
        &[
            atom(rt::HEADERS_FOOTERS_ATOM, 0, &[&0u16.to_le_bytes()[..], &flags.to_le_bytes()].concat()),
            cstring(0, "26 May 2004"),
            cstring(2, "Workshop\0"),
        ],
    );
    // The master's slide number placeholder: bottom right, right-aligned 10 pt text.
    let mut style = vec![];
    style.extend_from_slice(&2u32.to_le_bytes());
    style.extend_from_slice(&0u16.to_le_bytes());
    style.extend_from_slice(&pf_bytes(2, false));
    style.extend_from_slice(&2u32.to_le_bytes());
    style.extend_from_slice(&cf_bytes(false, 0, 10, [1, 2, 3]));
    let number = container(
        rt::SP_CONTAINER,
        0,
        &[fsp(1, 1030, 0xA00), anchor(4000, 5000, 5700, 4300), placeholder(0x08), text_box(4, "*", &[atom(rt::STYLE_TEXT_PROP, 0, &style)])],
    );
    let p = open_streams(streams_with_document(0xE391_C05F, 1, master_with(&[number]), slide(), None, &[], &[hf]));
    let shapes = &p.slides[0].shapes;
    let of = |k: PhType| shapes.iter().find(|s| s.ph_type() == Some(k)).unwrap_or_else(|| panic!("no {k:?}"));
    assert_eq!(of(PhType::Date).text.as_ref().unwrap().text(), "26 May 2004");
    assert_eq!(of(PhType::Footer).text.as_ref().unwrap().text(), "Workshop");
    let runs = &of(PhType::SlideNum).text.as_ref().unwrap().paragraphs[0].runs;
    assert!(matches!(&runs[0].kind, RunKind::Field { field } if field == "slidenum"));
    assert!(p.header_footer.slide_number && p.header_footer.footer && p.header_footer.date);
    // Every layout's slide number sits where the master's does, with its look.
    let master = &p.masters[0];
    for l in &master.layouts {
        if let Some(n) = l.shapes.iter().find(|s| s.ph_type() == Some(PhType::SlideNum)) {
            let x = n.xfrm.unwrap();
            assert_eq!((x.x, x.y), (5000.0 / 8.0, 4000.0 / 8.0), "{}", l.name);
            let level = n.text.as_ref().unwrap().list_style.level(0).unwrap();
            assert_eq!((level.para.align, level.run.size), (Some(Align::Right), Some(10.0)));
        }
    }
}

/// Numbered paragraphs (#1137 review: drawn with the bullet character) take their numbering from
/// the document's `___PPT9` tag: the slide's outline block of that text type, and the entry the
/// run's `pp9rt` names. The tag's name ends in a NUL here, as some writers add one.
#[test]
fn outline_numbering_from_the_ppt9_tag() {
    // Entry 0: nothing. Entry 1: numbered, "1." (scheme 3), from 4.
    let mut prop9 = vec![0u8; 12];
    prop9.extend_from_slice(&0x0300_0000u32.to_le_bytes());
    prop9.extend_from_slice(&1u16.to_le_bytes());
    prop9.extend_from_slice(&3u16.to_le_bytes());
    prop9.extend_from_slice(&4i16.to_le_bytes());
    prop9.extend_from_slice(&[0; 8]);
    let tag_data = [atom(rt::OUTLINE_TEXT_PROPS_HEADER, 1, &le32(&[SLIDE_ID, 1])), atom(rt::STYLE_TEXT_PROP9, 0, &prop9)];
    let tag = container(
        rt::PROG_BINARY_TAG,
        0,
        &[atom(rt::CSTRING, 0, &utf16("___PPT9\0")), atom(rt::BINARY_TAG_DATA, 0, &container(rt::OUTLINE_TEXT_PROPS9, 0, &tag_data))],
    );
    let list = container(rt::LIST, 0, &[container(rt::PROG_TAGS, 0, &[tag])]);
    // Two bulleted paragraphs: the second's run names entry 1 (pp9rt in fontStyle bits 10–13).
    let pp9rt = |i: u16| [&0x0000_0400u32.to_le_bytes()[..], &(i << 10).to_le_bytes()].concat();
    let mut style = vec![];
    style.extend_from_slice(&8u32.to_le_bytes());
    style.extend_from_slice(&0u16.to_le_bytes());
    style.extend_from_slice(&pf_bytes(0, true));
    for (n, i) in [(4u32, 0u16), (4, 1)] {
        style.extend_from_slice(&n.to_le_bytes());
        style.extend_from_slice(&pp9rt(i));
    }
    let outline = [atom(rt::TEXT_HEADER, 0, &1u32.to_le_bytes()), atom(rt::TEXT_CHARS, 0, &utf16("One\rTwo")), atom(rt::STYLE_TEXT_PROP, 0, &style)];
    let body = container(
        rt::SP_CONTAINER,
        0,
        &[
            fsp(1, 2049, 0xA00),
            anchor(1300, 500, 5260, 3000),
            placeholder(0x0E),
            container(rt::CLIENT_TEXTBOX, 0, &[atom(rt::OUTLINE_TEXT_REF, 0, &0u32.to_le_bytes())]),
        ],
    );
    let slide = container(rt::SLIDE, 0, &[slide_atom(1, MASTER_ID, 0x7), drawing(None, &[body])]);
    let p = open_streams(streams_with_document(0xE391_C05F, 1, master(), slide, None, &outline, &[list]));
    let paras = &p.slides[0].shapes[0].text.as_ref().unwrap().paragraphs;
    assert!(matches!(paras[0].props.bullet, Some(Bullet::Char { .. })), "{:?}", paras[0].props.bullet);
    assert_eq!(paras[1].props.bullet, Some(Bullet::AutoNum { scheme: "arabicPeriod".into(), start_at: 4 }));
}

/// A slide of the test document holding `shapes`, imported with `extra` records in its document.
fn slide_of(shapes: &[Vec<u8>], extra: &[Vec<u8>]) -> Slide {
    let slide = container(rt::SLIDE, 0, &[slide_atom(1, MASTER_ID, 0x7), drawing(None, shapes)]);
    let p = open_streams(streams_with_document(0xE391_C05F, 1, master(), slide, None, &[], extra));
    p.slides[0].as_ref().clone()
}

/// `fopt` with complex values after the simple ones.
fn fopt_with(entries: &[(u16, u32)], complex: &[(u16, Vec<u8>)]) -> Vec<u8> {
    let all: Vec<(u16, u32)> = entries.iter().copied().chain(complex.iter().map(|(id, v)| (0x8000 | id, v.len() as u32))).collect();
    let mut b: Vec<u8> = all.iter().flat_map(|(id, op)| [&id.to_le_bytes()[..], &op.to_le_bytes()].concat()).collect();
    b.extend(complex.iter().flat_map(|(_, v)| v.clone()));
    atom(rt::FOPT, all.len() as u16, &b)
}

/// The drawing group's own properties are those of new shapes: a shape already there that says no
/// colour is white, and one that doesn't say it keeps its text on one line wraps it.
#[test]
fn a_shape_does_not_take_the_look_of_new_shapes() {
    let group = container(
        rt::DRAWING_GROUP,
        0,
        &[container(rt::DGG_CONTAINER, 0, &[fopt(&[(prop::FILL_COLOR, 0x0000_00FF), (prop::WRAP_TEXT, 2), (prop::LINE_BOOLS, 0x0008_0000)])])],
    );
    let shape = container(rt::SP_CONTAINER, 0, &[fsp(1, 2049, 0xA00), anchor(400, 500, 2000, 1200), text_box(4, "Text", &[])]);
    let slide = container(rt::SLIDE, 0, &[slide_atom(1, MASTER_ID, 0x7), drawing(None, &[shape])]);
    let p = open_streams(streams_with_first(&group, master(), slide));
    let s = &p.slides[0].shapes[0];
    assert_eq!(s.fill, Some(Fill::solid(deckcraft_model::ColorRef::rgb(Rgba::rgb(0xFF, 0xFF, 0xFF)))));
    assert_ne!(s.line.as_ref().unwrap().fill, Some(Fill::None));
    assert_eq!(s.text.as_ref().unwrap().body.wrap, Some(true));
}

/// Text in no placeholder has the document's style for it, not its master's.
#[test]
fn loose_text_has_the_documents_style() {
    let style = |size: u16| master_style(4, &pf_bytes(0, false), &cf_bytes(false, 0, size, [0, 0, 0]));
    let environment = container(rt::ENVIRONMENT, 0, &[style(20)]);
    let mut m = master();
    m.splice(8..8, style(12));
    let len = (m.len() - 8) as u32;
    m[4..8].copy_from_slice(&len.to_le_bytes());
    let boxed = container(rt::SP_CONTAINER, 0, &[fsp(202, 2049, 0xA00), anchor(400, 500, 2000, 1200), text_box(4, "Text", &[])]);
    let slide = container(rt::SLIDE, 0, &[slide_atom(1, MASTER_ID, 0x7), drawing(None, &[boxed])]);
    let size = |first: &[u8]| {
        let p = open_streams(streams_with_first(first, m.clone(), slide.clone()));
        p.slides[0].shapes[0].text.as_ref().unwrap().paragraphs[0].runs[0].props.size
    };
    assert_eq!(size(&environment), Some(20.0));
    assert_eq!(size(&[]), Some(12.0));
    // One of the document's that can't be read is none.
    assert_eq!(size(&container(rt::ENVIRONMENT, 0, &[atom(rt::TEXT_MASTER_STYLE, 4, &[5])])), Some(12.0));
}

fn interactive(hover: bool, action: u8, jump: u8, link: u32) -> Vec<u8> {
    let mut b = le32(&[0, link]);
    b.extend_from_slice(&[action, 0, jump, 0, 0, 0, 0, 0]);
    container(rt::INTERACTIVE_INFO, u16::from(hover), &[atom(rt::INTERACTIVE_INFO_ATOM, 0, &b)])
}

/// The links of a stretch of text and of a shape: to a page, a slide of the file, the next slide.
#[test]
fn links_are_read() {
    let link = |id: u32, strings: &[(u16, &str)]| {
        let mut kids = vec![atom(rt::EX_HYPERLINK_ATOM, 0, &id.to_le_bytes())];
        kids.extend(strings.iter().map(|(i, s)| atom(rt::CSTRING, *i, &utf16(s))));
        container(rt::EX_HYPERLINK, 0, &kids)
    };
    let list = container(rt::EX_OBJ_LIST, 0, &[link(1, &[(0, "Site"), (1, "http://example.com/")]), link(2, &[(3, &format!("{SLIDE_ID},1,Intro"))])]);
    let span = |from: u32, to: u32| atom(rt::TEXT_INTERACTIVE_INFO, 0, &le32(&[from, to]));
    let text = text_box(4, "See this and that", &[interactive(false, 4, 0, 1), span(4, 8), interactive(false, 4, 0, 2), span(13, 17)]);
    let boxed = container(rt::SP_CONTAINER, 0, &[fsp(202, 2049, 0xA00), anchor(400, 500, 2000, 1200), text]);
    let button = container(
        rt::SP_CONTAINER,
        0,
        &[
            fsp(1, 2050, 0xA00),
            anchor(400, 500, 2000, 1200),
            container(rt::CLIENT_DATA, 0, &[interactive(false, 3, 1, 0), interactive(true, 4, 0, 1)]),
        ],
    );
    let s = slide_of(&[boxed, button], &[list]);
    let action = |l: &Option<Hyperlink>| l.as_ref().map(|l| l.action.clone());
    let url = Action::Url { url: "http://example.com/".into() };
    let runs = &s.shapes[0].text.as_ref().unwrap().paragraphs[0].runs;
    let linked: Vec<_> = runs.iter().map(|r| (r.text.as_str(), action(&r.props.link))).collect();
    assert_eq!(linked, [("See ", None), ("this", Some(url.clone())), (" and ", None), ("that", Some(Action::Slide { slide: s.id }))]);
    assert_eq!((action(&s.shapes[1].click), action(&s.shapes[1].hover)), (Some(Action::NextSlide), Some(url)));
}

/// A picture is drawn as bright, as contrasted and as transparent as its shape says.
#[test]
fn a_pictures_corrections_are_read() {
    let picture = |props: &[(u16, u32)]| {
        let all = [&[(prop::PIB, 1)], props].concat();
        let shape = container(rt::SP_CONTAINER, 0, &[fsp(75, 2050, 0xA00), fopt(&all), anchor(1600, 800, 2400, 2400)]);
        match &slide_of(&[shape], &[]).shapes[0].kind {
            ShapeKind::Picture { fill } => fill.adjust.clone(),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(picture(&[]), Default::default());
    // Washed out: the gain falls to three tenths, the brightness rises by 0.35 of a half.
    let washed = picture(&[(prop::PICTURE_CONTRAST, 0x4CCD), (prop::PICTURE_BRIGHTNESS, 0x599A), (prop::PICTURE_TRANSPARENT, 0x00FF_FFFF)]);
    assert!(washed.brightness > 0.0 && washed.contrast < 0.0, "{washed:?}");
    assert_eq!(washed.clear_color, Some(Rgba::rgb(255, 255, 255)));
    for gain in [2u16, 10, 100] {
        let contrast = picture(&[(prop::PICTURE_CONTRAST, u32::from(gain) << 16)]).contrast;
        assert!((1.0 / (1.0 - 0.99 * contrast) - f64::from(gain)).abs() < 1e-6, "{gain}: {contrast}");
    }
}

/// WordArt keeps its text in the shape's properties: it is written over the box, in the shape's fill.
#[test]
fn word_art_shows_its_text() {
    let art_with = |shape_type: u16, bools: u32, font: &str| {
        let props = fopt_with(
            &[(prop::FILL_COLOR, 0x0000_00FF), (prop::WORD_ART_BOOLS, bools)],
            &[(prop::WORD_ART_TEXT, utf16("Hello\0")), (prop::WORD_ART_FONT, utf16(font))],
        );
        let shape = container(rt::SP_CONTAINER, 0, &[fsp(shape_type, 2050, 0xA00), props, anchor(1600, 800, 2400, 2400)]);
        slide_of(&[shape], &[]).shapes[0].clone()
    };
    let art = |shape_type| art_with(shape_type, 0x4000_4000, "Arial\0");
    let s = art(144);
    let text = s.text.as_ref().unwrap();
    assert_eq!(text.text(), "Hello");
    let run = &text.paragraphs[0].runs[0].props;
    assert_eq!(run.fill, Some(Fill::solid(deckcraft_model::ColorRef::rgb(Rgba::rgb(0xFF, 0, 0)))));
    assert_eq!(run.font.as_deref(), Some("Arial"));
    assert_eq!(s.fill, Some(Fill::None));
    assert_ne!(text.body.warp, art(136).text.as_ref().unwrap().body.warp, "an arch isn't straight");
    let long = art_with(144, 0x4000_4000, &"A".repeat(5000)).text.unwrap();
    assert_eq!(long.paragraphs[0].runs[0].props.font, None);
    // fGtext is off: an ordinary shape that keeps the text it had.
    let plain = art_with(144, 0x4000_0000, "Arial\0");
    assert!(plain.text.is_none() && plain.fill != Some(Fill::None));
}

/// Text turned by a quarter runs down the page; turned twice more, back up it.
#[test]
fn text_direction_is_read() {
    let vert = |props: &[(u16, u32)]| {
        let shape = container(rt::SP_CONTAINER, 0, &[fsp(1, 2050, 0xA00), fopt(props), anchor(1600, 800, 2400, 2400), text_box(4, "Text", &[])]);
        slide_of(&[shape], &[]).shapes[0].text.as_ref().unwrap().body.vert
    };
    assert_eq!(vert(&[]), None);
    assert_eq!(vert(&[(prop::TEXT_FLOW, 4)]), Some(TextDir::Vertical));
    for across in [2, 3, 5] {
        assert_eq!(vert(&[(prop::TEXT_FLOW, across)]), None, "{across}");
    }
    assert_eq!(vert(&[(prop::TEXT_FLOW, 1)]), Some(TextDir::Vertical));
    assert_eq!(vert(&[(prop::TEXT_FLOW, 1), (prop::TEXT_DIRECTION, 2)]), Some(TextDir::Vertical270));
}

/// A colour given as another of the shape's, darker or lighter.
#[test]
fn a_colour_made_from_another_is_read() {
    let back = |how: u32| {
        let props = fopt(&[(prop::FILL_TYPE, 7), (prop::FILL_COLOR, 0x0040_80C0), (prop::FILL_BACK_COLOR, how), (prop::FILL_FOCUS, 100)]);
        let shape = container(rt::SP_CONTAINER, 0, &[fsp(1, 2050, 0xA00), props, anchor(1600, 800, 2400, 2400)]);
        let Some(Fill::Gradient(g)) = slide_of(&[shape], &[]).shapes[0].fill.clone() else { panic!("no gradient") };
        match g.stops[1].color.base {
            deckcraft_model::style::ColorBase::Rgb { rgb } => rgb,
            ref other => panic!("{other:?}"),
        }
    };
    let (same, dark, light) = (back(0x1000_00F0), back(0x1080_01F0), back(0x1080_02F0));
    assert_eq!(same, Rgba::rgb(0xC0, 0x80, 0x40));
    assert!(dark.r < same.r && same.r < light.r);
    // Grey; turned over; its high bits turned over.
    let grey = back(0x1000_80F0);
    assert!(grey.r == grey.g && grey.g == grey.b && (0x80..0xA0).contains(&grey.r), "{grey:?}");
    assert_eq!(back(0x1000_20F0), Rgba::rgb(0x3F, 0x7F, 0xBF));
    assert_eq!(back(0x1000_40F0), Rgba::rgb(0x40, 0x00, 0xC0));
    // The colours the shape doesn't say: of its line and of its shadow.
    assert_eq!((back(0x1000_00F2), back(0x1000_00F3)), (Rgba::BLACK, Rgba::rgb(0x80, 0x80, 0x80)));
}

/// A colour made from a fill that the shape doesn't say is made from white.
#[test]
fn a_colour_made_from_the_usual_fill_is_read() {
    let props = fopt(&[(prop::LINE_COLOR, 0x1080_01F0), (prop::LINE_BOOLS, 0x0008_0008)]);
    let shape = container(rt::SP_CONTAINER, 0, &[fsp(1, 2050, 0xA00), props, anchor(1600, 800, 2400, 2400)]);
    let line = slide_of(&[shape], &[]).shapes[0].line.clone().unwrap();
    assert_eq!(line.fill, Some(Fill::solid(deckcraft_model::ColorRef::rgb(Rgba::rgb(0x80, 0x80, 0x80)))));
}

/// A slide with a footer of no words shows the ones the master's footer has.
#[test]
fn a_footer_kept_in_the_master_is_shown() {
    let flags: u16 = 0x20;
    let hf = container(rt::HEADERS_FOOTERS, 3, &[atom(rt::HEADERS_FOOTERS_ATOM, 0, &[&0u16.to_le_bytes()[..], &flags.to_le_bytes()].concat())]);
    let footer = |text: &str, fields: &[u32]| {
        let fields: Vec<_> = fields.iter().map(|at| atom(rt::FOOTER_MC, 0, &at.to_le_bytes())).collect();
        let shape =
            container(rt::SP_CONTAINER, 0, &[fsp(1, 1030, 0xA00), anchor(4000, 500, 2700, 4300), placeholder(0x09), text_box(4, text, &fields)]);
        let p = open_streams(streams_with_document(0xE391_C05F, 1, master_with(&[shape]), slide(), None, &[], std::slice::from_ref(&hf)));
        p.slides[0].shapes.iter().find(|s| s.ph_type() == Some(PhType::Footer)).map(|s| s.text.as_ref().unwrap().text())
    };
    assert_eq!(footer("*Housing Strategy", &[0]).as_deref(), Some("Housing Strategy"));
    assert_eq!(footer("*", &[0]), None);
    assert_eq!(footer("Housing Strategy", &[]).as_deref(), Some("Housing Strategy"));
    // An asterisk that isn't a field is one.
    assert_eq!(footer("Prices * 2*", &[10, 99]).as_deref(), Some("Prices * 2"));
}

/// The footer a slide gives goes in its places of the master's, unless that makes one too long.
#[test]
fn a_slides_footer_goes_where_the_masters_says() {
    let hf = |text: &str| {
        let atoms = [atom(rt::HEADERS_FOOTERS_ATOM, 0, &[0, 0, 0x20, 0]), atom(rt::CSTRING, 2, &utf16(text))];
        container(rt::HEADERS_FOOTERS, 3, &atoms)
    };
    let footer = |own: &str, master: &str, fields: u32| {
        let fields: Vec<_> = (0..fields).map(|at| atom(rt::FOOTER_MC, 0, &at.to_le_bytes())).collect();
        let shape =
            container(rt::SP_CONTAINER, 0, &[fsp(1, 1030, 0xA00), anchor(4000, 500, 2700, 4300), placeholder(0x09), text_box(4, master, &fields)]);
        let p = open_streams(streams_with_document(0xE391_C05F, 1, master_with(&[shape]), slide(), None, &[], &[hf(own)]));
        p.slides[0].shapes.iter().find(|s| s.ph_type() == Some(PhType::Footer)).unwrap().text.as_ref().unwrap().text()
    };
    assert_eq!(footer("Ours", "* * page", 1), "Ours * page");
    assert_eq!(footer(&"x".repeat(100), &"*".repeat(1000), 1000), "x".repeat(100));
}

/// Text in a box of its own keeps its automatic numbers in the shape's data, not the slide list's.
#[test]
fn a_text_boxs_own_numbering_is_read() {
    let mut prop9 = 0x0300_0000u32.to_le_bytes().to_vec();
    prop9.extend_from_slice(&1u16.to_le_bytes());
    prop9.extend_from_slice(&3u16.to_le_bytes());
    prop9.extend_from_slice(&4i16.to_le_bytes());
    prop9.extend_from_slice(&[0; 8]);
    let tag = [atom(rt::CSTRING, 0, &utf16("___PPT9")), atom(rt::BINARY_TAG_DATA, 0, &atom(rt::STYLE_TEXT_PROP9, 0, &prop9))];
    let data = container(rt::CLIENT_DATA, 0, &[container(rt::PROG_TAGS, 0, &[container(rt::PROG_BINARY_TAG, 0, &tag)])]);
    let mut style = vec![];
    style.extend_from_slice(&4u32.to_le_bytes());
    style.extend_from_slice(&0u16.to_le_bytes());
    style.extend_from_slice(&pf_bytes(0, true));
    style.extend_from_slice(&4u32.to_le_bytes());
    // The run names entry 0 (pp9rt in fontStyle bits 10–13).
    style.extend_from_slice(&[0, 4, 0, 0, 0, 0]);
    let text = text_box(4, "One", &[atom(rt::STYLE_TEXT_PROP, 0, &style)]);
    let shape = container(rt::SP_CONTAINER, 0, &[fsp(202, 2050, 0xA00), anchor(1600, 800, 2400, 2400), data, text]);
    let bullet = slide_of(&[shape], &[]).shapes[0].text.as_ref().unwrap().paragraphs[0].props.bullet.clone();
    assert_eq!(bullet, Some(Bullet::AutoNum { scheme: "arabicPeriod".into(), start_at: 4 }));
}

/// A slide with a colour scheme of its own that follows its master's background has it in its own
/// colours.
#[test]
fn a_masters_background_takes_the_slides_colours() {
    let background =
        container(rt::SP_CONTAINER, 0, &[fsp(1, 1025, 0xC00), fopt(&[(prop::FILL_COLOR, 0x0800_0004), (prop::FILL_BOOLS, 0x0010_0010)])]);
    let mut m = master();
    let own = solid_background(0x0000_00FF);
    let at = m.windows(own.len()).position(|w| w == own).unwrap();
    assert_eq!(own.len(), background.len());
    m.splice(at..at + own.len(), background);
    let slide = |flags: u16| container(rt::SLIDE, 0, &[slide_atom(1, MASTER_ID, flags), scheme_with_fill([0x11, 0x22, 0xCC]), drawing(None, &[])]);
    let of = |flags: u16| open_streams(streams_with_first(&[], m.clone(), slide(flags))).slides[0].background.clone();
    // fMasterObjects, fMasterScheme, fMasterBackground.
    assert_eq!(of(0x7), None);
    let own = deckcraft_model::ColorRef::rgb(Rgba::rgb(0x11, 0x22, 0xCC));
    assert_eq!(of(0x5), Some(Background::Fill { fill: Fill::solid(own.clone()) }));
    // So does a title master with a scheme of its own.
    let titles = container(rt::SLIDE, 0, &[slide_atom(0, MASTER_ID, 0x5), scheme_with_fill([0x11, 0x22, 0xCC]), drawing(None, &[])]);
    let on_it = container(rt::SLIDE, 0, &[slide_atom(0, TITLE_MASTER_ID, 0x7), drawing(None, &[])]);
    let p = open_streams(streams_with_document(0xE391_C05F, 1, m.clone(), on_it, Some(titles), &[], &[]));
    let (_, layout) = p.layout(p.slides[0].layout).unwrap();
    assert_eq!(layout.background, Some(Background::Fill { fill: Fill::solid(own) }));
}

/// A margin far off the page is damage: the text stays in its box.
#[test]
fn a_ruler_with_impossible_margins_is_ignored() {
    // fLeftMargin1 to 5 and fIndent1.
    let mut ruler = 0x0000_01F8u32.to_le_bytes().to_vec();
    for v in [0xFE20u16, 0xFF28, 0x5D56, 0x7F38, 0x8058, 0x8178] {
        ruler.extend_from_slice(&v.to_le_bytes());
    }
    let shape = |extra: &[Vec<u8>]| {
        let shape = container(rt::SP_CONTAINER, 0, &[fsp(202, 2050, 0xA00), anchor(1600, 800, 2400, 2400), text_box(4, "Text", extra)]);
        slide_of(&[shape], &[]).shapes[0].text.as_ref().unwrap().paragraphs[0].props.clone()
    };
    assert_eq!(shape(&[atom(rt::TEXT_RULER, 0, &ruler)]), shape(&[]));
    // A level of its own that is fine stays, whatever the others have.
    let first = [&0x0000_0018u32.to_le_bytes()[..], &226u16.to_le_bytes(), &0x5D56u16.to_le_bytes()].concat();
    let alone = [&0x0000_0008u32.to_le_bytes()[..], &226u16.to_le_bytes()].concat();
    assert_ne!(shape(&[atom(rt::TEXT_RULER, 0, &first)]), shape(&[]));
    assert_eq!(shape(&[atom(rt::TEXT_RULER, 0, &first)]), shape(&[atom(rt::TEXT_RULER, 0, &alone)]));
    // Ten inches are fine on a wide slide.
    let wide = [&0x0000_0008u32.to_le_bytes()[..], &5760u16.to_le_bytes()].concat();
    assert_ne!(shape(&[atom(rt::TEXT_RULER, 0, &wide)]), shape(&[]));
}

/// A shape upside down keeps its text upright, which in the model takes turning the text back.
#[test]
fn text_of_a_shape_upside_down_is_upright() {
    let turned_with = |flags: u32, props: &[(u16, u32)]| {
        let shape = container(rt::SP_CONTAINER, 0, &[fsp(1, 2050, flags), fopt(props), anchor(1600, 800, 2400, 2400), text_box(4, "Text", &[])]);
        let s = slide_of(&[shape], &[]).shapes[0].clone();
        let body = s.text.unwrap().body;
        (s.xfrm.unwrap().flip_v, body.vert, body.rot)
    };
    let turned = |flags| turned_with(flags, &[]);
    assert_eq!(turned(0xA00), (false, None, None));
    assert_eq!(turned(0xA80), (true, None, Some(180.0)));
    // Lines down the page, turned by halves or not.
    assert_eq!(turned_with(0xA80, &[(prop::TEXT_FLOW, 1)]), (true, Some(TextDir::Vertical270), None));
    assert_eq!(turned_with(0xA80, &[(prop::TEXT_FLOW, 1), (prop::TEXT_DIRECTION, 2)]), (true, Some(TextDir::Vertical), None));
}

/// A group, and a shape of a master that points at a slide, which comes later in the file.
#[test]
fn groups_and_masters_have_their_links() {
    let click = |action, jump, link| container(rt::CLIENT_DATA, 0, &[interactive(false, action, jump, link)]);
    let leader = container(
        rt::SP_CONTAINER,
        0,
        &[atom(rt::FSPGR, 1, &le32(&[0, 0, 1000, 500])), fsp(0, 2050, 0x201), anchor(400, 500, 2000, 1200), click(3, 1, 0)],
    );
    let child = container(rt::SP_CONTAINER, 0, &[fsp(1, 2051, 0x2), atom(rt::CHILD_ANCHOR, 0, &le32(&[0, 0, 500, 500]))]);
    let group = container(rt::SPGR_CONTAINER, 0, &[leader, child]);
    let kids = [atom(rt::EX_HYPERLINK_ATOM, 0, &1u32.to_le_bytes()), atom(rt::CSTRING, 3, &utf16(&format!("{SLIDE_ID},1,Intro")))];
    let list = container(rt::EX_OBJ_LIST, 0, &[container(rt::EX_HYPERLINK, 0, &kids)]);
    let button = container(rt::SP_CONTAINER, 0, &[fsp(1, 1040, 0xA00), anchor(400, 500, 2000, 1200), click(4, 0, 1)]);
    let slide = container(rt::SLIDE, 0, &[slide_atom(1, MASTER_ID, 0x7), drawing(None, &[group])]);
    let p = open_streams(streams_with_document(0xE391_C05F, 1, master_with(&[button]), slide, None, &[], &[list]));
    let on_slide = &p.slides[0].shapes[0];
    assert!(matches!(on_slide.kind, ShapeKind::Group { .. }));
    assert_eq!(on_slide.click.as_ref().map(|l| l.action.clone()), Some(Action::NextSlide));
    let of_master: Vec<_> = p.masters[0].shapes.iter().filter_map(|s| s.click.as_ref()).map(|l| l.action.clone()).collect();
    assert_eq!(of_master, [Action::Slide { slide: p.slides[0].id }]);
}

/// The same text can do one thing on a click and another under the pointer, and neither has to end
/// where the other does. A program is named with the action.
#[test]
fn a_click_and_the_pointer_over_the_same_text_are_apart() {
    let span = |from: u32, to: u32| atom(rt::TEXT_INTERACTIVE_INFO, 0, &le32(&[from, to]));
    let mut run = le32(&[0, 0]);
    run.extend_from_slice(&[2, 0, 0, 0, 0, 0, 0, 0]);
    let run = container(rt::INTERACTIVE_INFO, 0, &[atom(rt::INTERACTIVE_INFO_ATOM, 0, &run), atom(rt::CSTRING, 2, &utf16("calc.exe"))]);
    let text = text_box(4, "abcdef", &[run, span(0, 4), interactive(true, 3, 1, 0), span(2, 6)]);
    let s = slide_of(&[container(rt::SP_CONTAINER, 0, &[fsp(202, 2049, 0xA00), anchor(400, 500, 2000, 1200), text])], &[]);
    let action = |l: &Option<Hyperlink>| l.as_ref().map(|l| l.action.clone());
    let runs = &s.shapes[0].text.as_ref().unwrap().paragraphs[0].runs;
    let got: Vec<_> = runs.iter().map(|r| (r.text.as_str(), action(&r.props.link), action(&r.props.hover))).collect();
    let (calc, next) = (Some(Action::Program { path: "calc.exe".into() }), Some(Action::NextSlide));
    assert_eq!(got, [("ab", calc.clone(), None), ("cd", calc, next.clone()), ("ef", None, next)]);
}

/// A property set stream: its code page, then each (id, type, value).
fn property_set(code_page: u16, properties: &[(u32, u32, Vec<u8>)]) -> Vec<u8> {
    let page = (1, 2, [&code_page.to_le_bytes()[..], &[0; 2]].concat());
    let all: Vec<_> = std::iter::once(&page).chain(properties).collect();
    let (mut list, mut values) = (vec![], vec![]);
    for (id, kind, value) in &all {
        list.extend(le32(&[*id, (8 + all.len() * 8 + values.len()) as u32]));
        values.extend([le32(&[*kind]), value.clone()].concat());
    }
    let set = [le32(&[0, all.len() as u32]), list, values].concat();
    [vec![0; 44], le32(&[48]), set].concat()
}

/// A file's title, author and dates are its properties, in the letters its code page says.
#[test]
fn imports_the_document_properties() {
    let narrow = |text: &[u8]| [le32(&[text.len() as u32 + 1]), text.to_vec(), vec![0]].concat();
    let summary = property_set(
        1251,
        &[(2, 30, narrow(b"\xcf\xeb\xe0\xed")), (4, 31, [le32(&[4]), utf16("Ana\0")].concat()), (12, 64, le32(&[0xD53E_8000, 0x019D_B1DE]))],
    );
    // Code page 932 isn't read: no title is better than a wrong one.
    let document = property_set(932, &[(2, 30, narrow(b"\x8a\xe9")), (15, 30, narrow(b"Petal"))]);
    let (cu, doc, pics) = streams(0xE391_C05F);
    let streams = |summary: &[u8]| {
        let all = [
            ("Current User", &cu[..]),
            ("PowerPoint Document", &doc),
            ("Pictures", &pics),
            ("\u{5}SummaryInformation", summary),
            ("\u{5}DocumentSummaryInformation", &document),
        ];
        crate::import(&crate::cfb::build(&all)).unwrap().props
    };
    let props = streams(&summary);
    assert_eq!((props.title.as_str(), props.author.as_str()), ("План", "Ana"));
    assert_eq!((props.category.as_str(), props.company.as_str()), ("", "Petal"));
    assert_eq!(props.created, "1970-01-01T00:00:00Z");
    // Cut anywhere, the presentation still opens.
    for end in 0..summary.len() {
        streams(&summary[..end]);
    }
}

/// A slide's comments come with who wrote them, when and where.
#[test]
fn comments_are_read() {
    let comment = |month: u16| {
        let when: Vec<u8> = [2010, month, 2, 5, 9, 30, 15, 250].iter().flat_map(|v: &u16| v.to_le_bytes()).collect();
        let atom10 = atom(rt::COMMENT10_ATOM, 0, &[le32(&[1]), when, le32(&[80, 160])].concat());
        let string = |instance, text| atom(rt::CSTRING, instance, &utf16(text));
        container(rt::COMMENT10, 0, &[string(0, "Ana Ruiz"), string(1, "Two\rlines"), string(2, "AR"), atom10])
    };
    let data = [comment(10), comment(13)].concat();
    let tag = container(rt::PROG_BINARY_TAG, 0, &[atom(rt::CSTRING, 0, &utf16("___PPT10")), atom(rt::BINARY_TAG_DATA, 0, &data)]);
    let slide = container(rt::SLIDE, 0, &[slide_atom(1, MASTER_ID, 0x7), drawing(None, &[]), container(rt::PROG_TAGS, 0, &[tag])]);
    let p = open_streams(streams_with_first(&[], master(), slide));
    let [first, second] = &p.slides[0].comments[..] else { panic!("{:?}", p.slides[0].comments) };
    assert_eq!((first.author.as_str(), first.initials.as_str(), first.text.as_str()), ("Ana Ruiz", "AR", "Two\nlines"));
    assert_eq!(first.date, "2010-10-05T09:30:15.250");
    assert_eq!((first.x, first.y), (10.0, 20.0));
    // There is no month 13: the comment stays, with no date.
    assert_eq!((second.text.as_str(), second.date.as_str()), ("Two\nlines", ""));
}

/// How a slide comes in, how fast, and when it goes by itself.
#[test]
fn transitions_are_read() {
    let of = |effect: u8, direction: u8, flags: u16, speed: u8, time: u32| {
        let info = [le32(&[time, 0]), vec![direction, effect], flags.to_le_bytes().to_vec(), vec![speed, 0, 0, 0]].concat();
        let slide = container(rt::SLIDE, 0, &[slide_atom(1, MASTER_ID, 0x7), atom(rt::SLIDE_SHOW_SLIDE_INFO, 0, &info), drawing(None, &[])]);
        open_streams(streams_with_first(&[], master(), slide)).slides[0].transition.clone()
    };
    const CLICK: u16 = 0x1;
    const AUTOMATIC: u16 = 0x400;
    let looks = |effect, direction| of(effect, direction, CLICK, 1, 0).map(|t| format!("{} {}", t.kind, t.option));
    // A cut is no transition, unless it goes through black.
    assert_eq!((looks(0, 0), looks(0, 2)), (None, None));
    assert_eq!(looks(0, 1).as_deref(), Some("cut throughBlack"));
    assert_eq!(looks(4, 6).as_deref(), Some("cover ld"));
    assert_eq!(looks(10, 2).as_deref(), Some("wipe r"));
    assert_eq!(looks(13, 3).as_deref(), Some("split vertIn"));
    // Every one is a transition the app knows, whatever its direction.
    for effect in 1..=27 {
        for direction in [0, 1, 7, 255] {
            let Some(t) = of(effect, direction, CLICK, 1, 0) else { continue };
            let known = deckcraft_model::anim::TRANSITIONS.iter().find(|k| k.0 == t.kind).unwrap();
            assert!(t.option.is_empty() || known.4.contains(&t.option.as_str()), "{effect} {direction}: {t:?}");
        }
    }
    let [slow, medium, fast] = [0, 1, 2].map(|speed| of(6, 0, CLICK, speed, 0).unwrap().duration_ms);
    assert!(slow > medium && medium > fast);
    // By itself after five seconds, and not on a click.
    let timed = of(0, 0, AUTOMATIC, 1, 5000).unwrap();
    assert_eq!((timed.kind.as_str(), timed.advance_after_ms, timed.advance_on_click), ("none", Some(5000), false));
    // A time that is switched off is none.
    assert_eq!(of(6, 0, CLICK, 1, 5000).unwrap().advance_after_ms, None);
    assert_eq!(of(0, 0, CLICK, 1, 5000), None);
}

/// A connector knows the shapes it is joined to, in a group too.
#[test]
fn connectors_stay_joined() {
    let shape = |id: u32, kind: u16| container(rt::SP_CONTAINER, 0, &[fsp(kind, id, 0xA00), anchor(400, 500, 2000, 1200)]);
    let inside = |id: u32, kind: u16| container(rt::SP_CONTAINER, 0, &[fsp(kind, id, 0x2), atom(rt::CHILD_ANCHOR, 0, &le32(&[0, 0, 500, 500]))]);
    let leader = container(rt::SP_CONTAINER, 0, &[atom(rt::FSPGR, 1, &le32(&[0, 0, 1000, 500])), fsp(0, 2060, 0x201), anchor(400, 500, 2000, 1200)]);
    let group = container(rt::SPGR_CONTAINER, 0, &[leader, inside(2061, 1), inside(2062, 32)]);
    let rule = |from: u32, to: u32, connector: u32, a: u32, b: u32| atom(rt::CONNECTOR_RULE, 0, &le32(&[2, from, to, connector, a, b]));
    // From the rectangle's second point to the one in the group; and from nothing to a lost shape.
    let rules = container(rt::SOLVER, 2, &[rule(2050, 2061, 2051, 1, 3), rule(0, 9999, 2062, u32::MAX, 0), rule(0, 2050, 2052, u32::MAX, 2)]);
    let mut art = drawing(None, &[shape(2050, 1), shape(2051, 32), group, shape(2052, 20)]);
    // The rules are the last record of the drawing and of its container.
    art.extend_from_slice(&rules);
    for at in [0, 8] {
        let len = u32::from_le_bytes(art[at + 4..at + 8].try_into().unwrap()) + rules.len() as u32;
        art[at + 4..at + 8].copy_from_slice(&len.to_le_bytes());
    }
    let slide = container(rt::SLIDE, 0, &[slide_atom(1, MASTER_ID, 0x7), art]);
    let p = open_streams(streams_with_first(&[], master(), slide));
    let [rect, line, group, plain] = &p.slides[0].shapes[..] else { panic!("{:?}", p.slides[0].shapes) };
    let ShapeKind::Group { children, .. } = &group.kind else { panic!("{group:?}") };
    assert_eq!(line.kind, ShapeKind::Connector { start: Some((rect.id, 1)), end: Some((children[0].id, 3)) });
    assert_eq!(children[1].kind, ShapeKind::Connector { start: None, end: None });
    assert_eq!(plain.kind, ShapeKind::Connector { start: None, end: Some((rect.id, 2)) });
}

/// How the presentation is shown, and its named selections of slides.
#[test]
fn the_show_is_read() {
    let with = |flags: u16| {
        let mut name = utf16("Short");
        name.resize(64, 0);
        let range = [2u16, 5].iter().flat_map(|v| v.to_le_bytes()).collect();
        let info = [vec![0x11, 0x22, 0x33, 0xFE], le32(&[0]), range, name, flags.to_le_bytes().to_vec(), vec![0; 2]].concat();
        let named = |name: &str, slides: &[u32]| {
            container(rt::NAMED_SHOW, 0, &[atom(rt::CSTRING, 0, &utf16(name)), atom(rt::NAMED_SHOW_SLIDES, 0, &le32(slides))])
        };
        // The same slide twice, one that isn't in the file, and a selection of only those.
        let shows = container(rt::NAMED_SHOWS, 0, &[named("Short", &[SLIDE_ID, 9999, SLIDE_ID]), named("Lost", &[9999])]);
        let extra = [atom(rt::SLIDE_SHOW_DOC_INFO, 0, &info), shows];
        open_streams(streams_with_document(0xE391_C05F, 1, master(), slide(), None, &[], &extra))
    };
    let p = with(0x1);
    let [show] = &p.custom_shows[..] else { panic!("{:?}", p.custom_shows) };
    assert_eq!((show.name.as_str(), &show.slides[..]), ("Short", &[p.slides[0].id, p.slides[0].id][..]));
    assert_eq!((p.show.show_type.as_str(), p.show.use_timings, p.show.loop_until_esc), ("speaker", true, false));
    assert_eq!((p.show.range, p.show.custom_show), (None, None));
    assert_eq!(p.show.pen_color, Rgba::rgb(0x11, 0x22, 0x33));
    // In a kiosk, again and again, with only the named slides; and a range, which comes first.
    let p = with(0xA8).show;
    assert_eq!((p.show_type.as_str(), p.use_timings, p.loop_until_esc), ("kiosk", false, true));
    assert_eq!(p.custom_show.as_deref(), Some("Short"));
    let p = with(0xC).show;
    assert_eq!((p.range, p.custom_show), (Some((2, 5)), None));
}

/// A table is a group of rectangles and lines in the file, and one table in the presentation.
#[test]
fn tables_are_read() {
    let inside = |id: u32, kind: u16, at: [u32; 4], props: &[(u16, u32)], more: Vec<u8>| {
        container(rt::SP_CONTAINER, 0, &[fsp(kind, id, 0x2), fopt(props), atom(rt::CHILD_ANCHOR, 0, &le32(&at)), more])
    };
    let cell_with = |id, at, text, props: &[(u16, u32)]| inside(id, 1, at, props, text_box(4, text, &[]));
    let no_outline = (prop::LINE_BOOLS, 0x0008_0000);
    let cell = |id, at, text| cell_with(id, at, text, &[(prop::TEXT_LEFT, 12700), no_outline]);
    let line = |id, at| inside(id, 20, at, &[], vec![]);
    // Three columns and two rows; the first cell of the second row goes over two columns.
    let cells = [
        cell(2061, [0, 0, 100, 50], "A"),
        cell(2062, [100, 0, 300, 50], "B"),
        cell(2063, [300, 0, 400, 50], "C"),
        cell(2064, [0, 50, 300, 150], "D"),
    ];
    let last = cell(2065, [300, 50, 400, 150], "E");
    // Under the first row, and after the cell of two columns.
    let lines = [line(2066, [0, 50, 400, 50]), line(2067, [300, 50, 300, 150])];
    let group = |is_table: u32, parts: &[Vec<u8>]| {
        let leader = container(
            rt::SP_CONTAINER,
            0,
            &[atom(rt::FSPGR, 1, &le32(&[0, 0, 400, 150])), fsp(0, 2060, 0x201), fopt(&[(prop::TABLE_BOOLS, is_table)]), anchor(400, 500, 900, 550)],
        );
        let art = [&[leader], parts].concat();
        slide_of(&[container(rt::SPGR_CONTAINER, 0, &art)], &[]).shapes[0].clone()
    };
    let all = [&cells[..], std::slice::from_ref(&last), &lines[..]].concat();
    let ShapeKind::Table(t) = group(0x0001_0001, &all).kind else { panic!("no table") };
    let text: Vec<Vec<String>> = t.rows.iter().map(|r| r.cells.iter().map(|c| c.text.text()).collect()).collect();
    assert_eq!(text, [["A", "B", "C"], ["D", "", "E"]]);
    assert!((t.cols[1] - 2.0 * t.cols[0]).abs() < 1e-6 && (t.rows[1].height - 2.0 * t.rows[0].height).abs() < 1e-6, "{t:?}");
    let (wide, covered) = (&t.rows[1].cells[0], &t.rows[1].cells[1]);
    assert_eq!((wide.grid_span, wide.row_span, covered.h_merge, covered.v_merge), (2, 1, true, false));
    assert_eq!(wide.margins.map(|m| m[0]), Some(1.0));
    let drawn = |c: &deckcraft_model::Cell| [0, 1, 2, 3].map(|side: usize| c.borders[side].is_some());
    assert_eq!((drawn(wide), drawn(&t.rows[0].cells[0])), ([false, true, true, false], [false, false, false, true]));
    assert!(t.rows[1].cells[2].borders[0].is_some());
    // A group that isn't marked as one, or with a cell missing, stays as it is.
    for (marked, parts) in [(0, &all[..]), (0x0001_0001, &cells[..])] {
        assert!(matches!(group(marked, parts).kind, ShapeKind::Group { .. }));
    }
    // So does one with what a cell can't have: a hidden cell, a shadow, a line with text, or a border
    // under a part of a cell.
    let others = |last: Vec<u8>, lines: &[Vec<u8>]| group(0x0001_0001, &[&cells[..], &[last], lines].concat());
    let at = [300, 50, 400, 150];
    for (last, line) in [
        (cell_with(2065, at, "E", &[no_outline, (prop::GROUP_BOOLS, 0x0002_0002)]), line(2066, [0, 50, 400, 50])),
        (cell_with(2065, at, "E", &[no_outline, (prop::SHADOW_BOOLS, 0x0002_0002)]), line(2066, [0, 50, 400, 50])),
        (last.clone(), inside(2066, 20, [0, 50, 400, 50], &[], text_box(4, "on it", &[]))),
        (last.clone(), line(2066, [0, 150, 100, 150])),
    ] {
        assert!(matches!(others(last, &[line]).kind, ShapeKind::Group { .. }));
    }
    // An outline is the four borders of its cell, and text that doesn't wrap stays so.
    let ShapeKind::Table(t) = others(cell_with(2065, at, "E", &[(prop::WRAP_TEXT, 2)]), &[]).kind else { panic!("no table") };
    let (wide, last) = (&t.rows[1].cells[0], &t.rows[1].cells[2]);
    assert_eq!((drawn(last), drawn(wide), last.text.body.wrap, wide.text.body.wrap), ([true; 4], [false; 4], Some(false), Some(true)));
    // Over half of the cell of two columns: the cell above it has that border.
    let ShapeKind::Table(t) = others(cell(2065, at, "E"), &[line(2066, [0, 50, 100, 50])]).kind else { panic!("no table") };
    assert_eq!(
        (drawn(&t.rows[1].cells[0]), drawn(&t.rows[0].cells[0]), drawn(&t.rows[0].cells[1])),
        ([false; 4], [false, false, false, true], [false; 4])
    );
    // Cells that start inside the box of the group stay where they are.
    let (apart, whole) = (group(0x0001_0001, &[cell(2061, [100, 0, 200, 150], "A"), cell(2062, [200, 0, 300, 150], "B")]), group(0x0001_0001, &all));
    let (a, w) = (apart.xfrm.unwrap(), whole.xfrm.unwrap());
    assert!((a.x - (w.x + w.w / 4.0)).abs() < 1e-6 && (a.w - w.w / 2.0).abs() < 1e-6, "{a:?} {w:?}");
}

/// A sheet or an equation goes along with the picture the slide shows of it.
#[test]
fn embedded_objects_are_kept() {
    let object = crate::cfb::build(&[("Workbook", b"cells")]);
    let packed = |bytes: &[u8]| {
        // As PowerPoint writes it: the size, and a zlib stream that may lack its checksum.
        let zipped = miniz_oxide::deflate::compress_to_vec_zlib(bytes, 6);
        [(bytes.len() as u32).to_le_bytes().to_vec(), zipped[..zipped.len() - 4].to_vec()].concat()
    };
    let with = |storage: Vec<u8>, more: &[(u16, u32)]| {
        let mut shown = fopt(&[&[(prop::PIB, 1)], more].concat());
        shown = container(
            rt::SP_CONTAINER,
            0,
            &[fsp(75, 2050, 0xA00), shown, anchor(400, 500, 2000, 1200), container(rt::CLIENT_DATA, 0, &[atom(rt::EX_OBJ_REF_ATOM, 0, &le32(&[7]))])],
        );
        let listed = atom(rt::EX_OLE_OBJ_ATOM, 1, &le32(&[1, 0, 7, 0, 5, 0]));
        let names = atom(rt::CSTRING, 2, &utf16("Excel.Sheet.8"));
        let list = container(rt::EX_OBJ_LIST, 0, &[container(rt::EX_OLE_EMBED, 0, &[listed, names])]);
        let slide = container(rt::SLIDE, 0, &[slide_atom(1, MASTER_ID, 0x7), drawing(None, &[shown])]);
        // The fifth object of the test document is its storage here, and not a title master.
        open_streams(streams_with_document(0xE391_C05F, 1, master(), slide, Some(storage), &[], &[list]))
    };
    let of = |p: &Presentation| match &p.slides[0].shapes[0].kind {
        ShapeKind::Opaque { xml, preview, label, parts } => {
            assert!(preview.is_some() && xml.contains("oleObj"));
            let kept = p.media.iter().find(|m| m.id == parts[0].2).unwrap();
            Some((label.clone(), kept.data.to_vec()))
        }
        ShapeKind::Picture { .. } => None,
        other => panic!("{other:?}"),
    };
    let kept = Some(("Excel.Sheet.8".to_string(), object.clone()));
    assert_eq!(of(&with(atom(rt::EX_OLE_OBJ_STG, 1, &packed(&object)), &[])), kept);
    assert_eq!(of(&with(atom(rt::EX_OLE_OBJ_STG, 0, &object), &[])), kept);
    // With the border it is drawn with.
    let p = with(atom(rt::EX_OLE_OBJ_STG, 0, &object), &[(prop::LINE_BOOLS, 0x0008_0008), (prop::LINE_STYLE, 2), (prop::LINE_DASHING, 6)]);
    let ShapeKind::Opaque { xml, .. } = &p.slides[0].shapes[0].kind else { panic!("no object") };
    assert!(xml.contains("thickThin") && xml.contains(r#"<a:prstDash val="dash"/>"#), "{xml}");
    // One that says it is bigger, or isn't an object, and one whose picture is cropped, stay a picture.
    let mut wrong = packed(&object);
    wrong[0] ^= 1;
    for (storage, more) in [
        (atom(rt::EX_OLE_OBJ_STG, 1, &wrong), &[][..]),
        (atom(rt::EX_OLE_OBJ_STG, 0, b"other"), &[]),
        (atom(rt::EX_OLE_OBJ_STG, 0, &object), &[(prop::CROP_LEFT, 0x4000)]),
    ] {
        assert_eq!(of(&with(storage, more)), None);
    }
}

/// A shape's effect as PowerPoint 97 keeps it: when it plays, by what parts and what it does.
fn old_effect(order: i16, automatic: bool, [build, effect, direction, after]: [u8; 4]) -> Vec<u8> {
    let mut b = vec![0u8; 28];
    b[..4].copy_from_slice(&[0x10, 0x20, 0x30, 0xFE]);
    b[4] = if automatic { 4 } else { 0 };
    b[12] = if automatic { 250 } else { 0 };
    b[16..18].copy_from_slice(&order.to_le_bytes());
    b[20..24].copy_from_slice(&[build, effect, direction, after]);
    container(rt::ANIMATION_INFO, 0, &[atom(rt::ANIMATION_INFO_ATOM, 0, &b)])
}

fn with_effect(spid: u32, effect: &[u8], text: &[Vec<u8>]) -> Vec<u8> {
    let mut all = vec![fsp(1, spid, 0xA00), anchor(100, 100, 2000, 400), container(rt::CLIENT_DATA, 0, &[effect.to_vec()])];
    all.extend_from_slice(text);
    container(rt::SP_CONTAINER, 0, &all)
}

#[test]
fn effects_of_powerpoint_97_become_a_tree_in_their_order() {
    let lines = text_box(4, "One\rTwo", &[]);
    let shapes = [
        // Second, by itself when the first is done, and it takes another colour afterwards.
        with_effect(2049, &old_effect(2, true, [1, 10, 0, 1]), &[]),
        // First: its text flies in paragraph by paragraph.
        with_effect(2050, &old_effect(1, false, [2, 12, 0, 0]), &[lines]),
        // The effect it had was taken away.
        with_effect(2051, &old_effect(3, false, [0, 12, 0, 0]), &[]),
    ];
    let slide = slide_of(&shapes, &[]);
    let timing = slide.timing.as_ref().unwrap();
    let at = |what: &str| timing.xml.find(what).unwrap_or_else(|| panic!("no {what} in {}", timing.xml));
    let (one, two, wipe, dim) = (at(r#"<p:pRg st="0" end="0"/>"#), at(r#"<p:pRg st="1" end="1"/>"#), at("wipe("), at("animClr"));
    assert!(one < two && two < wipe && wipe < dim);
    assert_eq!(timing.xml.matches("clickEffect").count(), 2);
    assert_eq!(timing.xml.matches("afterEffect\"").count(), 1);
    assert!(timing.xml.contains(r#"<a:srgbClr val="102030"/>"#) && !timing.xml.contains(r#"spid="2051""#));
    let id = |spid| timing.shapes.iter().find(|s| s.0 == spid).map(|s| s.1);
    assert_eq!(id(2049), Some(slide.shapes[0].id));
}

/// A time node: a group (0), a sequence (1) or a behaviour (3), with what it holds.
fn node(what: u32, inside: &[Vec<u8>]) -> Vec<u8> {
    node_of(0xF144, what, inside)
}

fn node_of(kind: u16, what: u32, inside: &[Vec<u8>]) -> Vec<u8> {
    let atom = atom(0xF127, 0, &le32(&[0, 0, what, 0, 0, 0, 500, 0x18]));
    container(kind, 1, &[vec![atom], inside.to_vec()].concat())
}

/// A behaviour that shows the characters `from` to `to` of a shape's text, or all of the shape.
fn shows(spid: u32, part: Option<(u32, u32)>) -> Vec<u8> {
    let (how, (from, to)) = (if part.is_some() { 2 } else { 0 }, part.unwrap_or_default());
    let text = |instance: u16, s: &str| atom(0xF142, instance, &[vec![3], utf16(s), vec![0, 0]].concat());
    let common = [
        atom(0xF133, 0, &le32(&[4, 0, 0, 0])),
        container(0xF13E, 1, &[text(0, "style.visibility")]),
        container(0xF13C, 0, &[atom(0x2AFB, 0, &le32(&[how, 1, spid, from, to]))]),
    ];
    container(0xF131, 0, &[atom(0xF13A, 0, &le32(&[1, 1])), text(1, "visible"), container(0xF12A, 0, &common)])
}

#[test]
fn the_time_nodes_of_a_slide_are_kept() {
    let number = |id: u16, v: u32| atom(0xF142, id, &[&[1u8][..], &v.to_le_bytes()].concat());
    let effect = |inside: &[Vec<u8>]| {
        let class = container(0xF13D, 0, &[number(9, 1), number(11, 1), number(20, 1)]);
        node(0, &[vec![class], inside.to_vec()].concat())
    };
    // When node 3, the first effect, ends: the subordinate node takes no number of its own.
    let when = container(0xF125, 1, &[atom(0xF128, 0, &le32(&[2, 4, 3, 0]))]);
    let hides = node_of(0xF145, 3, &[when.clone(), shows(2049, None)]);
    let tree = node(
        0,
        &[node(
            1,
            &[effect(&[node(3, &[shows(2049, Some((4, 7)))]), hides]), effect(&[when, node(3, &[shows(2049, None)])]), {
                // What it acts on was deleted.
                effect(&[node(3, &[shows(4000, None)])])
            }],
        )],
    );
    let tag = container(rt::PROG_BINARY_TAG, 0, &[atom(rt::CSTRING, 0, &utf16("___PPT10\0")), atom(rt::BINARY_TAG_DATA, 0, &tree)]);
    let shape = with_effect(2049, &old_effect(1, false, [1, 12, 0, 0]), &[text_box(4, "One\rTwo", &[])]);
    let slide = container(rt::SLIDE, 0, &[slide_atom(1, MASTER_ID, 0x7), drawing(None, &[shape]), container(rt::PROG_TAGS, 0, &[tag])]);
    let p = open_streams(streams_with_document(0xE391_C05F, 1, master(), slide, None, &[], &[]));
    let xml = &p.slides[0].timing.as_ref().unwrap().xml;

    assert_eq!(xml.matches("presetID").count(), 2, "{xml}");
    assert!(xml.contains(r#"<p:spTgt spid="2049"><p:txEl><p:pRg st="1" end="1"/></p:txEl></p:spTgt>"#), "{xml}");
    assert!(xml.contains(r#"<p:cTn id="3" presetID"#) && xml.contains(r#"<p:cTn id="5" presetID"#), "{xml}");
    assert_eq!(xml.matches(r#"evt="end" delay="0"><p:tn val="3"/>"#).count(), 2, "{xml}");
    // The effect that the shape has for PowerPoint 97 doesn't play as well.
    assert!(!xml.contains("ppt_x"), "{xml}");
}

/// The sound `id` of a file.
fn sound(id: u32, wave: &[u8]) -> Vec<u8> {
    let name = |instance: u16, s: &str| atom(rt::CSTRING, instance, &utf16(s));
    container(rt::SOUND, 0, &[name(0, "chime.wav"), name(1, ".WAV"), name(2, &id.to_string()), atom(rt::SOUND_DATA, 0, wave)])
}

#[test]
fn sounds_and_clips_are_kept() {
    let wave = b"RIFF\x04\0\0\0WAVE";
    let sounds = container(rt::SOUNDS, 0, &[sound(7, wave), sound(8, b"not a sound")]);
    let about = |id: u32| atom(rt::EX_MEDIA_ATOM, 0, &le32(&[id, 1]));
    let video = container(rt::EX_VIDEO, 0, &[about(1), atom(rt::CSTRING, 0, &utf16("C:\\My clips\\bees.wmv"))]);
    let clips = [
        container(rt::EX_MCI_MOVIE, 0, &[video]),
        container(rt::EX_WAV_EMBEDDED, 0, &[about(2), atom(rt::EX_WAV_EMBEDDED_ATOM, 0, &le32(&[7, 10]))]),
        container(rt::EX_WAV_EMBEDDED, 0, &[about(3), atom(rt::EX_WAV_EMBEDDED_ATOM, 0, &le32(&[8, 10]))]),
    ];
    let mut played = interactive(false, 6, 0, 0);
    played[16] = 7;
    let clip = |spid: u32, id: u32| {
        let data = container(rt::CLIENT_DATA, 0, &[atom(rt::EX_OBJ_REF_ATOM, 0, &le32(&[id])), played.clone()]);
        container(rt::SP_CONTAINER, 0, &[fsp(75, spid, 0xA00), anchor(100, 100, 400, 400), fopt(&[(prop::PIB, 1)]), data])
    };
    let mut effect = old_effect(1, false, [1, 2, 0, 0]);
    // fSound and the sound.
    effect[8 + 8 + 4] = 1 << 4;
    effect[8 + 8 + 8] = 7;
    let change = atom(rt::SLIDE_SHOW_SLIDE_INFO, 0, &[&le32(&[0, 7])[..], &[0, 6, 0x51, 0, 1, 0, 0, 0]].concat());
    let shapes = [clip(2049, 1), clip(2050, 2), clip(2051, 3), with_effect(2052, &effect, &[])];
    let slide = container(rt::SLIDE, 0, &[slide_atom(1, MASTER_ID, 0x7), change, drawing(None, &shapes)]);
    let p = open_streams(streams_with_document(0xE391_C05F, 1, master(), slide, None, &[], &[sounds, container(rt::EX_OBJ_LIST, 0, &clips)]));
    let s = &p.slides[0];
    let wave = p.media.iter().find(|m| m.data.as_slice() == wave).unwrap();

    let clip = |i: usize| match &s.shapes[i].kind {
        ShapeKind::Media(clip) => clip,
        other => panic!("{other:?}"),
    };
    let link = p.media.iter().find(|m| m.id == clip(0).media).and_then(|m| m.link.as_deref());
    assert_eq!(link, Some("file:///C:\\My%20clips\\bees.wmv"));
    assert!(clip(0).video && clip(0).loop_play && clip(0).poster.is_some());
    assert!(!clip(1).video && clip(1).media == wave.id);
    let played = s.shapes[1].click.as_ref().unwrap();
    assert_eq!((&played.action, played.sound), (&Action::PlayMedia, Some(wave.id)));
    // Without its sound it is the picture it was, which plays nothing.
    assert!(matches!(s.shapes[2].kind, ShapeKind::Picture { .. }) && s.shapes[2].click.is_none());
    let change = s.transition.as_ref().unwrap();
    assert!(change.sound == Some(wave.id) && change.sound_loop);
    let timing = s.timing.as_ref().unwrap();
    assert_eq!(timing.media.iter().map(|m| m.2).collect::<Vec<_>>(), [wave.id]);
    assert!(timing.xml.contains(&format!(r#"r:embed="{}""#, timing.media[0].0)));
}

#[test]
fn embedded_fonts_are_kept() {
    let entity = |name: &str| {
        let mut b = utf16(name);
        b.resize(64, 0);
        b.extend([2, 0, 4, 0x22]);
        atom(rt::FONT_ENTITY, 0, &b)
    };
    let face = |instance: u16, mark: u8| {
        let mut b = vec![mark; 90];
        b[..4].copy_from_slice(&90u32.to_le_bytes());
        b[34..36].copy_from_slice(b"LP");
        atom(rt::FONT_DATA, instance, &b)
    };
    let list = [entity("Arial"), entity("Meadow"), face(0, 1), face(3, 2), entity("Broken"), atom(rt::FONT_DATA, 0, b"not a font")];
    let environment = container(rt::ENVIRONMENT, 0, &[container(rt::FONT_COLLECTION, 0, &list)]);
    let document = container(rt::DOCUMENT, 0, &[environment]);
    let mut p = Presentation::default();
    crate::fonts::add(&mut p, &crate::record::Rec::at(&document, 0).unwrap());

    let [font] = p.embedded_fonts.as_slice() else { panic!("{:?}", p.embedded_fonts) };
    assert_eq!((font.typeface.as_str(), font.charset, font.pitch_family), ("Meadow", Some(2), Some(0x22)));
    assert_eq!(font.panose.as_deref(), Some("01010101010101010101"));
    let marks = font.faces().map(|id| id.and_then(|id| p.media(id)).map(|m| m.data[40]));
    assert_eq!(marks, [Some(1), None, None, Some(2)]);
}
