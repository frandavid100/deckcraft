//! Charts: title, plot area with axes and gridlines, series marks, legend.

use std::collections::HashMap;

use deckcraft_color::{ColorTransform, Rgba, SchemeSlot};
use deckcraft_model::Shape;
use deckcraft_model::chart::{Chart, ChartType, TrendlineType, axis_scale};
use deckcraft_model::resolve::Ctx;
use deckcraft_model::style::{ColorRef, Fill};
use deckcraft_model::text::{Align, Anchor, Bullet, TextBody};
use kurbo::{Affine, BezPath, Point, Rect, Shape as _};
use vello_cpu::RenderContext;

use crate::chart_text::{Face, Style, category, point_label};
use crate::color;

const SLOTS: [SchemeSlot; 6] =
    [SchemeSlot::Accent1, SchemeSlot::Accent2, SchemeSlot::Accent3, SchemeSlot::Accent4, SchemeSlot::Accent5, SchemeSlot::Accent6];

fn title_layout(rctx: &Ctx, title: &str, st: Style<'_>, rect: Rect) -> deckcraft_text::TextLayout {
    let Style { size, bold, col, face } = st;
    let mut body = TextBody::from_text(title);
    body.body.inset_l = Some(0.0);
    body.body.inset_r = Some(0.0);
    body.body.inset_t = Some(0.0);
    body.body.inset_b = Some(0.0);
    body.body.anchor = Some(Anchor::Top);
    body.body.wrap = Some(true);
    for p in &mut body.paragraphs {
        p.props.align = Some(Align::Center);
        p.props.bullet = Some(Bullet::None);
        p.props.margin_left = Some(0.0);
        p.props.indent = Some(0.0);
        for run in &mut p.runs {
            face.set(&mut run.props);
            run.props.size.get_or_insert(size);
            run.props.bold.get_or_insert(bold);
            run.props.fill = Some(Fill::solid(ColorRef::rgb(col)));
        }
    }
    let shape = Shape { text: Some(body.clone()), ..Default::default() };
    let opts = deckcraft_text::Opts { rect, fields: &deckcraft_text::NoFields, prompt_color: None, no_shrink: true };
    deckcraft_text::layout(rctx, &shape, &body, &opts)
}

/// Colour of series/point `i`: accents, then darker and lighter rounds.
pub fn series_color(ctx: &Ctx, c: &Chart, i: usize) -> Rgba {
    let slot = SLOTS.get(i % 6).copied().unwrap_or(SchemeSlot::Accent1);
    if let Some(col) = one_colour_style(ctx, c, i) {
        return col;
    }
    let base = ctx.color(&ColorRef::scheme(slot), None);
    let mono = c.palette.starts_with("monochrome");
    let base = if mono { ctx.color(&ColorRef::scheme(SchemeSlot::Accent1), None) } else { base };
    let round = if mono { i } else { i / 6 };
    match round {
        0 => base,
        1 => deckcraft_color::apply(base, &[ColorTransform::Shade(60000)]),
        2 => deckcraft_color::apply(base, &[ColorTransform::Tint(60000)]),
        n => deckcraft_color::apply(base, &[ColorTransform::LumMod(100000 - (n as i32 % 5) * 12000)]),
    }
}

/// Automatic colour of the series at place `i`, which goes by its own index (`c:idx`): a series
/// keeps its colour when those before it are deleted or moved.
fn own_color(ctx: &Ctx, c: &Chart, i: usize) -> Rgba {
    let index = c.look().and_then(|l| l.series.get(i)).and_then(|s| s.index).filter(|k| *k < 1000);
    series_color(ctx, c, index.unwrap_or(i))
}

/// The theme's intense fill, which chart styles 17 to 32 and 41 to 48 give to bars, slices and
/// areas without a fill of their own.
fn intense_fill<'a>(ctx: &'a Ctx, c: &Chart) -> Option<&'a Fill> {
    let style = c.look()?.style;
    ((17..=32).contains(&style) || (41..=48).contains(&style))
        .then(|| ctx.master.theme.format.fills.get(2))?
        .filter(|f| matches!(f, Fill::Gradient(_)))
}

/// Automatic colour `col` as the chart's style paints it.
fn automatic(ctx: &Ctx, c: &Chart, col: Rgba) -> Paint {
    intense_fill(ctx, c).map_or(Paint::Color(col), |f| Paint::Fill(Box::new(f.clone()), col))
}

/// Colour `i` of a chart whose `c:style` is of one colour: of each eight styles the first is grey
/// and the last six are the accents', darkest first.
fn one_colour_style(ctx: &Ctx, c: &Chart, i: usize) -> Option<Rgba> {
    let slot = match c.look()?.style.checked_sub(1)? % 8 {
        1 => return None,
        0 => SchemeSlot::Tx1,
        k => *SLOTS.get(k as usize - 2)?,
    };
    let base = ctx.color(&ColorRef::scheme(slot), None);
    let points = c.series.first().map_or(0, |s| s.values.len());
    let last = || c.look().into_iter().flat_map(|l| &l.series).filter_map(|s| s.index).filter(|k| *k < 1000).max().map_or(0, |k| k + 1);
    let n = if c.series.len() == 1 && c.vary_colors { points } else { c.series.len().max(last()) }.max(1);
    // From 70 % shade to 70 % tint, evenly.
    let at = (i.min(n) + 1) as f64 / (n + 1) as f64 * 1.4 - 0.7;
    let keep = ((1.0 - at.abs()) * 100_000.0) as i32;
    let grey = slot == SchemeSlot::Tx1;
    Some(deckcraft_color::apply(
        base,
        &[if at < 0.0 && !grey {
            ColorTransform::Shade(keep)
        } else {
            ColorTransform::Tint(if grey { 100_000 - (i.min(n) * 60_000 / n) as i32 } else { keep })
        }],
    ))
}

/// A series' one colour (lines, areas, markers): its solid fill, a pattern's foreground, else the
/// palette's.
pub(crate) fn series_fill(ctx: &Ctx, c: &Chart, i: usize, s: Option<&deckcraft_model::chart::Series>) -> Rgba {
    match s.and_then(|s| s.fill.as_ref()) {
        Some(Fill::Solid { color: cc }) => ctx.color(cc, None),
        Some(Fill::Pattern(p)) => ctx.color(&p.fg, None),
        Some(Fill::Gradient(g)) => middle(ctx, g).unwrap_or_else(|| own_color(ctx, c, i)),
        _ => own_color(ctx, c, i),
    }
}

/// The colour of a gradient's stop nearest its middle, for what can only be of one colour.
fn middle(ctx: &Ctx, g: &deckcraft_model::style::Gradient) -> Option<Rgba> {
    g.stops.iter().min_by(|a, b| (a.pos - 0.5).abs().total_cmp(&(b.pos - 0.5).abs())).map(|s| ctx.color(&s.color, None))
}

/// How a bar, or its legend key, is painted.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Paint {
    Color(Rgba),
    /// A preset pattern: name, foreground, background.
    Pattern(String, Rgba, Rgba),
    /// A gradient, and the colour that stands for it: `phClr` in a theme's fill, and all there is
    /// on a solid bar.
    Fill(Box<Fill>, Rgba),
    /// `a:noFill`: only the outline, if any, shows.
    Nothing,
    /// A line series' legend key: its colour and width, and whether it carries a marker.
    Line(Rgba, f64, bool, Option<Box<deckcraft_model::style::Line>>),
}

impl Paint {
    /// The one colour that stands for it, for the sides of a solid.
    pub(crate) fn one_color(&self) -> Option<Rgba> {
        match self {
            Paint::Color(c) | Paint::Pattern(_, c, _) | Paint::Fill(_, c) | Paint::Line(c, ..) => Some(*c),
            Paint::Nothing => None,
        }
    }
}

/// The paint of fill `f` as a bar or legend key draws it; the palette's `fallback` when the file
/// gives none (or one a bar can't show).
fn paint_of(ctx: &Ctx, f: Option<&Fill>, fallback: Paint) -> Paint {
    match f {
        Some(Fill::Solid { color: cc }) => Paint::Color(ctx.color(cc, None)),
        Some(Fill::Pattern(p)) => Paint::Pattern(p.preset.clone(), ctx.color(&p.fg, None), ctx.color(&p.bg, None)),
        Some(Fill::None) => Paint::Nothing,
        Some(Fill::Gradient(g)) if !g.stops.is_empty() => Paint::Fill(Box::new(Fill::Gradient(g.clone())), middle(ctx, g).unwrap_or(Rgba::BLACK)),
        _ => fallback,
    }
}

/// Fill `path` (in the space `m` maps to the output) with `p`.
pub(crate) fn fill_shape(ctx: &mut RenderContext, rctx: &Ctx, p: &Paint, path: &BezPath, alpha: f64, m: Affine) {
    match p {
        Paint::Color(c) | Paint::Line(c, ..) => {
            ctx.set_transform(m);
            ctx.set_paint(color(*c, alpha));
            ctx.fill_path(path);
        }
        Paint::Fill(f, c) => {
            let mode = deckcraft_geom::preset::FillMode::Norm;
            crate::paint::fill_path(ctx, rctx, f, Some(*c), path, path.bounding_box(), m, mode, alpha, rctx.pres);
            ctx.set_transform(m);
        }
        Paint::Pattern(name, fg, bg) => {
            crate::pattern::fill(ctx, name, *fg, *bg, alpha, path, m);
            ctx.set_transform(m);
        }
        Paint::Nothing => {}
    }
}

/// Fill `r` (in the space `m` maps to the output) with `p`.
fn fill_with(ctx: &mut RenderContext, rctx: &Ctx, p: &Paint, r: Rect, m: Affine) {
    match p {
        Paint::Color(c) => {
            ctx.set_transform(m);
            ctx.set_paint(color(*c, 1.0));
            ctx.fill_rect(&r);
        }
        Paint::Pattern(..) | Paint::Fill(..) => fill_shape(ctx, rctx, p, &r.to_path(0.1), 1.0, m),
        Paint::Nothing => {}
        Paint::Line(c, width, marker, _) => {
            // A short stretch of the series' line through the key's middle, with the marker on it.
            let mid = (r.y0 + r.y1) / 2.0;
            let mut p = BezPath::new();
            p.move_to((r.x0, mid));
            p.line_to((r.x1, mid));
            ctx.set_transform(m);
            ctx.set_paint(color(*c, 1.0));
            ctx.set_stroke(kurbo::Stroke::new(width.min(r.height() * 0.4)));
            ctx.stroke_path(&p);
            if *marker {
                ctx.fill_path(&kurbo::Circle::new(((r.x0 + r.x1) / 2.0, mid), r.height() * 0.3).to_path(0.1));
            }
        }
    }
}

/// A bar series' outline (`c:spPr/a:ln`) where the file gives it a solid colour: colour and width.
fn bar_outline(ctx: &Ctx, s: &deckcraft_model::chart::Series) -> Option<(Rgba, f64)> {
    let l = s.line.as_ref()?;
    match l.fill.as_ref()? {
        Fill::Solid { color: cc } => Some((ctx.color(cc, None), l.width.unwrap_or(0.75).clamp(0.0, 20.0))),
        _ => None,
    }
}

/// Paint of one bar: a `<c:dPt>` fill wins, and a single-series chart that varies colours by point uses one accent per point
/// (not waterfalls, which are never read from a `<c:barChart>`). Pattern fills draw as patterns and
/// `a:noFill` leaves the bar empty, as in PowerPoint.
fn bar_paint(ctx: &Ctx, c: &Chart, si: usize, pi: usize, s: &deckcraft_model::chart::Series, fills: Option<&HashMap<usize, &Fill>>) -> Paint {
    if let Some(f) = fills.and_then(|m| m.get(&pi)) {
        return paint_of(ctx, Some(*f), Paint::Color(series_fill(ctx, c, si, Some(s))));
    }
    if c.vary_colors && c.series.len() == 1 && s.fill.is_none() && c.kind != ChartType::Waterfall {
        return automatic(ctx, c, series_color(ctx, c, pi));
    }
    paint_of(ctx, s.fill.as_ref(), automatic(ctx, c, own_color(ctx, c, si)))
}

/// Paint of pie slice `i`: its `<c:dPt>` fill, else its series', else the palette's. Slices and
/// legend keys share it.
pub(crate) fn pie_slice_paint(ctx: &Ctx, c: &Chart, s: Option<&deckcraft_model::chart::Series>, i: usize) -> Paint {
    let own = s.and_then(|s| s.point_fills.iter().find(|(k, _)| *k == i)).map(|(_, f)| f);
    paint_of(ctx, own.or_else(|| s?.fill.as_ref().filter(|_| c.look().is_some())), automatic(ctx, c, series_color(ctx, c, i)))
}

pub(crate) fn polyline(pts: &[Point]) -> BezPath {
    let mut p = BezPath::new();
    for (k, q) in pts.iter().enumerate() {
        if k == 0 {
            p.move_to(*q);
        } else {
            p.line_to(*q);
        }
    }
    p
}

/// A smoothed line (`c:smooth`) through `pts`: a Catmull-Rom spline as cubic Béziers, the curve
/// PowerPoint draws, passing through every point.
pub(crate) fn smooth_path(pts: &[Point]) -> BezPath {
    let mut p = BezPath::new();
    let Some(first) = pts.first() else { return p };
    p.move_to(*first);
    for k in 0..pts.len() - 1 {
        let p0 = pts[k.saturating_sub(1)];
        let (p1, p2) = (pts[k], pts[k + 1]);
        let p3 = pts[(k + 2).min(pts.len() - 1)];
        let c1 = p1 + (p2 - p0) / 6.0;
        let c2 = p2 - (p3 - p1) / 6.0;
        p.curve_to(c1, c2, p2);
    }
    p
}

/// A line series' colour: its line's own (where PowerPoint keeps it), else its fill's, else the
/// palette's.
pub(crate) fn series_line(ctx: &Ctx, c: &Chart, i: usize, s: &deckcraft_model::chart::Series) -> Rgba {
    match s.line.as_ref().and_then(|l| l.fill.as_ref()) {
        Some(Fill::Solid { color: cc }) => ctx.color(cc, None),
        _ => series_fill(ctx, c, i, Some(s)),
    }
}

pub(crate) struct LabelStyle<'a> {
    pub(crate) size: f64,
    pub(crate) align: Align,
    pub(crate) anchor: Anchor,
    pub(crate) col: Rgba,
    pub(crate) bold: bool,
    pub(crate) face: Face<'a>,
}

pub(crate) fn label(ctx: &mut RenderContext, rctx: &Ctx, m: Affine, text: &str, r: Rect, style: LabelStyle<'_>) {
    let LabelStyle { size, align, anchor, col, bold, face } = style;
    let mut body = TextBody::from_text(text);
    body.body.inset_l = Some(0.0);
    body.body.inset_r = Some(0.0);
    body.body.inset_t = Some(0.0);
    body.body.inset_b = Some(0.0);
    body.body.anchor = Some(anchor);
    body.body.wrap = Some(false);
    for p in &mut body.paragraphs {
        p.props.align = Some(align);
        p.props.bullet = Some(Bullet::None);
        p.props.margin_left = Some(0.0);
        p.props.indent = Some(0.0);
        for run in &mut p.runs {
            face.set(&mut run.props);
            run.props.size = Some(size);
            run.props.bold = Some(bold);
            run.props.fill = Some(Fill::solid(ColorRef::rgb(col)));
        }
    }
    let tmp = Shape { text: Some(body.clone()), ..Default::default() };
    crate::draw_text(
        ctx,
        rctx,
        &tmp,
        &body,
        m,
        &deckcraft_text::Opts { rect: r, fields: &deckcraft_text::NoFields, prompt_color: None, no_shrink: false },
    );
}

fn fmt_num(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 { format!("{}", v.round() as i64) } else { format!("{v:.1}") }
}

/// A scatter or bubble chart's value x axis (min, max, major unit): one scale over every series'
/// x values, from zero when they're all positive. `None` for other charts and when there are no x values.
fn value_x_scale(c: &Chart, max_intervals: usize) -> Option<(f64, f64, f64)> {
    if c.series.is_empty() || !c.series.iter().all(|s| matches!(c.series_kind(s), ChartType::Scatter | ChartType::Bubble)) {
        return None;
    }
    let xs = c.series.iter().flat_map(|s| s.x_values.iter().flatten().copied()).filter(|v| v.is_finite());
    let (lo, hi) = xs.fold(None, |r: Option<(f64, f64)>, v| Some(r.map_or((v, v), |(a, b)| (a.min(v), b.max(v)))))?;
    Some(axis_scale(lo.min(0.0), hi, None, None, None, max_intervals, false))
}

/// Where the legend goes for `c:legendPos`, and the plot area left over.
/// `size` is the legend block (width, height); the result is its top-left corner and the plot area.
/// `r` (also the OOXML default and the fallback for unknown values) and `l` are vertical stacks centred
/// on the area, `tr` is a vertical stack in the top-right corner, `t` and `b` are centred rows.
/// An overlaid legend leaves the plot area as it was.
fn legend_layout(pos: &str, size: (f64, f64), area: Rect, base: f64, overlay: bool) -> (Point, Rect) {
    let (lw, lh) = size;
    let gap = base * 0.5;
    let cx = (area.x0 + area.x1) / 2.0;
    let cy = ((area.y0 + area.y1) / 2.0 - lh / 2.0).max(area.y0);
    let mut plot = area;
    let origin = match pos {
        "b" => {
            plot.y1 = area.y1 - lh - gap;
            Point::new(cx - lw / 2.0, area.y1 - lh)
        }
        "t" => {
            plot.y0 = area.y0 + lh + gap;
            Point::new(cx - lw / 2.0, area.y0)
        }
        "l" => {
            plot.x0 = area.x0 + lw + gap;
            Point::new(area.x0, cy)
        }
        "tr" => {
            plot.x1 = area.x1 - lw - gap;
            Point::new(area.x1 - lw, area.y0)
        }
        _ => {
            plot.x1 = area.x1 - lw - gap;
            Point::new(area.x1 - lw, cy)
        }
    };
    (origin, if overlay { area } else { plot })
}

/// An axis span to divide by: the span itself when positive, else 1 (no absolute floor, so tiny data keeps its scale).
pub(crate) fn positive_span(s: f64) -> f64 {
    if s > 0.0 && s.is_finite() { s } else { 1.0 }
}

/// The tick values of an axis (min, max, major step), one per step (at most 51).
fn axis_ticks((lo, hi, st): (f64, f64, f64)) -> impl Iterator<Item = f64> {
    let n = if st > 0.0 { (((hi - lo) / st).round() as i64).clamp(1, 50) } else { 1 };
    (0..=n).map(move |k| lo + k as f64 * st)
}

/// Most category-by-series cells one chart draws: Excel's 255 series x 32,000 points per series
/// (8,160,000); ordinary charts hold a few hundred.
const MAX_CHART_CELLS: usize = 255 * 32_000;

/// Whether the independent category and series lists make the drawing loops multiply past the budget.
fn over_cell_budget(c: &Chart) -> bool {
    let ncat = c.categories.len().max(c.series.iter().map(|s| s.values.len()).max().unwrap_or(0));
    cells_over_budget(ncat, c.series.len())
}

fn cells_over_budget(categories: usize, series: usize) -> bool {
    categories.saturating_mul(series.max(1)) > MAX_CHART_CELLS
}

pub fn draw(ctx: &mut RenderContext, rctx: &Ctx, c: &Chart, m: Affine, w: f64, h: f64) {
    if over_cell_budget(c) {
        return;
    }
    // A chart with a theme of its own is drawn in its colours, not the slide's.
    let own = c.look().and_then(|l| l.colors.as_ref().map(|colors| (l, colors)));
    let master = own.map(|(_, colors)| {
        let mut master = deckcraft_model::Master { color_map: rctx.color_map.clone(), ..Default::default() };
        master.theme.fonts = rctx.master.theme.fonts.clone();
        master.theme.colors = colors.clone();
        master
    });
    let own_ctx = own.zip(master.as_ref()).map(|((look, _), master)| {
        let color_map = if look.color_map.is_empty() { rctx.color_map.clone() } else { look.color_map.clone() };
        Ctx {
            pres: rctx.pres,
            master,
            layout: None,
            owner: rctx.owner,
            scheme: master.scheme_with(&color_map),
            colors: master.theme.colors.clone(),
            color_map,
            text_room: rctx.text_room.clone(),
        }
    });
    let rctx = own_ctx.as_ref().unwrap_or(rctx);
    match c.kind {
        // Histograms and Pareto charts are drawn as the column (and line) chart of their bins.
        ChartType::Histogram | ChartType::Pareto => {
            draw_inner(ctx, rctx, &c.histogram_view(), ChartFrame { transform: m, width: w, height: h, boxes: None })
        }
        ChartType::BoxWhisker => {
            let (view, boxes) = crate::chartex::box_view(c);
            draw_inner(ctx, rctx, &view, ChartFrame { transform: m, width: w, height: h, boxes: Some(&boxes) });
        }
        _ => draw_inner(ctx, rctx, c, ChartFrame { transform: m, width: w, height: h, boxes: None }),
    }
}

/// The fill and outline of a part of the chart.
fn draw_box(ctx: &mut RenderContext, rctx: &Ctx, look: &deckcraft_model::chart_look::BoxLook, r: Rect, m: Affine) {
    let path = r.to_path(0.1);
    if let Some(f) = &look.fill {
        crate::paint::fill_path(ctx, rctx, f, None, &path, r, m, deckcraft_geom::preset::FillMode::Norm, 1.0, rctx.pres);
    }
    if let Some(l) = look.line.as_ref().filter(|l| !matches!(l.fill, None | Some(Fill::None))) {
        crate::stroke(ctx, rctx, l, None, &path, None, m, l.width.unwrap_or(0.75), 1.0);
    }
}

struct ChartFrame<'a> {
    transform: Affine,
    width: f64,
    height: f64,
    boxes: Option<&'a crate::chartex::Boxes>,
}

/// PowerPoint's default chart text colour: `tx1` with `lumMod` 65000 and `lumOff` 35000, which
/// is 595959 on a light theme and a light grey on a dark one.
pub fn default_text_color() -> ColorRef {
    use deckcraft_color::ColorTransform;
    ColorRef::scheme(SchemeSlot::Tx1).with(ColorTransform::LumMod(65000)).with(ColorTransform::LumOff(35000))
}

/// The rectangle of a `c:manualLayout` with a place and a size.
fn place(p: deckcraft_model::chart_look::Placed, w: f64, h: f64) -> Option<Rect> {
    let (x, y) = (p.x? * w, p.y? * h);
    let r = Rect::new(x, y, x + p.w? * w, y + p.h? * h).intersect(Rect::new(0.0, 0.0, w, h));
    (r.width() > 1.0 && r.height() > 1.0).then_some(r)
}

fn draw_chart_border(ctx: &mut RenderContext, rctx: &Ctx, c: &Chart, w: f64, h: f64, m: Affine) {
    let Some(line) = c.chart_line.as_ref().filter(|l| !matches!(l.fill, Some(Fill::None))) else {
        return;
    };
    if line.fill.is_none() {
        return;
    }
    let lw = line.width.unwrap_or(0.75);
    if !lw.is_finite() || lw <= 0.0 || w <= 0.0 || h <= 0.0 {
        return;
    }
    let frame = Rect::new(0.0, 0.0, w, h);
    let min_w = 0.5 / crate::geometry::scale_of(m).max(1e-6);
    let sw = lw.max(min_w);
    let inset = (sw * 0.5).min(w * 0.5).min(h * 0.5);
    let border = Rect::new(inset, inset, (w - inset).max(inset), (h - inset).max(inset));
    ctx.set_transform(m);
    ctx.push_clip_layer(&frame.to_path(0.1));
    crate::stroke(ctx, rctx, line, None, &border.to_path(0.1), None, m, lw, 1.0);
    ctx.pop_layer();
}

/// The chart's own text style, which its parts change.
fn chart_style<'a>(rctx: &Ctx, c: &'a Chart, w: f64, h: f64) -> Style<'a> {
    let Some(look) = c.look() else {
        // Text without a colour of its own takes PowerPoint's default for a new chart, the theme's
        // text colour at lumMod 65 % / lumOff 35 % (595959 on a light theme, light grey on a dark
        // one), so a chart on a dark theme is readable (a fixed grey used to vanish there), and a
        // size that suits the chart.
        let col = rctx.color(c.text_color.as_ref().unwrap_or(&default_text_color()), None);
        return Style { size: c.text_size.unwrap_or_else(|| (h.min(w) / 22.0).clamp(7.0, 18.0)), bold: false, col, face: Face::default() };
    };
    // A file that says nothing means 10 pt in the theme's text colour.
    Style { size: 10.0, bold: false, col: rctx.color(&ColorRef::scheme(SchemeSlot::Tx1), None), face: Face::default() }.with(rctx, &look.text)
}

/// The title, laid out where it goes.
struct Title {
    layout: deckcraft_text::TextLayout,
    rect: Rect,
    /// The fill and outline go around the text.
    around: Rect,
    clip: Rect,
}

impl Title {
    fn draw(&self, ctx: &mut RenderContext, rctx: &Ctx, c: &Chart, m: Affine) {
        if let Some(look) = c.look() {
            draw_box(ctx, rctx, &look.title_box, self.around, m);
        }
        ctx.set_transform(m);
        ctx.push_clip_layer(&self.clip.to_path(0.1));
        crate::draw_layout(ctx, &self.layout, self.rect, m);
        ctx.pop_layer();
    }
}

/// The title and the room it leaves for the rest of the chart.
fn place_title(rctx: &Ctx, c: &Chart, (w, h): (f64, f64), base: Style<'_>) -> (Rect, Option<Title>) {
    let mut area = Rect::new(w * 0.04, h * 0.04, w * 0.96, h * 0.96);
    let Some(t) = &c.title else { return (area, None) };
    // A title without a size or weight of its own is bold and a fifth larger than the chart's text,
    // or 18 pt when the file gives that no size either.
    let st = match c.look() {
        Some(look) => Style { size: look.text.size.map_or(18.0, |_| base.size * 1.2), bold: true, ..base }.with(rctx, &look.title),
        None => Style { size: c.title_size.unwrap_or(base.size * 1.4), ..base },
    };
    let mut title_rect = Rect::new(0.0, area.y0, w, h);
    let layout = title_layout(rctx, t, st, title_rect);
    let advance = match c.look() {
        Some(_) => (layout.content_height + st.size * 0.4).min(area.height() * 0.5),
        None => title_advance(area, layout.content_height, st.size, base.size),
    };
    let mut title_clip = Rect::new(0.0, area.y0, w, area.y0 + advance);
    // Where the file puts it: its top-left corner.
    if let Some(at) = c.look().and_then(|l| l.title_at) {
        let left = (w - layout.content_width) / 2.0;
        let shift = kurbo::Vec2::new(at.x.map_or(0.0, |x| x * w - left), at.y.map_or(0.0, |y| y * h - area.y0));
        title_rect = title_rect + shift;
        title_clip = Rect::new(0.0, 0.0, w, h);
    }
    // The plot has its place already, so the title takes all it needs.
    if c.look().is_some_and(|l| l.plot_at.is_some()) {
        title_clip = Rect::new(0.0, 0.0, w, h);
    }
    let (wide, mid) = (layout.content_width / 2.0, title_rect.center().x);
    let around = Rect::new(mid - wide, title_rect.y0, mid + wide, title_rect.y0 + layout.content_height).inflate(st.size * 0.3, st.size * 0.15);
    area.y0 += advance;
    (area, Some(Title { layout, rect: title_rect, around, clip: title_clip }))
}

fn draw_inner(ctx: &mut RenderContext, rctx: &Ctx, c: &Chart, frame: ChartFrame<'_>) {
    let ChartFrame { transform: m, width: w, height: h, boxes } = frame;
    let base_style = chart_style(rctx, c, w, h);
    if let Some(f) = &c.chart_fill {
        crate::paint::fill_path(
            ctx,
            rctx,
            f,
            None,
            &Rect::new(0.0, 0.0, w, h).to_path(0.1),
            Rect::new(0.0, 0.0, w, h),
            m,
            deckcraft_geom::preset::FillMode::Norm,
            1.0,
            rctx.pres,
        );
    }
    draw_chart_border(ctx, rctx, c, w, h, m);
    let (area, title) = place_title(rctx, c, (w, h), base_style);
    let pie = matches!(c.kind, ChartType::Pie | ChartType::Doughnut);
    // Legend placed by `c:legendPos`.
    let waterfall = c.kind == ChartType::Waterfall;
    let legend_style = c.look().map_or(base_style, |l| base_style.with(rctx, &l.legend));
    // Each legend entry: its name, its key's paint and the key's outline.
    let legend_items = build_legend_items(rctx, c, pie, waterfall);
    let legend = LegendDraw { rctx, chart: c, transform: m, items: &legend_items, text: legend_style, size: (w, h) };
    let left = draw_legend(None, &legend, area);
    draw_plot(ctx, rctx, c, ChartFrame { transform: m, width: w, height: h, boxes }, base_style, left);
    // Over the plot, which a title or a legend can overlap.
    draw_legend(Some(&mut *ctx), &legend, area);
    if let Some(t) = title {
        t.draw(ctx, rctx, c, m);
    }
}

/// Everything but the title and the legend, in the room they leave.
fn draw_plot(ctx: &mut RenderContext, rctx: &Ctx, c: &Chart, frame: ChartFrame<'_>, base_style: Style<'_>, mut area: Rect) {
    let ChartFrame { transform: m, width: w, height: h, boxes } = frame;
    let (base, text_col) = (base_style.size, base_style.col);
    let grid = axis_line(rctx, c, c.look().and_then(|l| l.value_axis.grid.as_ref()), Rgba::rgb(0xD9, 0xD9, 0xD9));
    let (pie, waterfall) = (matches!(c.kind, ChartType::Pie | ChartType::Doughnut), c.kind == ChartType::Waterfall);
    if pie {
        let fixed = c.look().and_then(|l| l.plot_at).and_then(|p| place(p, w, h));
        let room = crate::pie::Room { area: fixed.unwrap_or(area), fixed: fixed.is_some(), frame: kurbo::Size::new(w, h) };
        crate::pie::draw(ctx, rctx, c, m, &room, base_style);
        return;
    }
    if matches!(c.kind, ChartType::Funnel | ChartType::Treemap | ChartType::Sunburst | ChartType::RegionMap) {
        crate::chartex::draw(ctx, rctx, c, m, area, base, text_col);
        return;
    }
    if matches!(c.kind, ChartType::Radar | ChartType::FilledRadar) {
        crate::radar::draw(ctx, rctx, c, m, area, base, text_col);
        return;
    }
    let combo = c.kind == ChartType::Combo;
    // Bars are drawn first and lines over them; a combo chart has both.
    let bar_kind = c.series.iter().map(|s| c.series_kind(s)).find(|k| k.is_bar_like());
    let horiz = if combo { bar_kind.is_some_and(ChartType::horizontal) } else { c.kind.horizontal() };
    area = draw_axis_titles(ctx, rctx, &AxisTitleDrawing { chart: c, transform: m, base, text_color: text_col, horiz }, area);
    let (cat, val) = axis_styles(rctx, c, base_style);
    // The plot, or the plot with its labels, where the file puts it.
    let placed = c.look().and_then(|l| l.plot_at);
    let given = placed.and_then(|p| place(p, w, h));
    let inner = given.filter(|_| placed.is_some_and(|p| p.inner));
    if let (Some(r), None) = (given, inner) {
        area = r;
    }
    // As many major units as the value axis has room for labels (PowerPoint's automatic unit).
    let axis_len = match inner {
        Some(r) => {
            if horiz {
                r.width()
            } else {
                r.height()
            }
        }
        None if horiz => area.width() - base * 4.5,
        None => area.height() - base * 1.8,
    };
    let max_intervals = (axis_len / if horiz { val.size * 6.0 } else { val.size * 1.9 }).floor().clamp(2.0, 12.0) as usize;
    // A logarithmic axis is scaled in exponents of its base.
    let log = c.log_axis_scale(max_intervals).map(|sc| (c.y_log_base.unwrap_or(10.0), sc));
    let (min, max, step) = match log {
        Some((_, sc)) => sc,
        None => c.axis_scale(false, max_intervals).unwrap_or_else(|| axis_scale(0.0, 1.0, None, None, None, max_intervals, true)),
    };
    let to_e = |v: f64| match log {
        Some((b, _)) => v.max(f64::MIN_POSITIVE).log(b).max(min - 1.0),
        None => v,
    };
    // A combo chart's secondary value axis, on the right (vertical value axes only).
    let second = if horiz { None } else { c.axis_scale(true, max_intervals) };
    let ticks = axis_ticks;
    // Label gutters as wide as the longest value label.
    let primary_ticks: Vec<f64> = ticks((min, max, step)).map(|k| log.map_or(k, |(b, _)| b.powf(k))).collect();
    let label_w = |sec: bool, sc: (f64, f64, f64)| {
        let vals: Vec<f64> = if sec { ticks(sc).collect() } else { primary_ticks.clone() };
        let names: Vec<String> = vals.iter().map(|v| c.axis_label(sec, *v)).collect();
        let longest = names.iter().max_by_key(|n| n.chars().count());
        let guess = longest.map_or(1, |n| n.chars().count()) as f64 * val.size * 0.55;
        // Some typefaces are wider than that.
        let real = longest.filter(|_| val.face.named()).map_or(0.0, |n| crate::chart_text::measure(rctx, n, val, 1e4).width);
        guess.max(real) + val.size * 0.6
    };
    let val_hidden = c.y_hidden || c.look().is_some_and(|l| l.value_axis.unlabelled());
    let ncat = c.categories.len().max(c.series.iter().map(|s| s.values.len()).max().unwrap_or(0)).max(1);
    // Forecast reserves empty category slots so the line can run past the data. Charts with no
    // forecast keep the old band.
    let (back, fwd) = forecast_pad(c);
    let nspan = ncat as f64 + back + fwd;
    // Scatter and bubble charts have a value x axis: one scale over every series' x values, with its
    // own tick labels in place of category names.
    let xscale = if horiz { None } else { value_x_scale(c, (area.width() * 0.85 / (base * 2.5)).floor().clamp(2.0, 12.0) as usize) };
    let gutters = (
        if val_hidden { base * 0.5 } else { clamp_soft(label_w(false, (min, max, step)), val.size * 1.5, area.width() * 0.3) },
        second.filter(|_| !c.y2_hidden).map(|sc| clamp_soft(label_w(true, sc), val.size * 1.5, area.width() * 0.3)).unwrap_or(0.0),
    );
    let sides = Sides { area, inner, gutters, horiz, nspan, cat, values: (val.size, val_hidden), scatter: xscale.is_some() };
    let (mut plot, tilt) = plot_rect(rctx, c, &sides, h);
    if inner.is_some() {
        area = area.union(plot.inflate(val.size * 6.0, 0.0));
    }
    // Solid bars need room for their depth.
    let view = crate::chart3d::view(c);
    let floor = view.map_or(kurbo::Vec2::ZERO, |v| {
        let long = if horiz { plot.height() } else { plot.width() };
        crate::chart3d::floor(c, v, long / nspan, (plot.width(), plot.height()))
    });
    plot = Rect::new(plot.x0, plot.y0 - floor.y, plot.x1 - floor.x, plot.y1);
    if let Some(f) = &c.plot_fill {
        crate::paint::fill_path(ctx, rctx, f, None, &plot.to_path(0.1), plot, m, deckcraft_geom::preset::FillMode::Norm, 1.0, rctx.pres);
    }
    let span = positive_span(max - min);
    let reversed = c.look().is_some_and(|l| l.value_axis.reversed);
    // Values past the axis limits (fixed ones, or zero on an axis that starts above it) stop at
    // the plot's edge.
    let to_v = |v: f64| {
        let v = to_e(v).max(min).min(max);
        let along = if reversed { (max - v) / span } else { (v - min) / span };
        if horiz { plot.x0 + along * plot.width() } else { plot.y1 - along * plot.height() }
    };
    // A series' value as a position on its own axis.
    let to_axis = |sec: bool, v: f64| match (sec, second) {
        (true, Some((min2, max2, _))) => plot.y1 - (v.max(min2).min(max2) - min2) / positive_span(max2 - min2) * plot.height(),
        _ => to_v(v),
    };
    draw_gridlines(
        ctx,
        &GridlineDrawing {
            rctx,
            chart: c,
            transform: m,
            area,
            plot,
            horiz,
            text: val,
            hidden: val_hidden,
            floor,
            grid,
            min,
            max,
            step,
            log,
            primary_ticks: &primary_ticks,
            second,
            to_v: &to_v,
            to_axis: &to_axis,
        },
    );
    let band = if horiz { plot.height() / nspan } else { plot.width() / nspan };
    // Where category `i`'s band starts along its axis: left to right, or bottom to top on a
    // horizontal bar chart, unless the axis is reversed. The forecast's empty slots stay on
    // their own side of the data.
    let backwards = horiz != c.cat_reversed;
    let slot = |i: usize| if backwards { ncat.saturating_sub(i + 1) as f64 + fwd } else { i as f64 + back };
    let to_x = |v: f64| xscale.map(|(lo, hi, _)| plot.x0 + (v - lo) / positive_span(hi - lo) * plot.width());
    // Where the category axis is, which bars start from.
    let origin = match c.look().map_or("autoZero", |l| l.category_axis.crosses.as_str()) {
        "max" => max,
        "min" => min,
        at => at.parse::<f64>().ok().filter(|v| v.is_finite()).unwrap_or(0.0),
    };
    let zero = match log {
        Some((b, _)) => to_v(b.powf(min)),
        None => to_v(clamp_soft(origin, min, max)),
    };
    draw_category_labels(
        ctx,
        &CategoryLabelDrawing { rctx, chart: c, transform: m, area, plot, horiz, band, slot: &slot, xscale, text: cat, tilt, zero },
    );
    if let Some(b) = boxes {
        crate::chartex::draw_boxes(ctx, rctx, c, b, m, plot, band, horiz, &to_v);
        return;
    }
    // Error bars, drawn over every series: (position across the value axis, from, to, cap length, cap).
    let mut err_marks = draw_bars(
        ctx,
        &BarDrawing {
            rctx,
            chart: c,
            transform: m,
            plot,
            band,
            horiz,
            ncat,
            bar_kind,
            waterfall,
            slot: &slot,
            to_v: &to_v,
            to_axis: &to_axis,
            base,
            text: base_style,
            frame: (w, h),
            solid: view.map(|v| (v, floor)),
            origin,
            reversed,
        },
    );
    // A stock chart's high-low lines and up/down bars (or close dashes) stand in for its series.
    if c.kind == ChartType::Stock {
        for i in 0..ncat {
            crate::radar::stock_marks(ctx, rctx, c, m, plot.x0 + band * (i as f64 + 0.5), band, i, &|v| to_axis(false, v));
        }
    }
    draw_lines(
        ctx,
        &mut LineDrawing {
            chart: c,
            rctx,
            transform: m,
            plot,
            category_count: ncat,
            band,
            slot: &slot,
            to_x: &to_x,
            to_axis: &to_axis,
            zero,
            base,
            text: base_style,
            frame: (w, h),
            outside: &|sec, v| !sec && log.is_none() && (v < min - span * 1e-6 || v > max + span * 1e-6),
            error_marks: &mut err_marks,
        },
    );
    // A category position (0-based, fractional) as a slot, the way `slot` places the bars.
    let slot_at = |x: f64| if backwards { ncat as f64 - 1.0 - x + fwd } else { x + back };
    draw_trendlines(ctx, rctx, c, m, TrendlineLayout { plot, band, slot: &slot_at, xscale, ncat, horiz, base, text_col, to_axis: &to_axis });
    if !err_marks.is_empty() {
        let mut p = BezPath::new();
        for &(mid, a, b, cap, end_cap) in &err_marks {
            // A horizontal bar chart's error bars run across, its value axis being horizontal.
            let pt = |along: f64, across: f64| if horiz { Point::new(along, across) } else { Point::new(across, along) };
            p.move_to(pt(a, mid));
            p.line_to(pt(b, mid));
            if end_cap {
                for e in [a, b] {
                    p.move_to(pt(e, mid - cap));
                    p.line_to(pt(e, mid + cap));
                }
            }
        }
        let own = c.look().and_then(|l| l.series.iter().find_map(|s| s.error_bars.clone()));
        stroke_as(ctx, rctx, own.unwrap_or_default(), (text_col, 0.75), &p, m);
    }
    draw_axis_lines(ctx, rctx, c, m, (plot, zero, horiz));
}

/// Colour and width of an axis' line or its gridlines: `line` where the file gives one, the
/// chart style's grey where it doesn't, `new` on a new chart. `None` for one without a line.
fn axis_line(rctx: &Ctx, c: &Chart, line: Option<&deckcraft_model::style::Line>, new: Rgba) -> Option<(Rgba, f64)> {
    if c.look().is_none() {
        return Some((new, 0.75));
    }
    let grey = || deckcraft_color::apply(rctx.color(&ColorRef::scheme(SchemeSlot::Tx1), None), &[ColorTransform::Tint(75000)]);
    let width = line.and_then(|l| l.width).filter(|w| w.is_finite() && *w > 0.0).unwrap_or(0.75).min(20.0);
    match line.and_then(|l| l.fill.as_ref()) {
        Some(Fill::None) => None,
        Some(Fill::Solid { color }) => Some((rctx.color(color, None), width)),
        _ => Some((grey(), width)),
    }
}

/// The lines of the category axis, where the bars start, and of the value axis.
fn draw_axis_lines(ctx: &mut RenderContext, rctx: &Ctx, c: &Chart, m: Affine, (plot, zero, horiz): (Rect, f64, bool)) {
    let new = Rgba::rgb(0xBF, 0xBF, 0xBF);
    let look = c.look();
    let along = ((zero, plot.y0), (zero, plot.y1));
    let across = ((plot.x0, zero), (plot.x1, zero));
    let mut lines = vec![(if horiz { along } else { across }, axis_line(rctx, c, look.and_then(|l| l.category_axis.line.as_ref()), new))];
    if look.is_some_and(|l| l.category_axis.hidden) {
        lines.clear();
    }
    // A new chart has no line on its value axis.
    if let Some(l) = look.filter(|l| !l.value_axis.hidden && !c.y_hidden) {
        let side = if horiz { ((plot.x0, plot.y1), (plot.x1, plot.y1)) } else { ((plot.x0, plot.y0), (plot.x0, plot.y1)) };
        lines.push((side, axis_line(rctx, c, l.value_axis.line.as_ref(), new)));
    }
    ctx.set_transform(m);
    for ((from, to), line) in lines {
        let Some((col, width)) = line else { continue };
        ctx.set_paint(color(col, 1.0));
        ctx.set_stroke(kurbo::Stroke::new(width));
        ctx.stroke_path(&polyline(&[from.into(), to.into()]));
    }
}

fn auto_plot_bottom(area: Rect, base: f64, inset: f64) -> f64 {
    (area.y1 - base * inset).max(area.y0 + 1.0)
}

fn title_advance(area: Rect, content_height: f64, size: f64, base: f64) -> f64 {
    // Reserve the axis-title band and plot inset too, not just one point below the chart title.
    (content_height + size * 0.4).min((area.height() - base * 3.7 - 1.0).max(0.0))
}

struct LegendDraw<'a, 'ctx> {
    rctx: &'a Ctx<'ctx>,
    chart: &'a Chart,
    transform: Affine,
    items: &'a [(String, Paint, Option<(Rgba, f64)>)],
    text: Style<'a>,
    size: (f64, f64),
}

/// Draw the legend, or only place it without a `ctx`, and return the room it leaves.
fn draw_legend(ctx: Option<&mut RenderContext>, draw: &LegendDraw<'_, '_>, area: Rect) -> Rect {
    let (rctx, c, m) = (draw.rctx, draw.chart, draw.transform);
    let base = draw.text.size;
    let look = c.look();
    // Each entry's text: its own size, weight and colour (`c:legendEntry`) over the legend's.
    let own = |i: usize| c.legend_entries.iter().find(|e| usize::try_from(e.idx).ok() == Some(i));
    let items: Vec<LegendItem> = draw
        .items
        .iter()
        .enumerate()
        .filter(|(i, _)| look.is_none_or(|l| !l.legend_hidden.contains(i)))
        .map(|(i, (name, paint, outline))| {
            let e = own(i);
            let style = Style {
                size: e.and_then(|e| e.size).filter(|v| v.is_finite() && *v > 0.0).map_or(base, |v| v.min(400.0)),
                bold: e.and_then(|e| e.bold).unwrap_or(draw.text.bold),
                col: e.and_then(|e| e.color.as_ref()).map_or(draw.text.col, |cr| rctx.color(cr, None)),
                face: draw.text.face,
            };
            let width = crate::chart_text::measure(rctx, name, style, 1e4).width + style.size * 0.9;
            // A line shows its dashes, so it needs some length.
            let key = style.size * if matches!(paint, Paint::Line(_, _, _, Some(_))) { 2.2 } else { 0.7 };
            LegendItem { name, paint, outline, style, key, width: width + key }
        })
        .collect();
    let mut items = items;
    let Some(pos) = c.legend.as_ref().filter(|_| !items.is_empty()) else { return area };
    let side = matches!(pos.as_str(), "l" | "r" | "tr");
    let widest = items.iter().map(|i| i.width).fold(0.0, f64::max);
    let stack = items.iter().map(|i| i.style.size * 1.5).sum::<f64>();
    if side && listed_backwards(c) {
        items.reverse();
    }
    let line = items.iter().map(|i| i.style.size).fold(base, f64::max) * 1.4;
    // Placed by hand: a list when it is tall enough for one, else in rows.
    let hand = look.and_then(|l| l.legend_at).and_then(|p| place(p, draw.size.0, draw.size.1));
    let one_row = items.iter().map(|i| i.width).sum::<f64>();
    let vertical = hand.map_or(side, |r| r.height() >= stack * 0.75 && (one_row > r.width() || r.height() > r.width()));
    let limit = hand.map_or(draw.size.0 * 0.9, |r| r.width() + base * 0.5);
    if let Some(r) = hand.filter(|_| !vertical) {
        // The box was made to hold them: the gaps close up before a row goes past its bottom.
        let held = (r.height() / line).round().max(1.0) as usize;
        let closer = |by: f64| items.iter().map(|i| LegendItem { width: i.width - i.style.size * by, ..*i }).collect::<Vec<_>>();
        let fits = |by: &f64| legend_rows(&closer(*by), limit).len() <= held;
        if let Some(by) = [0.0, 0.1, 0.2, 0.3, 0.4].into_iter().find(fits) {
            items = closer(by);
        }
    }
    let rows = if vertical { vec![] } else { legend_rows(&items, limit) };
    let size = if vertical {
        (widest.min(draw.size.0 * 0.4), stack)
    } else {
        (rows.iter().map(|r| r.iter().map(|i| i.width).sum::<f64>()).fold(0.0, f64::max), line * rows.len() as f64)
    };
    let (origin, plot_area) = legend_layout(pos, size, area, base, c.legend_overlay);
    let Some(ctx) = ctx else { return plot_area };
    let origin = hand.map_or(origin, |r| r.origin());
    if let Some(look) = look {
        draw_box(ctx, rctx, &look.legend_box, hand.unwrap_or_else(|| Rect::from_origin_size(origin, size)), m);
    }
    if vertical {
        let mut y = origin.y;
        // Spread over the height it was given.
        let step = hand.map_or(1.0, |r| (r.height() / stack).clamp(0.75, 3.0));
        for i in &items {
            i.draw(ctx, rctx, m, Point::new(origin.x, y));
            y += i.style.size * 1.5 * step;
        }
    } else {
        for (k, row) in rows.iter().enumerate() {
            let wide: f64 = row.iter().map(|i| i.width).sum();
            let mut x = origin.x + (hand.map_or(size.0, |r| r.width()) - wide).max(0.0) / 2.0;
            for i in row {
                i.draw(ctx, rctx, m, Point::new(x, origin.y + line * k as f64));
                x += i.width;
            }
        }
    }
    plot_area
}

/// Whether a legend beside the chart lists its series from the last to the first, which is how
/// they are seen from top to bottom.
fn listed_backwards(c: &Chart) -> bool {
    match c.kind {
        ChartType::StackedColumn | ChartType::PercentColumn | ChartType::StackedArea => true,
        ChartType::Bar => !c.cat_reversed,
        // The bars of a combo chart decide its direction, as when it is drawn.
        ChartType::Combo => {
            let bars = c.series.iter().map(|s| c.series_kind(s)).find(|k| k.is_bar_like());
            bars == Some(ChartType::Bar) && !c.cat_reversed
        }
        _ => false,
    }
}

struct LegendItem<'a> {
    name: &'a str,
    paint: &'a Paint,
    outline: &'a Option<(Rgba, f64)>,
    style: Style<'a>,
    /// Width of the key, and of it all.
    key: f64,
    width: f64,
}

impl LegendItem<'_> {
    fn draw(&self, ctx: &mut RenderContext, rctx: &Ctx, m: Affine, at: Point) {
        let Style { size: sz, bold, col, face } = self.style;
        let key = Rect::new(at.x, at.y + sz * 0.3, at.x + self.key, at.y + sz);
        if let Paint::Line(col, width, marker, Some(line)) = self.paint {
            let mid = key.center();
            let own = deckcraft_model::style::Line { width: Some(width.min(sz * 0.4)), ..(**line).clone() };
            stroke_as(ctx, rctx, own, (*col, *width), &polyline(&[(key.x0, mid.y).into(), (key.x1, mid.y).into()]), m);
            if *marker {
                ctx.set_transform(m);
                ctx.set_paint(color(*col, 1.0));
                ctx.fill_path(&kurbo::Circle::new(mid, sz * 0.22).to_path(0.1));
            }
        } else {
            fill_with(ctx, rctx, self.paint, key, m);
        }
        if let Some((oc, ow)) = self.outline.filter(|o| o.1 > 0.0) {
            ctx.set_transform(m);
            ctx.set_paint(color(oc, 1.0));
            ctx.set_stroke(kurbo::Stroke::new(ow.min(sz * 0.2)));
            ctx.stroke_path(&key.to_path(0.1));
        }
        label(
            ctx,
            rctx,
            m,
            self.name,
            Rect::new(at.x + self.key + sz * 0.3, at.y, at.x + self.width + sz * 0.4, at.y + sz * 1.3),
            LabelStyle { size: sz, align: Align::Left, anchor: Anchor::Middle, col, bold, face },
        );
    }
}

/// The entries of a legend in rows of at most `limit`.
fn legend_rows<'a, 'b>(items: &'a [LegendItem<'b>], limit: f64) -> Vec<Vec<&'a LegendItem<'b>>> {
    let mut rows: Vec<Vec<&LegendItem>> = vec![];
    let mut used = f64::INFINITY;
    for i in items {
        if used + i.width > limit {
            rows.push(vec![]);
            used = 0.0;
        }
        used += i.width;
        if let Some(row) = rows.last_mut() {
            row.push(i);
        }
    }
    rows
}

fn build_legend_items(rctx: &Ctx, c: &Chart, pie: bool, waterfall: bool) -> Vec<(String, Paint, Option<(Rgba, f64)>)> {
    if waterfall {
        ["Increase", "Decrease", "Total"].iter().enumerate().map(|(i, n)| (n.to_string(), Paint::Color(series_color(rctx, c, i)), None)).collect()
    } else if matches!(c.kind, ChartType::Treemap | ChartType::Sunburst) {
        // A hierarchy's legend names its top-level groups.
        c.category_tree().iter().enumerate().map(|(i, n)| (n.name.clone(), Paint::Color(series_color(rctx, c, i)), None)).collect()
    } else if matches!(c.kind, ChartType::Funnel | ChartType::RegionMap) {
        // A map draws its own colour scale.
        vec![]
    } else if pie {
        c.categories.iter().enumerate().map(|(i, n)| (n.clone(), pie_slice_paint(rctx, c, c.series.first(), i), None)).collect()
    } else {
        // A trendline has an entry too, after every series'.
        let trends = c.look().into_iter().flat_map(|look| {
            let lines = c.series.iter().zip(&look.series).flat_map(|(s, l)| s.trendlines.iter().take(8).map(move |t| (s, l, t)).zip(0usize..));
            lines.map(|((s, l, t), k)| {
                let own = l.trendlines.get(k).and_then(Option::as_ref);
                let col = match own.and_then(|l| l.fill.as_ref()) {
                    Some(Fill::Solid { color }) => rctx.color(color, None),
                    _ => Rgba::BLACK,
                };
                let width = own.and_then(|l| l.width).filter(|w| w.is_finite() && *w > 0.0).unwrap_or(0.75).min(20.0);
                (
                    t.name.clone().unwrap_or_else(|| format!("{} ({})", t.kind.english(), s.name)),
                    Paint::Line(col, width, false, Some(Box::new(own.cloned().unwrap_or_default()))),
                    None,
                )
            })
        });
        c.series
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let k = c.series_kind(s);
                let line = !k.is_bar_like() && !matches!(k, ChartType::Area | ChartType::StackedArea | ChartType::FilledRadar);
                if matches!(k, ChartType::Line | ChartType::LineMarkers | ChartType::StackedLine | ChartType::Radar) {
                    let lw = s.line.as_ref().and_then(|l| l.width).filter(|w| w.is_finite() && *w > 0.0).unwrap_or(2.25).clamp(0.25, 20.0);
                    (
                        s.name.clone(),
                        Paint::Line(
                            series_line(rctx, c, i, s),
                            lw,
                            k == ChartType::LineMarkers || (k == ChartType::Radar && s.marker.is_some()),
                            c.look().and_then(|l| l.series.get(i)).map(|l| Box::new(l.line.clone().unwrap_or_default())),
                        ),
                        None,
                    )
                } else if line {
                    (s.name.clone(), Paint::Color(series_line(rctx, c, i, s)), None)
                } else if k.is_bar_like() {
                    let paint = if c.vary_colors && c.series.len() == 1 && s.fill.is_none() {
                        automatic(rctx, c, series_color(rctx, c, i))
                    } else {
                        paint_of(rctx, s.fill.as_ref(), automatic(rctx, c, own_color(rctx, c, i)))
                    };
                    (s.name.clone(), paint, bar_outline(rctx, s))
                } else {
                    (s.name.clone(), paint_of(rctx, s.fill.as_ref(), automatic(rctx, c, own_color(rctx, c, i))), None)
                }
            })
            .chain(trends)
            .collect()
    }
}

struct GridlineDrawing<'a, 'ctx> {
    rctx: &'a Ctx<'ctx>,
    chart: &'a Chart,
    transform: Affine,
    area: Rect,
    plot: Rect,
    horiz: bool,
    /// The value labels' text, and whether there are any.
    text: Style<'a>,
    hidden: bool,
    /// How far back the walls of a 3-D chart are.
    floor: kurbo::Vec2,
    /// Colour and width of the gridlines.
    grid: Option<(Rgba, f64)>,
    min: f64,
    max: f64,
    step: f64,
    log: Option<(f64, (f64, f64, f64))>,
    primary_ticks: &'a [f64],
    second: Option<(f64, f64, f64)>,
    to_v: &'a dyn Fn(f64) -> f64,
    to_axis: &'a dyn Fn(bool, f64) -> f64,
}

fn draw_gridlines(ctx: &mut RenderContext, draw: &GridlineDrawing<'_, '_>) {
    let rctx = draw.rctx;
    let c = draw.chart;
    let m = draw.transform;
    let area = draw.area;
    let plot = draw.plot;
    let horiz = draw.horiz;
    let Style { size: base, bold, col: text_col, face } = draw.text;
    let min = draw.min;
    let max = draw.max;
    let step = draw.step;
    let log = draw.log;
    let primary_ticks = draw.primary_ticks;
    let second = draw.second;
    let to_v = draw.to_v;
    let to_axis = draw.to_axis;
    let ticks = axis_ticks;
    // Minor gridlines, under the major ones: five to a major unit.
    if c.minor_gridlines {
        let minor = step / 5.0;
        let n = if minor > 0.0 { (((max - min) / minor).round() as i64).clamp(1, 500) } else { 1 };
        let mut g = BezPath::new();
        for k in (0..=n).filter(|k| k % 5 != 0) {
            // On a logarithmic axis `min`, `max` and `step` are exponents of the base.
            let e = min + k as f64 * minor;
            let pos = to_v(log.map_or(e, |(b, _)| b.powf(e)));
            if horiz {
                g.move_to((pos, plot.y0));
                g.line_to((pos, plot.y1));
            } else {
                g.move_to((plot.x0, pos));
                g.line_to((plot.x1, pos));
            }
        }
        ctx.set_transform(m);
        ctx.set_paint(color(Rgba::rgb(0xF2, 0xF2, 0xF2), 1.0));
        ctx.set_stroke(kurbo::Stroke::new(0.75));
        ctx.stroke_path(&g);
    }
    // Gridlines and value labels.
    for &v in primary_ticks {
        let pos = to_v(v);
        let text = if draw.hidden { String::new() } else { c.axis_label(false, v) };
        let mut g = BezPath::new();
        if horiz {
            g.move_to((pos, plot.y0));
            g.line_to((pos, plot.y1));
            label(
                ctx,
                rctx,
                m,
                &text,
                Rect::new(pos - 30.0, plot.y1 + 2.0, pos + 30.0, plot.y1 + base * 1.5),
                LabelStyle { size: base, align: Align::Center, anchor: Anchor::Top, col: text_col, bold, face },
            );
        } else {
            g.move_to((plot.x0, pos));
            g.line_to((plot.x1, pos));
            label(
                ctx,
                rctx,
                m,
                &text,
                Rect::new(area.x0, pos - base, plot.x0 - base * 0.4, pos + base),
                LabelStyle { size: base, align: Align::Right, anchor: Anchor::Middle, col: text_col, bold, face },
            );
        }
        if let Some((col, width)) = draw.grid.filter(|_| c.gridlines) {
            ctx.set_transform(m);
            ctx.set_paint(color(col, 1.0));
            ctx.set_stroke(kurbo::Stroke::new(width));
            if draw.floor != kurbo::Vec2::ZERO {
                let (from, to) = if horiz { ((pos, plot.y1), (pos, plot.y0)) } else { ((plot.x0, pos), (plot.x1, pos)) };
                g = crate::chart3d::gridline(from.into(), to.into(), draw.floor);
            }
            ctx.stroke_path(&g);
        }
    }
    // The secondary axis' labels, on the right, without gridlines of their own.
    if let Some(sc) = second.filter(|_| !c.y2_hidden) {
        for v in ticks(sc) {
            let pos = to_axis(true, v);
            label(
                ctx,
                rctx,
                m,
                &c.axis_label(true, v),
                Rect::new(plot.x1 + base * 0.4, pos - base, area.x1, pos + base),
                LabelStyle { size: base, align: Align::Left, anchor: Anchor::Middle, col: text_col, bold, face },
            );
        }
    }
}

struct CategoryLabelDrawing<'a, 'ctx> {
    rctx: &'a Ctx<'ctx>,
    chart: &'a Chart,
    transform: Affine,
    area: Rect,
    plot: Rect,
    horiz: bool,
    band: f64,
    slot: &'a dyn Fn(usize) -> f64,
    xscale: Option<(f64, f64, f64)>,
    text: Style<'a>,
    tilt: Option<crate::chart_text::Tilt<'a>>,
    /// The axis line, where labels next to the axis go.
    zero: f64,
}

fn draw_category_labels(ctx: &mut RenderContext, draw: &CategoryLabelDrawing<'_, '_>) {
    let (rctx, c, m, plot) = (draw.rctx, draw.chart, draw.transform, draw.plot);
    let Style { size: base, bold, col, face } = draw.text;
    if let Some(sc) = draw.xscale {
        for v in axis_ticks(sc) {
            let pos = plot.x0 + (v - sc.0) / positive_span(sc.1 - sc.0) * plot.width();
            label(
                ctx,
                rctx,
                m,
                &fmt_num(v),
                Rect::new(pos - 30.0, plot.y1 + 3.0, pos + 30.0, plot.y1 + base * 1.6),
                LabelStyle { size: base, align: Align::Center, anchor: Anchor::Top, col, bold, face },
            );
        }
        return;
    }
    let look = c.look().map(|l| &l.category_axis);
    if look.is_some_and(deckcraft_model::chart_look::AxisLook::unlabelled) {
        return;
    }
    let shown = |every: usize| (0..crate::chart_text::categories(c)).step_by(every.max(1));
    if draw.horiz {
        // A line each at most; when the bars are thinner than a line, some are left out.
        let every = look.and_then(|l| l.skip).unwrap_or_else(|| (base * 1.1 / draw.band.max(1e-6)).ceil().clamp(1.0, 1e6) as usize);
        let width = (plot.x0 - base * 0.4 - draw.area.x0).max(1.0);
        for i in shown(every) {
            let mid = plot.y0 + draw.band * ((draw.slot)(i) + 0.5);
            let name = category(c, i);
            let tall = crate::chart_text::measure(rctx, &name, draw.text, width).height;
            let r = Rect::new(plot.x0 - base * 0.4 - width, mid - tall / 2.0, plot.x0 - base * 0.4, mid + tall / 2.0);
            crate::draw_layout(ctx, &crate::chart_text::lay(rctx, &name, draw.text, Align::Right, r, true), r, m);
        }
        return;
    }
    let Some(tilt) = &draw.tilt else { return };
    // Next to an axis line that isn't at the bottom (there are negative values), unless the file
    // sends them down.
    let y = if look.is_some_and(|l| l.labels == "nextTo") { draw.zero.min(plot.y1) } else { plot.y1 };
    for i in shown(tilt.every) {
        let x = plot.x0 + draw.band * ((draw.slot)(i) + 0.5);
        crate::chart_text::draw_category(ctx, rctx, m, &category(c, i), tilt, (x, y + 3.0, draw.band));
    }
    draw_outer_categories(ctx, draw, plot.y1 + 3.0 + tilt.height);
}

/// The outer levels of categories in several levels, a row each from `top` down, every name in the
/// middle of the categories it holds and set apart from the next.
fn draw_outer_categories(ctx: &mut RenderContext, draw: &CategoryLabelDrawing<'_, '_>, top: f64) {
    let (rctx, c, m, plot) = (draw.rctx, draw.chart, draw.transform, draw.plot);
    let Some(look) = c.look() else { return };
    let ncat = crate::chart_text::categories(c);
    let row = draw.text.size * OUTER_ROW;
    let edge = |i: usize, after: bool| {
        // Where category `i` begins or ends, whichever way the axis runs.
        plot.x0 + draw.band * ((draw.slot)(i) + if after != c.cat_reversed { 1.0 } else { 0.0 })
    };
    let mut apart = BezPath::new();
    for (k, level) in look.outer_categories.iter().enumerate() {
        let y = top + row * k as f64;
        for (j, (from, name)) in level.iter().enumerate() {
            let next = level.get(j + 1).map_or(ncat, |n| n.0);
            if *from >= next || next > ncat {
                continue;
            }
            let (a, b) = (edge(*from, false), edge(next - 1, true));
            let r = Rect::new(a.min(b), y, a.max(b), y + row);
            let laid = crate::chart_text::lay(rctx, name, draw.text, Align::Center, r, false);
            crate::draw_layout(ctx, &laid, r, m);
            for x in [a, b] {
                apart.move_to((x, plot.y1));
                apart.line_to((x, y + row));
            }
        }
    }
    if let Some((col, width)) = axis_line(rctx, c, look.category_axis.line.as_ref(), Rgba::BLACK) {
        ctx.set_transform(m);
        ctx.set_paint(color(col, 1.0));
        ctx.set_stroke(kurbo::Stroke::new(width));
        ctx.stroke_path(&apart);
    }
}

/// Height of a row of outer categories, in text sizes.
const OUTER_ROW: f64 = 1.3;

/// The text of the category and value axes.
fn axis_styles<'a>(rctx: &Ctx, c: &'a Chart, base: Style<'a>) -> (Style<'a>, Style<'a>) {
    c.look().map_or((base, base), |l| (base.with(rctx, &l.category_axis.text), base.with(rctx, &l.value_axis.text)))
}

struct Sides<'a> {
    area: Rect,
    /// The plot itself, when the file places it.
    inner: Option<Rect>,
    /// Room for the value labels on the left and on the right.
    gutters: (f64, f64),
    horiz: bool,
    /// Bands along the category axis.
    nspan: f64,
    cat: Style<'a>,
    /// Size of the value labels, and whether they are hidden.
    values: (f64, bool),
    scatter: bool,
}

/// Where the plot goes, with its labels around it, and how the category labels under it fit.
fn plot_rect<'a>(rctx: &Ctx, c: &Chart, s: &Sides<'a>, height: f64) -> (Rect, Option<crate::chart_text::Tilt<'a>>) {
    let (area, cat) = (s.area, s.cat);
    let unlabelled = c.look().is_some_and(|l| l.category_axis.unlabelled());
    if s.horiz {
        let mut long: Vec<String> = (0..crate::chart_text::categories(c)).map(|i| category(c, i)).collect();
        long.sort_by_key(|n| std::cmp::Reverse(n.chars().count()));
        let widest = long.iter().take(6).map(|n| crate::chart_text::measure(rctx, n, cat, area.width() * 0.4).width).fold(0.0, f64::max);
        let gutter = if unlabelled { cat.size * 0.5 } else { widest + cat.size * 0.6 };
        let below = if s.values.1 { 0.5 } else { 1.6 };
        let auto = Rect::new(area.x0 + gutter, area.y0, area.x1, auto_plot_bottom(area, s.values.0, below));
        return (s.inner.unwrap_or(auto), None);
    }
    let x = (area.x0 + s.gutters.0, area.x1 - s.gutters.1);
    let width = s.inner.map_or(x.1 - x.0, |r| r.width());
    let room = s.inner.map_or(area.height() * 0.4, |r| (height - r.y1 - 3.0).max(cat.size * 1.2));
    let tilt = (!unlabelled && !s.scatter).then(|| crate::chart_text::tilt(rctx, c, cat, width / s.nspan, room));
    let outer = c.look().map_or(0.0, |l| l.outer_categories.len() as f64 * OUTER_ROW);
    let below = if unlabelled { 0.5 } else { tilt.as_ref().map_or(0.0, |t| t.height / cat.size + 0.5).max(1.8) + outer };
    let auto = Rect::new(x.0, area.y0, x.1, auto_plot_bottom(area, cat.size, below));
    (s.inner.unwrap_or(auto), tilt)
}

struct AxisTitleDrawing<'a> {
    chart: &'a Chart,
    transform: Affine,
    base: f64,
    text_color: Rgba,
    horiz: bool,
}

fn draw_axis_titles(ctx: &mut RenderContext, rctx: &Ctx, draw: &AxisTitleDrawing<'_>, mut area: Rect) -> Rect {
    let c = draw.chart;
    let m = draw.transform;
    let base = draw.base;
    let horiz = draw.horiz;
    // Axis titles: the left one turned to read upwards, the bottom one centred under the axis.
    // On a horizontal bar chart the category axis is the left one.
    let (left_title, bottom_title) =
        if horiz { (c.axis_titles.0.as_deref(), c.axis_titles.1.as_deref()) } else { (c.axis_titles.1.as_deref(), c.axis_titles.0.as_deref()) };
    // Bold unless the file says otherwise, each in its own axis' style.
    let plain = Style { size: base, bold: true, col: draw.text_color, face: Face::of(c) };
    let of = |first: bool| c.look().map_or(plain, |l| plain.with(rctx, if first { &l.category_axis.title } else { &l.value_axis.title }));
    let (left, bottom) = (of(horiz), of(!horiz));
    let band_h = bottom.size * 1.6;
    if let Some(t) = bottom_title.filter(|t| !t.is_empty()) {
        let r = Rect::new(area.x0, area.y1 - band_h, area.x1, area.y1);
        label(
            ctx,
            rctx,
            m,
            t,
            r,
            LabelStyle { size: bottom.size, align: Align::Center, anchor: Anchor::Bottom, col: bottom.col, bold: bottom.bold, face: bottom.face },
        );
        area.y1 -= band_h + base * 0.3;
    }
    let band_h = left.size * 1.6;
    if let Some(t) = left_title.filter(|t| !t.is_empty()) {
        let (cx, cy) = (area.x0 + band_h / 2.0, (area.y0 + area.y1) / 2.0);
        let turned = m * Affine::translate((cx, cy)) * Affine::rotate(-std::f64::consts::FRAC_PI_2);
        let half = area.height() / 2.0;
        label(
            ctx,
            rctx,
            turned,
            t,
            Rect::new(-half, -band_h / 2.0, half, band_h / 2.0),
            LabelStyle { size: left.size, align: Align::Center, anchor: Anchor::Middle, col: left.col, bold: left.bold, face: left.face },
        );
        area.x0 += band_h + base * 0.3;
    }
    area
}

struct BarDrawing<'a, 'ctx> {
    rctx: &'a Ctx<'ctx>,
    chart: &'a Chart,
    transform: Affine,
    plot: Rect,
    band: f64,
    horiz: bool,
    ncat: usize,
    bar_kind: Option<ChartType>,
    waterfall: bool,
    slot: &'a dyn Fn(usize) -> f64,
    to_v: &'a dyn Fn(f64) -> f64,
    to_axis: &'a dyn Fn(bool, f64) -> f64,
    base: f64,
    text: Style<'a>,
    frame: (f64, f64),
    /// A 3-D chart's view, and how deep its floor is.
    solid: Option<(&'a deckcraft_model::chart_look::View3D, kurbo::Vec2)>,
    /// The value bars start from, and whether the value axis runs backwards.
    origin: f64,
    reversed: bool,
}

struct LineDrawing<'a, 'ctx> {
    chart: &'a Chart,
    rctx: &'a Ctx<'ctx>,
    transform: Affine,
    plot: Rect,
    category_count: usize,
    band: f64,
    slot: &'a dyn Fn(usize) -> f64,
    to_x: &'a dyn Fn(f64) -> Option<f64>,
    to_axis: &'a dyn Fn(bool, f64) -> f64,
    zero: f64,
    base: f64,
    text: Style<'a>,
    frame: (f64, f64),
    /// Whether a value is past the limits of its axis.
    outside: &'a dyn Fn(bool, f64) -> bool,
    error_marks: &'a mut Vec<(f64, f64, f64, f64, bool)>,
}

fn draw_lines(ctx: &mut RenderContext, draw: &mut LineDrawing<'_, '_>) {
    let c = draw.chart;
    let rctx = draw.rctx;
    let m = draw.transform;
    let plot = draw.plot;
    let ncat = draw.category_count;
    let band = draw.band;
    let slot = draw.slot;
    let to_x = draw.to_x;
    let to_axis = draw.to_axis;
    let zero = draw.zero;
    let base = draw.base;
    let err_marks = &mut draw.error_marks;
    // The top of the stack at each category, on the main and the secondary value axis.
    let mut tops = [vec![0.0; ncat], vec![0.0; ncat]];
    for (si, s) in c.series.iter().enumerate() {
        let kind = c.series_kind(s);
        if kind.is_bar_like() || kind == ChartType::Stock {
            continue;
        }
        let sec = c.on_secondary(s);
        let [main, secondary] = &mut tops;
        let acc = if sec { secondary } else { main };
        let stacked = kind.stacked();
        let area_kind = matches!(kind, ChartType::Area | ChartType::StackedArea | ChartType::FilledRadar);
        let col = if area_kind { series_fill(rctx, c, si, Some(s)) } else { series_line(rctx, c, si, s) };
        let series_stats = s.error_bars.as_ref().map(|_| deckcraft_model::chart::SeriesStats::of(&s.values));
        let mut pts = vec![];
        // The top of the stack so far, which a stacked area lies on.
        let mut floor = vec![];
        // Which category each point is of, for its data label.
        let mut at = vec![];
        // Whether the series has any x value, found once rather than per point.
        let any_x = s.x_values.iter().flatten().next().is_some();
        // A stacked area comes down to the one under it where it has no value, so the next one lies on
        // what is drawn.
        let no_value = (stacked && area_kind).then_some(0.0);
        for i in 0..ncat {
            let given = s.values.get(i).copied().flatten();
            let Some(v) = given.or(no_value) else { continue };
            let v = if stacked {
                let base_v = acc.get(i).copied().unwrap_or(0.0);
                if let Some(a) = acc.get_mut(i) {
                    *a += v;
                }
                floor.push(base_v);
                base_v + v
            } else {
                v
            };
            let x = match kind {
                ChartType::Scatter | ChartType::Bubble => {
                    match (s.x_values.get(i).copied().flatten().and_then(to_x), any_x) {
                        (Some(x), _) => x,
                        // No x values at all: the points are numbered 1, 2, 3...
                        (None, false) => to_x(i as f64 + 1.0).unwrap_or(plot.x0 + band * (slot(i) + 0.5)),
                        (None, true) => continue,
                    }
                }
                _ => plot.x0 + band * (slot(i) + 0.5),
            };
            // A place with no value has no error either.
            if given.is_some()
                && let Some((lo, hi)) = s.error_bars.as_ref().and_then(|e| series_stats.as_ref().and_then(|st| e.range_in(st, i, v)))
            {
                err_marks.push((x, to_axis(sec, lo), to_axis(sec, hi), base * 0.4, s.error_bars.as_ref().is_some_and(|e| e.end_cap)));
            }
            pts.push(Point::new(x, to_axis(sec, v)));
            at.push(i);
        }
        // One wholly outside the axis' limits isn't seen, rather than lying along the edge.
        if pts.is_empty() || (c.look().is_some() && s.values.iter().flatten().all(|v| (draw.outside)(sec, *v)) && !stacked) {
            continue;
        }
        let p = if s.smooth && !area_kind && pts.len() > 2 { smooth_path(&pts) } else { polyline(&pts) };
        let own_line = c.look().and_then(|l| l.series.get(si)).and_then(|l| l.line.as_ref());
        ctx.set_transform(m);
        if area_kind {
            let mut a = p.clone();
            if stacked {
                for (top, base_v) in pts.iter().zip(&floor).rev() {
                    a.line_to((top.x, to_axis(sec, *base_v)));
                }
                a.close_path();
            } else if let (Some(l), Some(f)) = (pts.last(), pts.first()) {
                a.line_to((l.x, zero));
                a.line_to((f.x, zero));
                a.close_path();
            }
            // A new chart's areas let the gridlines through; a file's are as opaque as it says.
            let (paint, alpha) = match c.look() {
                Some(_) => (paint_of(rctx, s.fill.as_ref(), automatic(rctx, c, col)), 1.0),
                None => (Paint::Color(col), 0.85),
            };
            fill_shape(ctx, rctx, &paint, &a, alpha, m);
        } else if kind != ChartType::Scatter {
            let lw = s.line.as_ref().and_then(|l| l.width).filter(|w| w.is_finite() && *w > 0.0).unwrap_or(2.25).clamp(0.25, 20.0);
            if let Some(own) = c.look().map(|_| own_line.cloned().unwrap_or_default()) {
                stroke_as(ctx, rctx, own, (col, lw), &p, m);
            } else {
                ctx.set_paint(color(col, 1.0));
                ctx.set_stroke(kurbo::Stroke::new(lw).with_join(kurbo::Join::Round).with_caps(kurbo::Cap::Round));
                ctx.stroke_path(&p);
            }
        } else if let Some(own) = own_line.filter(|l| matches!(l.fill, Some(Fill::Solid { .. }))) {
            stroke_as(ctx, rctx, own.clone(), (col, 2.25), &p, m);
        }
        if matches!(kind, ChartType::LineMarkers | ChartType::Scatter | ChartType::Bubble) {
            ctx.set_paint(color(col, 1.0));
            for q in &pts {
                ctx.fill_path(&kurbo::Circle::new(*q, 3.5).to_path(0.1));
            }
        }
        // A line series that asks for value labels (`c:dLbls/c:showVal`) shows each point's value
        // just above it, as bars do theirs (#2066). Area series keep none (theirs sit inside the
        // area), and scatter and bubble series, which also come here, are left as they were.
        if matches!(kind, ChartType::Line | ChartType::LineMarkers | ChartType::StackedLine) {
            let gap = base * 0.3 + 3.5;
            let default = if c.look().is_some() { "r" } else { "t" };
            for (q, i) in pts.iter().zip(&at) {
                let Some(l) = point_label(c, (si, s), *i, 0.0) else { continue };
                let place =
                    LabelPlace { rect: Rect::from_center_size(*q, (0.0, 0.0)), gap, up: true, negative: false, frame: draw.frame, default, plot };
                draw_point_label(ctx, rctx, m, &l, draw.text, &place);
            }
        }
    }
}

/// Stroke `path` with a line of the file, `col` and `width` standing in for what it leaves out.
fn stroke_as(ctx: &mut RenderContext, rctx: &Ctx, mut line: deckcraft_model::style::Line, (col, width): (Rgba, f64), path: &BezPath, m: Affine) {
    if matches!(line.fill.get_or_insert_with(|| Fill::solid(ColorRef::rgb(col))), Fill::None) {
        return;
    }
    line.join.get_or_insert(deckcraft_model::style::LineJoin::Round);
    let lw = line.width.filter(|w| w.is_finite() && *w >= 0.0).unwrap_or(width).clamp(0.25, 20.0);
    crate::stroke(ctx, rctx, &line, None, path, None, m, lw, 1.0);
}

/// Where a point's label may go: around its mark.
struct LabelPlace<'a> {
    rect: Rect,
    gap: f64,
    /// The mark grows upwards (else to the right).
    up: bool,
    /// Its value is negative, so that it grows the other way.
    negative: bool,
    /// The chart's size, which labels are moved by fractions of.
    frame: (f64, f64),
    /// The position when the file gives none.
    default: &'a str,
    plot: Rect,
}

fn draw_point_label(ctx: &mut RenderContext, rctx: &Ctx, m: Affine, l: &crate::chart_text::PointLabel, text: Style<'_>, p: &LabelPlace<'_>) {
    let st = text.with(rctx, &l.look.text);
    let st = if l.plain { Style { size: st.size * 0.9, ..st } } else { st };
    let width = (p.plot.width() * 0.25).max(st.size * 4.0);
    let size = crate::chart_text::measure(rctx, &l.text, st, width);
    let (r, c, gap) = (p.rect, p.rect.center(), p.gap);
    let (hw, hh) = (size.width / 2.0, size.height / 2.0);
    // A turned label takes the room of its box, turned.
    let turn = l.look.rotation.to_radians();
    let (sin, cos) = (turn.sin().abs(), turn.cos().abs());
    let (hw, hh) = (hw * cos + hh * sin, hw * sin + hh * cos);
    let side = match (l.look.position.as_deref().unwrap_or(p.default), p.negative, p.up) {
        ("outEnd", true, true) => "b",
        ("outEnd", true, false) => "l",
        ("inEnd", true, _) => "inBase",
        ("inBase", true, _) => "inEnd",
        (side, _, _) => side,
    };
    let mut at = match side {
        "ctr" => c,
        "l" => Point::new(r.x0 - gap - hw, c.y),
        "r" => Point::new(r.x1 + gap + hw, c.y),
        "b" => Point::new(c.x, r.y1 + gap + hh),
        "inEnd" if p.up => Point::new(c.x, r.y0 + gap + hh),
        "inEnd" => Point::new(r.x1 - gap - hw, c.y),
        "inBase" if p.up => Point::new(c.x, r.y1 - gap - hh),
        "inBase" => Point::new(r.x0 + gap + hw, c.y),
        "outEnd" if !p.up => Point::new(r.x1 + gap + hw, c.y),
        _ => Point::new(c.x, r.y0 - gap - hh),
    };
    if let Some((x, y)) = l.look.moved {
        at += kurbo::Vec2::new(x * p.frame.0, y * p.frame.1);
    }
    crate::chart_text::centred(ctx, rctx, m, &l.text, st, (at, width, turn));
}

fn draw_bars(ctx: &mut RenderContext, draw: &BarDrawing<'_, '_>) -> Vec<(f64, f64, f64, f64, bool)> {
    let c = draw.chart;
    let rctx = draw.rctx;
    let m = draw.transform;
    let plot = draw.plot;
    let band = draw.band;
    let horiz = draw.horiz;
    let ncat = draw.ncat;
    let bar_kind = draw.bar_kind;
    let waterfall = draw.waterfall;
    let slot = draw.slot;
    let to_v = draw.to_v;
    let to_axis = draw.to_axis;
    let base = draw.base;
    // Drawn over every bar.
    let mut labels: Vec<(crate::chart_text::PointLabel, Rect, bool)> = vec![];
    let mut solids = vec![];
    let depth = draw.solid.map(|(v, floor)| (v, floor / 2.5));
    let mut err_marks: Vec<(f64, f64, f64, f64, bool)> = vec![];
    if let Some(bk) = bar_kind {
        let bars: Vec<(usize, &deckcraft_model::chart::Series)> =
            c.series.iter().enumerate().filter(|(_, s)| c.series_kind(s).is_bar_like()).collect();
        let ns = bars.len().max(1);
        // Gap width and overlap are fractions of one bar's width: a category's band holds its bars
        // (overlapping by `overlap` of a bar between neighbours) plus one gap.
        let gap = c.gap_width.clamp(0.0, 5.0);
        let stacked = bk.stacked();
        let ov = if stacked { 1.0 } else { c.overlap.clamp(-1.0, 1.0) };
        let n = ns as f64;
        let bar = band / (n - (n - 1.0) * ov + gap);
        let step = bar * (1.0 - ov);
        let group = bar + step * (n - 1.0);
        // Series follow one another the way the categories do: from the bottom up on a horizontal
        // bar chart.
        let place = |bi: usize| if horiz == c.cat_reversed { bi } else { ns - 1 - bi };
        // Error bars need each series' mean and spread: worked out once, not per point.
        let stats: Vec<deckcraft_model::chart::SeriesStats> = bars.iter().map(|(_, s)| deckcraft_model::chart::SeriesStats::of(&s.values)).collect();
        // Each series' per-point fills by point (the first for a point wins), not searched per bar.
        let point_fills: Vec<HashMap<usize, &Fill>> = bars
            .iter()
            .map(|(_, s)| {
                let mut m = HashMap::new();
                for (k, f) in &s.point_fills {
                    m.entry(*k).or_insert(f);
                }
                m
            })
            .collect();
        // A waterfall's running bars, worked out once for all its categories.
        let waterfall_bars = if waterfall { c.waterfall_bars() } else { Vec::new() };
        for i in 0..ncat {
            let mut pos_acc = 0.0;
            let mut neg_acc = 0.0;
            let total: f64 = if bk.percent() {
                bars.iter().map(|(_, s)| s.values.get(i).copied().flatten().unwrap_or(0.0).abs()).sum::<f64>().max(1e-9)
            } else {
                1.0
            };
            for (bi, (si, s)) in bars.iter().enumerate() {
                let sec = c.on_secondary(s);
                let v = s.values.get(i).copied().flatten().unwrap_or(0.0) / total;
                let start = band * slot(i) + (band - group) / 2.0 + if stacked { 0.0 } else { step * place(bi) as f64 };
                let (a, b) = if waterfall {
                    waterfall_bars.get(i).copied().unwrap_or_default()
                } else if stacked {
                    if v >= 0.0 {
                        let r = (pos_acc, pos_acc + v);
                        pos_acc += v;
                        r
                    } else {
                        let r = (neg_acc + v, neg_acc);
                        neg_acc += v;
                        r
                    }
                } else {
                    let from = if sec { 0.0 } else { draw.origin };
                    (from.min(v), from.max(v))
                };
                let r = if horiz {
                    Rect::new(to_v(a), plot.y0 + start, to_v(b), plot.y0 + start + bar)
                } else {
                    Rect::new(plot.x0 + start, to_axis(sec, b), plot.x0 + start + bar, to_axis(sec, a))
                }
                .abs();
                // A waterfall colours increases, decreases and totals, and joins each bar's end
                // to the next bar's start.
                let paint = if waterfall {
                    let slot = if c.subtotals.contains(&i) {
                        2
                    } else if b < a {
                        1
                    } else {
                        0
                    };
                    Paint::Color(series_color(rctx, c, slot))
                } else {
                    bar_paint(rctx, c, *si, i, s, point_fills.get(bi))
                };
                if let Some((_, depth)) = depth {
                    // Halfway into the floor, with as much of it before as behind.
                    let Some(col) = paint.one_color() else { continue };
                    solids.push(crate::chart3d::Solid { face: r.abs() + depth * 0.75, color: col, horiz });
                } else {
                    fill_with(ctx, rctx, &paint, r.abs(), m);
                }
                if !waterfall
                    && depth.is_none()
                    && (c.look().is_none() || r.width().min(r.height()) > 1e-6)
                    && let Some((oc, ow)) = bar_outline(rctx, s).filter(|o| o.1 > 0.0)
                {
                    ctx.set_transform(m);
                    ctx.set_paint(color(oc, 1.0));
                    ctx.set_stroke(kurbo::Stroke::new(ow));
                    ctx.stroke_path(&r.abs().to_path(0.1));
                }
                if waterfall && i + 1 < ncat && !horiz {
                    let y = to_v(b);
                    let mut j = BezPath::new();
                    j.move_to((r.x1, y));
                    j.line_to((r.x1 + (band - bar), y));
                    ctx.set_paint(color(Rgba::rgb(0xA6, 0xA6, 0xA6), 1.0));
                    ctx.set_stroke(kurbo::Stroke::new(0.75));
                    ctx.stroke_path(&j);
                }
                if let Some(e) = &s.error_bars {
                    let (end, mid) = if horiz { (if v >= 0.0 { b } else { a }, r.center().y) } else { (if v >= 0.0 { b } else { a }, r.center().x) };
                    if let Some((lo, hi)) = stats.get(bi).and_then(|st| e.range_in(st, i, end)) {
                        let (p0, p1) = if horiz { (to_v(lo), to_v(hi)) } else { (to_axis(sec, lo), to_axis(sec, hi)) };
                        err_marks.push((mid, p0, p1, bar.min(base * 0.8) * 0.5, e.end_cap));
                    }
                }
                if let Some(l) = point_label(c, (*si, s), i, 0.0) {
                    labels.push((l, r + depth.map_or(kurbo::Vec2::ZERO, |(_, d)| d * 0.75), (v < draw.origin) != draw.reversed));
                }
            }
        }
        if let Some((view, depth)) = depth {
            crate::chart3d::draw(ctx, m, &view.shape, depth, solids);
        }
        for (l, rect, negative) in &labels {
            let default = if stacked && c.look().is_some() { "ctr" } else { "outEnd" };
            draw_point_label(
                ctx,
                rctx,
                m,
                l,
                draw.text,
                &LabelPlace { rect: *rect, gap: 2.0, up: !horiz, negative: *negative, frame: draw.frame, default, plot },
            );
        }
    }
    err_marks
}

#[cfg(test)]
mod bar_label_tests {
    use crate::chart_text::point_label;
    use deckcraft_model::chart::{Chart, Series};

    #[test]
    fn missing_bar_values_have_no_label_but_explicit_zero_does() {
        let chart = Chart { data_labels: true, ..Default::default() };
        let series = Series { values: [Some(1.0), None, Some(3.0)].into(), ..Default::default() };

        let labels: Vec<_> = (0..series.values.len()).filter_map(|i| point_label(&chart, (0, &series), i, 0.0).map(|l| l.text)).collect();

        assert_eq!(labels, ["1", "3"]);
        let zero = Series { values: [Some(0.0)].into(), ..Default::default() };
        assert_eq!(point_label(&chart, (0, &zero), 0, 0.0).map(|l| l.text).as_deref(), Some("0"));
    }
}

/// `v` kept within `lo..=hi` without `f64::clamp`'s panic when `lo > hi` (a chart smaller than
/// its label font) or a bound is NaN: the upper bound wins.
pub(crate) fn clamp_soft(v: f64, lo: f64, hi: f64) -> f64 {
    let v = if v < lo { lo } else { v };
    if v > hi { hi } else { v }
}

/// A corner of `plot` whose box stays clear of `pts` (the drawn trendline).
fn caption_at(plot: Rect, box_w: f64, box_h: f64, pts: &[Point], n: usize) -> (f64, f64) {
    let pad = 4.0;
    let shift = n as f64 * (box_h + 2.0);
    let x_right = (plot.x1 - box_w - pad).max(plot.x0 + pad);
    let y_bottom = (plot.y1 - box_h - pad - shift).max(plot.y0 + pad);
    let y_top = (plot.y0 + pad + shift).min(y_bottom);
    let corners = [(plot.x0 + pad, y_top), (x_right, y_top), (plot.x0 + pad, y_bottom), (x_right, y_bottom)];
    let mut best = corners[0];
    let mut best_d = -1.0;
    for (x, y) in corners {
        let mut min_d = f64::MAX;
        for p in pts {
            let dx = if p.x < x {
                x - p.x
            } else if p.x > x + box_w {
                p.x - (x + box_w)
            } else {
                0.0
            };
            let dy = if p.y < y {
                y - p.y
            } else if p.y > y + box_h {
                p.y - (y + box_h)
            } else {
                0.0
            };
            min_d = min_d.min((dx * dx + dy * dy).sqrt());
        }
        if pts.is_empty() {
            min_d = 1.0;
        }
        if min_d > best_d {
            best_d = min_d;
            best = (x, y);
        }
    }
    best
}

fn pad_units(v: Option<f64>) -> f64 {
    v.filter(|v| v.is_finite() && *v > 0.0).map(|v| v.min(3.0)).unwrap_or(0.0)
}

/// Empty category slots reserved for a trendline forecast, capped so the data still fills the plot.
fn forecast_pad(c: &Chart) -> (f64, f64) {
    if matches!(c.kind, ChartType::Scatter | ChartType::Bubble) {
        return (0.0, 0.0);
    }
    let mut back = 0.0_f64;
    let mut fwd = 0.0_f64;
    for s in &c.series {
        if matches!(c.series_kind(s), ChartType::Scatter | ChartType::Bubble) {
            continue;
        }
        for t in s.trendlines.iter().take(8) {
            if t.kind == TrendlineType::MovingAvg {
                continue;
            }
            back = back.max(pad_units(t.backward));
            fwd = fwd.max(pad_units(t.forward));
        }
    }
    (back, fwd)
}

const TREND_INK: [Rgba; 4] = [Rgba::rgb(0x22, 0x22, 0x22), Rgba::rgb(0xB0, 0x30, 0x30), Rgba::rgb(0x1A, 0x5C, 0x7A), Rgba::rgb(0xA0, 0x68, 0x00)];

struct XYMapper<'a> {
    plot: Rect,
    band: f64,
    slot: &'a dyn Fn(f64) -> f64,
    horiz: bool,
    scatter: bool,
    scatter_x: (f64, f64),
    secondary: bool,
    to_axis: &'a dyn Fn(bool, f64) -> f64,
}

fn map_xy(mapper: &XYMapper<'_>, x: f64, y: f64) -> Option<Point> {
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    let value = (mapper.to_axis)(mapper.secondary, y);
    if !value.is_finite() {
        return None;
    }
    let along = if mapper.scatter && mapper.scatter_x.1 > mapper.scatter_x.0 {
        mapper.plot.x0 + (x - mapper.scatter_x.0) / (mapper.scatter_x.1 - mapper.scatter_x.0) * mapper.plot.width()
    } else {
        let origin = if mapper.horiz { mapper.plot.y0 } else { mapper.plot.x0 };
        origin + mapper.band * ((mapper.slot)(x - 1.0) + 0.5)
    };
    if !along.is_finite() {
        return None;
    }
    Some(if mapper.horiz && !mapper.scatter { Point::new(value, along) } else { Point::new(along, value) })
}

/// The part of segment `a`–`b` that lies inside `r`.
fn clip_seg(a: Point, b: Point, r: Rect) -> Option<(Point, Point)> {
    let (mut t0, mut t1) = (0.0, 1.0);
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let p = [-dx, dx, -dy, dy];
    let q = [a.x - r.x0, r.x1 - a.x, a.y - r.y0, r.y1 - a.y];
    for i in 0..4 {
        let (pi, qi) = (p[i], q[i]);
        if pi.abs() < 1e-12 {
            if qi < 0.0 {
                return None;
            }
        } else {
            let t = qi / pi;
            if pi < 0.0 {
                if t > t1 {
                    return None;
                } else if t > t0 {
                    t0 = t;
                }
            } else if t < t0 {
                return None;
            } else if t < t1 {
                t1 = t;
            }
        }
    }
    Some((Point::new(a.x + t0 * dx, a.y + t0 * dy), Point::new(a.x + t1 * dx, a.y + t1 * dy)))
}

struct TrendlineLayout<'a> {
    plot: Rect,
    band: f64,
    slot: &'a dyn Fn(f64) -> f64,
    xscale: Option<(f64, f64, f64)>,
    ncat: usize,
    horiz: bool,
    base: f64,
    text_col: Rgba,
    to_axis: &'a dyn Fn(bool, f64) -> f64,
}

fn draw_trendlines(ctx: &mut RenderContext, rctx: &Ctx, c: &Chart, m: Affine, layout: TrendlineLayout<'_>) {
    let TrendlineLayout { plot, band, slot, xscale, ncat, horiz, base, text_col, to_axis } = layout;
    let mut label_n = 0usize;
    for (si, s) in c.series.iter().enumerate() {
        if s.trendlines.is_empty() {
            continue;
        }
        let kind = c.series_kind(s);
        let scatter = matches!(kind, ChartType::Scatter | ChartType::Bubble);
        let sec = c.on_secondary(s);
        let mut xs = Vec::new();
        let mut ys = Vec::new();
        for i in 0..ncat {
            let Some(y) = s.values.get(i).copied().flatten().filter(|v| v.is_finite()) else { continue };
            let x = if scatter {
                let Some(x) = s.x_values.get(i).copied().flatten().filter(|v| v.is_finite()) else { continue };
                x
            } else {
                (i + 1) as f64
            };
            xs.push(x);
            ys.push(y);
        }
        // The same x extent the scatter marks use, so the fit sits on the points: the chart's
        // value x axis where it has one, else the series' own x values.
        let (sx0, sx1) = if let (true, Some((lo, hi, _))) = (scatter, xscale) {
            (lo, hi)
        } else if scatter {
            let mut lo = f64::MAX;
            let mut hi = f64::MIN;
            for v in s.x_values.iter().copied().flatten().filter(|v| v.is_finite()) {
                lo = lo.min(v);
                hi = hi.max(v);
            }
            (lo, hi)
        } else {
            (0.0, 0.0)
        };
        let mapper = XYMapper { plot, band, slot, horiz, scatter, scatter_x: (sx0, sx1), secondary: sec, to_axis };
        for (ti, t) in s.trendlines.iter().take(8).enumerate() {
            let Some(fit) = t.fit(&xs, &ys) else { continue };
            let (x0, x1) = fit.span(t.forward, t.backward);
            let samples = fit.samples(x0, x1);
            let mut path = BezPath::new();
            let mut prev: Option<Point> = None;
            let mut ink_pts = Vec::new();
            let mut any = false;
            for w in samples.windows(2) {
                let (Some(a), Some(b)) = (map_xy(&mapper, w[0].0, w[0].1), map_xy(&mapper, w[1].0, w[1].1)) else {
                    prev = None;
                    continue;
                };
                let Some((ca, cb)) = clip_seg(a, b, plot) else {
                    prev = None;
                    continue;
                };
                let cont = prev.is_some_and(|p| (p.x - ca.x).abs() < 0.6 && (p.y - ca.y).abs() < 0.6);
                if cont {
                    path.line_to(cb);
                } else {
                    path.move_to(ca);
                    path.line_to(cb);
                }
                prev = Some(cb);
                if ink_pts.len() < 64 {
                    ink_pts.push(ca);
                    ink_pts.push(cb);
                }
                any = true;
            }
            if !any {
                continue;
            }
            ctx.set_transform(m);
            let ink = TREND_INK.get(ti % TREND_INK.len()).copied().unwrap_or(Rgba::rgb(0x22, 0x22, 0x22));
            if let Some(look) = c.look() {
                let own = look.series.get(si).and_then(|l| l.trendlines.get(ti)).cloned().flatten();
                stroke_as(ctx, rctx, own.unwrap_or_default(), (Rgba::BLACK, 0.75), &path, m);
            } else {
                ctx.set_paint(color(ink, 1.0));
                ctx.set_stroke(kurbo::Stroke::new(1.6).with_dashes(0.0, [6.0, 3.5]).with_caps(kurbo::Cap::Round));
                ctx.stroke_path(&path);
            }
            let caption = t.caption(&fit);
            if caption.is_empty() {
                continue;
            }
            let lines = caption.chars().filter(|ch| *ch == '\n').count() + 1;
            let box_h = base * 1.3 * lines as f64 + 2.0;
            let widest = caption.lines().map(|l| l.chars().count()).max().unwrap_or(1) as f64;
            let box_w = clamp_soft(widest * base * 0.62, 48.0, plot.width() * 0.72);
            let (x, y) = caption_at(plot, box_w, box_h, &ink_pts, label_n);
            ctx.set_transform(m);
            ctx.set_paint(color(Rgba::WHITE, 1.0));
            ctx.fill_rect(&Rect::new(x, y, x + box_w, y + box_h));
            label(
                ctx,
                rctx,
                m,
                &caption,
                Rect::new(x, y, x + box_w, y + box_h),
                LabelStyle {
                    size: (base * 0.9).clamp(8.0, 13.0),
                    align: Align::Left,
                    anchor: Anchor::Top,
                    col: text_col,
                    bold: false,
                    face: Face::of(c),
                },
            );
            label_n += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect::new(0.0, 0.0, 400.0, 300.0);

    #[test]
    fn category_by_series_cells_are_budgeted() {
        assert!(!over_cell_budget(&Chart::sample(ChartType::Column)));
        // Excel's maximum chart (255 series x 32,000 points) is within the budget; one more point is not.
        assert_eq!(MAX_CHART_CELLS, 8_160_000);
        assert!(!cells_over_budget(32_000, 255));
        assert!(cells_over_budget(32_001, 255));
        assert!(cells_over_budget(usize::MAX, 2));
    }

    #[test]
    fn tiny_data_gets_several_ticks() {
        let sc = deckcraft_model::chart::axis_scale(1e-13, 5e-13, None, None, None, 8, true);
        assert!(axis_ticks(sc).count() >= 3, "{sc:?}");
    }

    #[test]
    fn chart_text_takes_the_theme_font_and_not_the_default_text_style() {
        let width = |font: Option<&str>| {
            let mut p = deckcraft_model::Presentation::default();
            let mut level = p.default_text_style.level(0).cloned().unwrap_or_default();
            level.run.font = font.map(String::from);
            p.default_text_style.set(0, level);
            let rctx = Ctx::for_slide(&p, &p.slides[0]).expect("slide context");
            let style = Style { size: 18.0, bold: false, col: Rgba::BLACK, face: Face::default() };
            title_layout(&rctx, "Willows and maples", style, Rect::new(0.0, 0.0, 600.0, 100.0)).lines[0].caret_x.clone()
        };
        assert_eq!(width(Some("Courier New")), width(None));
    }

    #[test]
    fn chart_titles_wrap_and_report_their_actual_height() {
        let p = deckcraft_model::Presentation::default();
        let rctx = Ctx::for_slide(&p, &p.slides[0]).expect("slide context");
        let two = title_layout(
            &rctx,
            "A chart title wrapping onto two lines",
            Style { size: 18.0, bold: false, col: Rgba::BLACK, face: Face::default() },
            Rect::new(0.0, 0.0, 260.0, 280.0),
        );
        let three = title_layout(
            &rctx,
            "A much longer chart title that should wrap into three lines at this width",
            Style { size: 18.0, bold: false, col: Rgba::BLACK, face: Face::default() },
            Rect::new(0.0, 0.0, 260.0, 280.0),
        );
        assert!(two.lines.len() >= 2);
        assert!(three.lines.len() >= two.lines.len());
        assert!(three.content_height > two.content_height);
    }

    #[test]
    fn long_chart_title_keeps_a_positive_plot_height() {
        let p = deckcraft_model::Presentation::default();
        let rctx = Ctx::for_slide(&p, &p.slides[0]).expect("slide context");
        let area = Rect::new(0.0, 10.0, 200.0, 90.0);
        let title = title_layout(
            &rctx,
            "A very long chart title that needs more height than the tiny chart provides",
            Style { size: 18.0, bold: false, col: Rgba::BLACK, face: Face::default() },
            Rect::new(0.0, area.y0, area.x1, 100.0),
        );
        let base = 13.0;
        let advance = title_advance(area, title.content_height, 18.0, base);
        let after_title = Rect::new(area.x0, area.y0 + advance, area.x1, area.y1);
        let axis_area = Rect::new(after_title.x0, after_title.y0, after_title.x1, after_title.y1 - base * 1.9);
        let plot_bottom = auto_plot_bottom(axis_area, base, 1.8);
        assert!(plot_bottom - (area.y0 + advance) >= 1.0);
    }

    #[test]
    fn tiny_auto_plot_keeps_a_positive_height() {
        let area = Rect::new(0.0, 0.0, 20.0, 4.0);
        assert!(auto_plot_bottom(area, 18.0, 1.6) - area.y0 >= 1.0);
        assert!(auto_plot_bottom(area, 18.0, 1.8) - area.y0 >= 1.0);
    }

    #[test]
    fn scatter_x_is_a_value_scale_over_all_series() {
        let mut c = Chart::sample(ChartType::Scatter);
        c.series[0].x_values = vec![Some(0.5), Some(7.2), None];
        assert_eq!(value_x_scale(&c, 8), Some((0.0, 8.0, 1.0)));
        assert_eq!(value_x_scale(&Chart::sample(ChartType::Column), 8), None);
    }

    #[test]
    fn right_legend_is_a_centred_column_and_narrows_the_plot() {
        let (o, plot) = legend_layout("r", (60.0, 100.0), AREA, 10.0, false);
        assert_eq!((o.x, o.y), (340.0, 100.0));
        assert_eq!((plot.x0, plot.x1, plot.y0, plot.y1), (0.0, 335.0, 0.0, 300.0));
    }

    #[test]
    fn left_top_and_corner_positions() {
        let (o, plot) = legend_layout("l", (60.0, 100.0), AREA, 10.0, false);
        assert_eq!((o.x, o.y, plot.x0, plot.x1), (0.0, 100.0, 65.0, 400.0));
        let (o, plot) = legend_layout("t", (100.0, 14.0), AREA, 10.0, false);
        assert_eq!((o.x, o.y, plot.y0, plot.y1), (150.0, 0.0, 19.0, 300.0));
        let (o, plot) = legend_layout("tr", (60.0, 100.0), AREA, 10.0, false);
        assert_eq!((o.x, o.y, plot.x1), (340.0, 0.0, 335.0));
    }

    #[test]
    fn bottom_legend_keeps_the_old_row_layout() {
        let (o, plot) = legend_layout("b", (100.0, 14.0), AREA, 10.0, false);
        assert_eq!((o.x, o.y, plot.y1, plot.x1), (150.0, 286.0, 281.0, 400.0));
    }

    #[test]
    fn overlay_does_not_shrink_the_plot() {
        let (o, plot) = legend_layout("r", (60.0, 100.0), AREA, 10.0, true);
        assert_eq!(plot, AREA);
        assert_eq!(o.x, 340.0);
    }

    #[test]
    fn clip_keeps_the_part_inside_the_plot() {
        let r = Rect::new(0.0, 0.0, 100.0, 50.0);
        let (a, b) = clip_seg(Point::new(-50.0, 25.0), Point::new(150.0, 25.0), r).expect("clipped");
        assert!((a.x - 0.0).abs() < 1e-6 && (b.x - 100.0).abs() < 1e-6);
        assert!((a.y - 25.0).abs() < 1e-6);
        assert!(clip_seg(Point::new(-10.0, -10.0), Point::new(-1.0, -1.0), r).is_none());
        let (a, b) = clip_seg(Point::new(10.0, 10.0), Point::new(40.0, 20.0), r).expect("inside");
        assert!((a.x - 10.0).abs() < 1e-6 && (b.x - 40.0).abs() < 1e-6);
    }

    #[test]
    fn caption_keeps_clear_of_a_line_into_the_top_right() {
        let plot = Rect::new(0.0, 0.0, 200.0, 100.0);
        let pts = [Point::new(20.0, 80.0), Point::new(180.0, 15.0)];
        let (x, y) = caption_at(plot, 60.0, 20.0, &pts, 0);
        assert!(x > 100.0 && y > 40.0, "label on the line at {x} {y}");
    }

    #[test]
    fn forecast_reserves_at_most_three_category_slots() {
        use deckcraft_model::chart::Trendline;
        let mut c = Chart::sample(ChartType::Line);
        c.series[0].trendlines.push(Trendline { forward: Some(10.0), backward: Some(0.5), ..Default::default() });
        assert_eq!(forecast_pad(&c), (0.5, 3.0));
        c.series[0].trendlines[0].kind = TrendlineType::MovingAvg;
        assert_eq!(forecast_pad(&c), (0.0, 0.0));
        c.kind = ChartType::Scatter;
        c.series[0].trendlines[0].kind = TrendlineType::Linear;
        assert_eq!(forecast_pad(&c), (0.0, 0.0));
    }
}
