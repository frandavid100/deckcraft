//! Chart text as the file styles it: each part's own size, weight and colour, what a data label
//! says, and the category labels, wrapped, turned or thinned out so they don't run together.

use deckcraft_color::Rgba;
use deckcraft_model::Shape;
use deckcraft_model::chart::{Chart, Series};
use deckcraft_model::chart_look::{LabelLook, TextLook, Word};
use deckcraft_model::resolve::Ctx;
use deckcraft_model::style::{ColorRef, Fill};
use deckcraft_model::text::{Align, Anchor, Bullet, RunProps, TextBody};
use deckcraft_text::TextLayout;
use kurbo::{Affine, Point, Rect, Size};
use vello_cpu::RenderContext;

/// The typeface the file asks for; the theme's where it asks for none.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Face<'a> {
    latin: Option<&'a str>,
    ea: Option<&'a str>,
    cs: Option<&'a str>,
    italic: Option<bool>,
}

/// The theme's body font. A chart does not take the presentation's default text style.
impl Default for Face<'_> {
    fn default() -> Self {
        Face { latin: Some("+mn-lt"), ea: Some("+mn-ea"), cs: Some("+mn-cs"), italic: None }
    }
}

impl<'a> Face<'a> {
    /// The one of the chart's text.
    pub(crate) fn of(c: &'a Chart) -> Face<'a> {
        c.look().map_or_else(Face::default, |l| Face::default().with(&l.text))
    }

    /// `own` over this one.
    pub(crate) fn with(self, own: &'a TextLook) -> Face<'a> {
        Face {
            latin: own.font.as_deref().or(self.latin),
            ea: own.font_ea.as_deref().or(self.ea),
            cs: own.font_cs.as_deref().or(self.cs),
            italic: own.italic.or(self.italic),
        }
    }

    /// Whether it is another than the theme's.
    pub(crate) fn named(self) -> bool {
        self.latin.is_some_and(|f| !f.starts_with('+'))
    }

    /// Give it to a run that has none of its own.
    pub(crate) fn set(self, run: &mut RunProps) {
        run.font = run.font.take().or_else(|| self.latin.map(String::from));
        run.font_ea = run.font_ea.take().or_else(|| self.ea.map(String::from));
        run.font_cs = run.font_cs.take().or_else(|| self.cs.map(String::from));
        run.italic = run.italic.or(self.italic);
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Style<'a> {
    pub(crate) size: f64,
    pub(crate) bold: bool,
    pub(crate) col: Rgba,
    pub(crate) face: Face<'a>,
}

impl<'a> Style<'a> {
    /// `own` over this style.
    pub(crate) fn with(self, rctx: &Ctx, own: &'a TextLook) -> Style<'a> {
        Style {
            size: own.size.unwrap_or(self.size),
            bold: own.bold.unwrap_or(self.bold),
            col: own.color.as_ref().map_or(self.col, |c| rctx.color(c, None)),
            face: self.face.with(own),
        }
    }
}

/// `text` laid out in `rect`, wrapped to its width when `wrap`.
pub(crate) fn lay(rctx: &Ctx, text: &str, st: Style<'_>, align: Align, rect: Rect, wrap: bool) -> TextLayout {
    let mut body = TextBody::from_text(text);
    body.body.inset_l = Some(0.0);
    body.body.inset_r = Some(0.0);
    body.body.inset_t = Some(0.0);
    body.body.inset_b = Some(0.0);
    body.body.anchor = Some(Anchor::Top);
    body.body.wrap = Some(wrap);
    for p in &mut body.paragraphs {
        p.props.align = Some(align);
        p.props.bullet = Some(Bullet::None);
        p.props.margin_left = Some(0.0);
        p.props.indent = Some(0.0);
        for run in &mut p.runs {
            st.face.set(&mut run.props);
            run.props.size = Some(st.size);
            run.props.bold = Some(st.bold);
            run.props.fill = Some(Fill::solid(ColorRef::rgb(st.col)));
        }
    }
    let shape = Shape { text: Some(body.clone()), ..Default::default() };
    let opts = deckcraft_text::Opts { rect, fields: &deckcraft_text::NoFields, prompt_color: None, no_shrink: true };
    deckcraft_text::layout(rctx, &shape, &body, &opts)
}

/// Room `text` takes on lines of at most `width`.
pub(crate) fn measure(rctx: &Ctx, text: &str, st: Style<'_>, width: f64) -> Size {
    let l = lay(rctx, text, st, Align::Left, Rect::new(0.0, 0.0, width.max(1.0), 1.0), true);
    Size::new(l.content_width, l.content_height)
}

/// Draw `text` centred on `at`, on lines of at most `width`, turned by `turn` radians.
pub(crate) fn centred(ctx: &mut RenderContext, rctx: &Ctx, m: Affine, text: &str, st: Style<'_>, (at, width, turn): (Point, f64, f64)) {
    let size = measure(rctx, text, st, width);
    // A hair wider than measured, so the lines break where they did.
    let half = size.width.min(width) / 2.0 + 0.5;
    let r = Rect::new(-half, -size.height / 2.0, half, size.height / 2.0);
    let l = lay(rctx, text, st, Align::Center, r, true);
    crate::draw_layout(ctx, &l, r, m * Affine::translate(at.to_vec2()) * Affine::rotate(turn));
}

/// A data label: what it says, how it looks and where the file wants it.
pub(crate) struct PointLabel {
    pub(crate) text: String,
    pub(crate) look: LabelLook,
    /// Of a new chart, which has only its value and no look of the file's.
    pub(crate) plain: bool,
}

/// The label of point `i` of series `si`, or `None` when it has none. `total` is what a
/// percentage is of.
pub(crate) fn point_label(c: &Chart, (si, s): (usize, &Series), i: usize, total: f64) -> Option<PointLabel> {
    let v = s.values.get(i).copied().flatten()?;
    let Some(look) = c.look() else {
        let look = LabelLook { value: true, ..Default::default() };
        return c.series_data_labels(s).then(|| PointLabel { text: c.data_label(s, v), look, plain: true });
    };
    let look = look.series.get(si)?.label(i)?.clone();
    let text = if look.words.is_empty() {
        label_text(c, s, i, v, total, &look)
    } else {
        let only = LabelLook { number_format: look.number_format.clone(), ..Default::default() };
        let one = |shown: LabelLook| label_text(c, s, i, v, total, &shown);
        let word = |w: &Word| match w {
            Word::Text(t) => t.clone(),
            Word::Value => one(LabelLook { value: true, ..only.clone() }),
            Word::Category => one(LabelLook { category: true, ..only.clone() }),
            Word::Series => one(LabelLook { series: true, ..only.clone() }),
            Word::Percent => one(LabelLook { percent: true, ..only.clone() }),
        };
        look.words.iter().map(word).collect()
    };
    (!text.trim().is_empty()).then_some(PointLabel { text, look, plain: false })
}

fn label_text(c: &Chart, s: &Series, i: usize, v: f64, total: f64, look: &LabelLook) -> String {
    let format = |code: &str, v: f64| deckcraft_model::numfmt::format(code, v, c.lang.as_deref());
    let mut parts = vec![];
    if look.series {
        parts.push(s.name.clone());
    }
    if look.category {
        parts.push(category(c, i));
    }
    // The format is the percentage's when the label shows one alone, else the value's.
    let own = look.number_format.as_deref();
    if look.value {
        parts.push(own.map_or_else(|| c.data_label(s, v), |code| format(code, v)));
    }
    if look.percent && total > 0.0 {
        let code = own.filter(|code| !look.value && code.contains('%')).unwrap_or("0%");
        parts.push(format(code, v / total));
    }
    // Category and percentage alone go on a line each; other sets are a list.
    let lines = look.category && look.percent && !look.value && !look.series;
    parts.join(look.separator.as_deref().unwrap_or(if lines { "\n" } else { ", " }))
}

/// How many categories the axis names: a file that gives no names has them numbered.
pub(crate) fn categories(c: &Chart) -> usize {
    if c.categories.is_empty() && c.look().is_some() { c.series.iter().map(|s| s.values.len()).max().unwrap_or(0) } else { c.categories.len() }
}

/// Category `i` as its axis shows it.
pub(crate) fn category(c: &Chart, i: usize) -> String {
    if c.categories.is_empty() && c.look().is_some() {
        return (i + 1).to_string();
    }
    c.look().and_then(|l| l.category_labels.get(i)).or_else(|| c.categories.get(i)).cloned().unwrap_or_default()
}

/// How the labels under a chart are written so that they fit.
pub(crate) struct Tilt<'a> {
    pub(crate) style: Style<'a>,
    /// Radians they are turned.
    pub(crate) angle: f64,
    /// One label every so many.
    pub(crate) every: usize,
    /// Room they need under the axis.
    pub(crate) height: f64,
}

/// Fit the category labels under bands `band` wide, in at most `room` of height.
pub(crate) fn tilt<'a>(rctx: &Ctx, c: &Chart, style: Style<'a>, band: f64, room: f64) -> Tilt<'a> {
    let look = c.look().map(|l| &l.category_axis);
    let names: Vec<String> = (0..categories(c)).map(|i| category(c, i)).collect();
    let line = style.size * 1.2;
    // The widest label and the widest single word, from the longest ones: measuring thousands of
    // labels would cost more than drawing the chart.
    let widest = |mut words: Vec<&str>| {
        words.sort_by_key(|w| std::cmp::Reverse(w.chars().count()));
        words.dedup();
        words.iter().take(12).map(|w| measure(rctx, w, style, 1e4).width).fold(0.0, f64::max) + 0.5
    };
    let label = widest(names.iter().map(String::as_str).collect());
    let word = widest(names.iter().flat_map(|n| n.split_whitespace()).collect());
    // Labels thinned out by hand for a larger chart can still pile up: then the file's own is no use.
    let asked = look.and_then(|l| l.skip).filter(|n| line * 0.7 <= band * *n as f64);
    let fixed = look.and_then(|l| l.rotation);
    let count = names.len().max(1);
    let every = |need: f64| asked.unwrap_or_else(|| (need / band.max(1e-6)).ceil().clamp(1.0, count as f64) as usize);
    let flat = |every: usize| {
        let width = (band * every as f64).max(1.0);
        let tall = if label <= width {
            line
        } else {
            let mut long: Vec<&String> = names.iter().collect();
            long.sort_by_key(|n| std::cmp::Reverse(n.chars().count()));
            long.iter().take(6).map(|n| measure(rctx, n, style, width).height).fold(line, f64::max)
        };
        Tilt { style, angle: 0.0, every, height: tall.min(room) }
    };
    let turned = |deg: f64| {
        let a = deg.to_radians();
        let height = (label * a.sin().abs() + line * a.cos().abs()).min(room);
        Tilt { style, angle: a, every: every(line / a.sin().abs().max(0.2)), height }
    };
    match fixed {
        Some(deg) if deg.abs() >= 1.0 => return turned(deg),
        // Level because the file says so: wrapped, or fewer of them.
        Some(_) => return flat(every(word + style.size * 0.3)),
        None => {}
    }
    let step = band * asked.unwrap_or(1) as f64;
    // Level while every word fits its band and the lines stay few; else slanted, else upright.
    if word <= step {
        let t = flat(asked.unwrap_or(1));
        if t.height <= line * 3.5 {
            return t;
        }
    }
    if line * 1.4 <= step { turned(-45.0) } else { turned(-90.0) }
}

/// Draw one category label at `x` along the axis, its top at `y`.
pub(crate) fn draw_category(ctx: &mut RenderContext, rctx: &Ctx, m: Affine, text: &str, t: &Tilt<'_>, (x, y, band): (f64, f64, f64)) {
    if t.angle == 0.0 {
        let width = (band * t.every as f64).max(1.0);
        let r = Rect::new(x - width / 2.0, y, x + width / 2.0, y + t.height);
        crate::draw_layout(ctx, &lay(rctx, text, t.style, Align::Center, r, true), r, m);
        return;
    }
    let size = measure(rctx, text, t.style, 1e4);
    let (line, length) = (size.height, size.width);
    // Turned about the end next to the axis: the text's end when it reads upwards.
    let up = t.angle < 0.0;
    let r = if up { Rect::new(-length - 1.0, -line / 2.0, 0.0, line / 2.0) } else { Rect::new(0.0, -line / 2.0, length + 1.0, line / 2.0) };
    let at = Affine::translate((x, y + line * 0.5 * t.angle.cos().abs())) * Affine::rotate(t.angle);
    crate::draw_layout(ctx, &lay(rctx, text, t.style, if up { Align::Right } else { Align::Left }, r, false), r, m * at);
}
