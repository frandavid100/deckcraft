//! What a chart part says about how it is drawn that the shared chart model has no place for:
//! see [`deckcraft_model::chart_look`].

use craft_drawingml::chart::Chart;
use craft_xml::{El, Local, value};
use deckcraft_color::{Rgba, SchemeSlot};
use deckcraft_model::chart_look::{AxisLook, BoxLook, ChartLook, LabelLook, Placed, SeriesLook, TextLook, View3D, Word};
use deckcraft_model::style::Line;

use crate::convert::{color_ref_from, fill_from, line_from};

/// Most labels or slices of a series given a look of their own.
const MAX_POINTS: usize = 2000;

pub(crate) fn read(c: &Chart) -> Option<ChartLook> {
    let raw = c.raw.as_deref()?;
    let mut root = craft_drawingml::xmlx::parse(raw.as_bytes()).ok()?;
    craft_drawingml::xmlx::resolve_mc(&mut root);
    let own_theme = own_theme(c);
    let chart = root.child(Local("chart"))?;
    let plot = chart.child(Local("plotArea"))?;
    let legend = chart.child(Local("legend"));
    let title = chart.child(Local("title"));
    let groups: Vec<&El> = plot.elements().filter(|g| g.local().ends_with("Chart")).collect();
    let solid = groups.iter().find(|g| g.local().contains("3D"));
    let view = solid.map(|g| view(chart, g));
    let num = |e: Option<&El>, name: &str| e.and_then(|e| number(e, name));
    let first_slice = match &view {
        Some(v) if v.rot_y.is_finite() => v.rot_y,
        _ => groups.iter().find_map(|g| num(Some(g), "firstSliceAng")).unwrap_or(0.0),
    };
    // A combined chart has a second category axis, most often a deleted one.
    let shown = |a: &&El| flag(a, "delete") != Some(true);
    let axes = || plot.elements().filter(|a| a.is(Local("catAx")) || a.is(Local("dateAx")));
    let categories = axes().find(shown).or_else(|| axes().next());
    Some(ChartLook {
        // Newer programs write their own number for it, which starts at 101.
        style: if c.style > 100 { c.style - 100 } else { c.style },
        colors: own_theme.as_ref().and_then(colors),
        color_map: root.child(Local("clrMapOvr")).map(|m| m.attrs.iter().map(|a| (a.0.clone(), a.1.clone())).collect()).unwrap_or_default(),
        text: text(root.child(Local("txPr"))).over(&fonts(own_theme.as_ref())),
        title: self::title(title),
        legend: text(legend.and_then(|l| l.child(Local("txPr")))),
        title_box: painted(title),
        legend_box: painted(legend),
        category_axis: axis(categories),
        value_axis: axis(plot.children(Local("valAx")).find(shown).or_else(|| plot.child(Local("valAx")))),
        plot_at: placed(Some(plot)),
        title_at: placed(title),
        legend_at: placed(legend),
        legend_hidden: legend
            .into_iter()
            .flat_map(|l| l.children(Local("legendEntry")))
            .filter(|e| flag(e, "delete") == Some(true))
            .filter_map(|e| number(e, "idx"))
            .map(|i| i as usize)
            .collect(),
        category_labels: if c.category_format.is_some() { (0..c.categories.len()).map(|i| c.category_label(i)).collect() } else { vec![] },
        outer_categories: outer_categories(groups.iter().find_map(|g| g.child(Local("ser")))),
        first_slice,
        view,
        series: groups.iter().flat_map(|g| g.children(Local("ser")).take(1000).map(|s| series(s, g))).collect(),
    })
}

fn attr<'a>(e: &'a El, name: &str) -> Option<&'a str> {
    e.child(Local(name)).and_then(|c| c.attr_local("val"))
}

fn number(e: &El, name: &str) -> Option<f64> {
    attr(e, name).and_then(|v| v.trim().trim_end_matches('%').parse::<f64>().ok()).filter(|v| v.is_finite())
}

/// A boolean child; one without a value means true, as in the schema's default.
fn flag(e: &El, name: &str) -> Option<bool> {
    e.child(Local(name)).map(|c| c.attr_local("val").and_then(value::to_bool).unwrap_or(true))
}

/// The first run properties under `e`: a paragraph's defaults, then its runs'.
fn text(e: Option<&El>) -> TextLook {
    /// Whether a run was reached: what follows it is no longer the first.
    fn walk(e: &El, out: &mut TextLook, depth: usize) -> bool {
        if depth > 8 {
            return false;
        }
        for c in e.elements() {
            if c.is(Local("defRPr")) || c.is(Local("rPr")) {
                let family = |name: &str| {
                    let face = c.child(Local(name)).and_then(|f| f.attr_local("typeface")).map(str::trim);
                    face.filter(|f| !f.is_empty()).map(String::from)
                };
                let own = TextLook {
                    size: c
                        .attr_local("sz")
                        .and_then(|v| v.parse::<f64>().ok())
                        .filter(|v| v.is_finite() && *v > 0.0)
                        .map(|v| (v / 100.0).clamp(1.0, 400.0)),
                    bold: c.attr_local("b").and_then(value::to_bool),
                    color: c.child(Local("solidFill")).and_then(craft_drawingml::read::color).map(color_ref_from),
                    italic: c.attr_local("i").and_then(value::to_bool),
                    font: family("latin"),
                    font_ea: family("ea"),
                    font_cs: family("cs"),
                };
                // A run's own properties win over its paragraph's.
                *out = if c.is(Local("rPr")) { own.over(out) } else { out.over(&own) };
                if c.is(Local("rPr")) {
                    return true;
                }
            } else if walk(c, out, depth + 1) {
                return true;
            }
        }
        false
    }
    let mut out = TextLook::default();
    if let Some(e) = e {
        for p in e.children(Local("p")).take(1) {
            let _ = walk(p, &mut out, 0);
        }
    }
    out
}

fn axis(e: Option<&El>) -> AxisLook {
    let Some(e) = e else { return AxisLook::default() };
    let tx = e.child(Local("txPr"));
    AxisLook {
        text: text(tx),
        // In 60000ths of a degree; -60000000 stands for automatic.
        rotation: turned(tx),
        skip: number(e, "tickLblSkip").filter(|v| *v >= 1.0).map(|v| v as usize),
        labels: attr(e, "tickLblPos").unwrap_or("nextTo").to_string(),
        hidden: flag(e, "delete") == Some(true),
        line: line(Some(e)),
        grid: line(e.child(Local("majorGridlines"))),
        title: title(e.child(Local("title"))),
        reversed: e.child(Local("scaling")).and_then(|s| attr(s, "orientation")) == Some("maxMin"),
        crosses: attr(e, "crosses").or_else(|| attr(e, "crossesAt")).unwrap_or("autoZero").to_string(),
    }
}

fn title(e: Option<&El>) -> TextLook {
    e.map(|t| text(t.path(&[Local("tx"), Local("rich")])).over(&text(t.child(Local("txPr"))))).unwrap_or_default()
}

fn line(e: Option<&El>) -> Option<Line> {
    let ln = e?.path(&[Local("spPr"), Local("ln")])?;
    Some(line_from(craft_drawingml::read::line(&mut craft_drawingml::part::NoSource, ln)))
}

fn painted(e: Option<&El>) -> BoxLook {
    let Some(pr) = e.and_then(|e| e.child(Local("spPr"))) else { return BoxLook::default() };
    // A picture would need the chart's parts.
    let fill = craft_drawingml::read::fill_of(&mut craft_drawingml::part::NoSource, pr).map(fill_from);
    BoxLook { fill, line: line(e) }
}

/// The outer levels of a series' categories in several levels.
fn outer_categories(series: Option<&El>) -> Vec<Vec<(usize, String)>> {
    let Some(cache) = series.and_then(|s| s.path(&[Local("cat"), Local("multiLvlStrRef"), Local("multiLvlStrCache")])) else {
        return vec![];
    };
    let name = |p: &El| Some((index(p)?, p.child(Local("v")).map(El::deep_text).unwrap_or_default()));
    cache.children(Local("lvl")).skip(1).take(8).map(|l| l.children(Local("pt")).take(MAX_POINTS).filter_map(name).collect()).collect()
}

/// The point an element is about.
fn index(e: &El) -> Option<usize> {
    let own = e.attr_local("idx").and_then(|v| v.parse::<f64>().ok());
    own.or_else(|| number(e, "idx")).filter(|i| *i >= 0.0).map(|i| i as usize)
}

/// What a label typed by hand says. `range` gives the text a cell of the workbook has for it.
fn words(rich: &El, range: Option<&str>) -> Vec<Word> {
    let mut out = vec![];
    for (k, p) in rich.children(Local("p")).enumerate() {
        if k > 0 {
            out.push(Word::Text("\n".into()));
        }
        for r in p.elements() {
            out.push(match r.attr_local("type").filter(|_| r.is(Local("fld"))) {
                Some("VALUE" | "YVALUE") => Word::Value,
                Some("CATEGORYNAME" | "XVALUE") => Word::Category,
                Some("SERIESNAME") => Word::Series,
                Some("PERCENTAGE") => Word::Percent,
                Some("CELLRANGE") => Word::Text(range.unwrap_or_default().to_string()),
                _ if r.is(Local("br")) => Word::Text("\n".into()),
                _ if r.is(Local("r")) || r.is(Local("fld")) => Word::Text(r.child(Local("t")).map(El::deep_text).unwrap_or_default()),
                _ => continue,
            });
        }
    }
    let blank = |w: &Word| matches!(w, Word::Text(t) if t.trim().is_empty());
    if out.iter().all(blank) { vec![] } else { out }
}

/// Degrees the text of `e` is turned.
fn turned(e: Option<&El>) -> Option<f64> {
    let rot = e?.child(Local("bodyPr"))?.attr_local("rot")?.parse::<f64>().ok()? / 60000.0;
    (rot.abs() <= 90.0).then_some(rot)
}

fn placed(e: Option<&El>) -> Option<Placed> {
    let m = e?.path(&[Local("layout"), Local("manualLayout")])?;
    // A position is a place on the chart in `edge` mode; a size is one unless it says `edge`,
    // when it is where the far side is.
    let near = |v: &str, mode: &str| number(m, v).filter(|_| attr(m, mode) == Some("edge"));
    let (x, y) = (near("x", "xMode"), near("y", "yMode"));
    let far = |v: &str, mode: &str, from: Option<f64>| {
        let v = number(m, v)?;
        if attr(m, mode) == Some("edge") { from.map(|f| v - f) } else { Some(v) }.filter(|v| *v > 0.0)
    };
    let (w, h) = (far("w", "wMode", x), far("h", "hMode", y));
    (x.is_some() || y.is_some()).then_some(Placed { x, y, w, h, inner: attr(m, "layoutTarget") == Some("inner") })
}

fn view(chart: &El, group: &El) -> View3D {
    let v = chart.child(Local("view3D"));
    let pie = group.is(Local("pie3DChart"));
    let get = |n: &str, d: f64| v.and_then(|v| number(v, n)).unwrap_or(d);
    View3D {
        rot_x: get("rotX", if pie { 30.0 } else { 15.0 }),
        rot_y: get("rotY", if pie { 0.0 } else { 20.0 }),
        shape: attr(group, "shape").unwrap_or("box").to_string(),
    }
}

/// A `c:dLbls` or `c:dLbl` over the settings it inherits.
fn label(e: &El, under: &LabelLook, range: Option<&str>) -> LabelLook {
    let on = |n: &str, d: bool| flag(e, n).unwrap_or(d);
    let rich = e.path(&[Local("tx"), Local("rich")]);
    LabelLook {
        value: on("showVal", under.value),
        category: on("showCatName", under.category),
        series: on("showSerName", under.series),
        percent: on("showPercent", under.percent),
        separator: e.child(Local("separator")).map(El::deep_text).or_else(|| under.separator.clone()),
        position: attr(e, "dLblPos").map(str::to_string).or_else(|| under.position.clone()),
        text: text(rich).over(&text(e.child(Local("txPr")))).over(&under.text),
        words: rich.map(|r| words(r, range)).unwrap_or_default(),
        rotation: turned(rich).or_else(|| turned(e.child(Local("txPr")))).unwrap_or(under.rotation),
        moved: e
            .path(&[Local("layout"), Local("manualLayout")])
            .map(|m| (number(m, "x").unwrap_or(0.0), number(m, "y").unwrap_or(0.0)))
            .filter(|(x, y)| x.abs() <= 2.0 && y.abs() <= 2.0),
        number_format: e
            .child(Local("numFmt"))
            .filter(|n| n.attr_local("sourceLinked").and_then(value::to_bool) != Some(true))
            .and_then(|n| n.attr_local("formatCode"))
            .map(str::to_string)
            .or_else(|| under.number_format.clone()),
    }
}

fn series(s: &El, group: &El) -> SeriesLook {
    let deleted = |e: &El| flag(e, "delete") == Some(true);
    let (own, shared) = (s.child(Local("dLbls")), group.child(Local("dLbls")));
    let base = shared.filter(|d| !deleted(d)).map(|d| label(d, &LabelLook::default(), None)).unwrap_or_default();
    let labels = match own {
        Some(d) if deleted(d) => LabelLook::default(),
        Some(d) => label(d, &base, None),
        None => base,
    };
    // The cells a label can take its text from, in an extension of the series.
    let range: std::collections::HashMap<usize, String> = s
        .child(Local("extLst"))
        .and_then(|x| x.find(Local("dlblRangeCache")))
        .into_iter()
        .flat_map(|c| c.children(Local("pt")))
        .take(MAX_POINTS)
        .filter_map(|p| Some((index(p)?, p.child(Local("v"))?.deep_text())))
        .collect();
    SeriesLook {
        index: index(s),
        explosion: number(s, "explosion").unwrap_or(0.0),
        point_explosion: s.children(Local("dPt")).take(MAX_POINTS).filter_map(|p| Some((index(p)?, number(p, "explosion")?))).collect(),
        point_labels: own
            .into_iter()
            .flat_map(|d| d.children(Local("dLbl")))
            .take(MAX_POINTS)
            .filter_map(|d| {
                let i = index(d)?;
                Some((i, (!deleted(d)).then(|| label(d, &labels, range.get(&i).map(String::as_str)))))
            })
            .collect(),
        leader_lines: [own, shared].into_iter().flatten().find_map(|d| flag(d, "showLeaderLines")).unwrap_or(false),
        line: line(Some(s)),
        trendlines: s.children(Local("trendline")).take(8).map(|t| line(Some(t))).collect(),
        error_bars: line(s.child(Local("errBars"))),
        labels,
    }
}

/// The chart's own theme, when it brings one.
fn own_theme(c: &Chart) -> Option<El> {
    let rel = c.kept.rels.iter().find(|r| !r.external && r.rel_type.ends_with("/themeOverride"))?;
    let part = c.kept.parts.iter().find(|p| p.name.eq_ignore_ascii_case(&rel.part))?;
    craft_drawingml::xmlx::parse(&part.bytes).ok()
}

/// The body font of the chart's own theme: what its text takes when it names none.
fn fonts(own_theme: Option<&El>) -> TextLook {
    let minor = own_theme.and_then(|t| t.child(Local("fontScheme"))?.child(Local("minorFont")));
    let face = |name| minor?.child(Local(name))?.attr("typeface").filter(|f| !f.is_empty()).map(str::to_string);
    TextLook { font: face("latin"), font_ea: face("ea"), font_cs: face("cs"), ..Default::default() }
}

/// The colours of the chart's own theme.
fn colors(own_theme: &El) -> Option<deckcraft_color::ColorScheme> {
    let list = own_theme.child(Local("clrScheme"))?;
    let mut scheme = deckcraft_model::theme::Theme::default().colors;
    for slot in SchemeSlot::THEME {
        if let Some(color) = list.child(Local(slot.xml_name())).and_then(craft_drawingml::read::color) {
            let rgb: Rgba = color_ref_from(color).resolve(&scheme, None);
            scheme.set(slot, rgb);
        }
    }
    Some(scheme)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NS: &str = r#"xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:c15="http://schemas.microsoft.com/office/drawing/2012/chart""#;

    fn look(chart: &str) -> ChartLook {
        let raw = format!(r#"<c:chartSpace {NS}><c:chart>{chart}</c:chart></c:chartSpace>"#);
        read(&Chart { raw: Some(raw), ..Default::default() }).unwrap()
    }

    #[test]
    fn a_pie_with_depth_its_slices_and_labels() {
        let l = look(
            r#"<c:view3D><c:rotX val="40"/><c:rotY val="90"/></c:view3D><c:plotArea><c:pie3DChart><c:ser><c:idx val="0"/><c:explosion val="25"/><c:dPt><c:idx val="1"/><c:explosion val="50"/></c:dPt><c:dLbls><c:dLbl><c:idx val="0"/><c:delete val="1"/></c:dLbl><c:dLbl><c:idx val="1"/><c:layout><c:manualLayout><c:x val="0.1"/><c:y val="-0.2"/></c:manualLayout></c:layout></c:dLbl><c:dLblPos val="outEnd"/><c:showVal val="0"/><c:showCatName val="1"/><c:showPercent val="1"/></c:dLbls></c:ser></c:pie3DChart></c:plotArea>"#,
        );
        assert_eq!((l.first_slice, l.view.map(|v| v.rot_x)), (90.0, Some(40.0)));
        let s = &l.series[0];
        assert_eq!((s.exploded(0), s.exploded(1)), (0.25, 0.5));
        assert!(s.label(0).is_none());
        let own = s.label(1).unwrap();
        assert!(own.category && own.percent && !own.value);
        assert_eq!((own.moved, own.position.as_deref()), (Some((0.1, -0.2)), Some("outEnd")));
        assert_eq!(s.label(2).unwrap().moved, None);
    }

    #[test]
    fn words_typed_over_a_label_can_hold_values() {
        let l = look(
            r#"<c:plotArea><c:barChart><c:ser><c:idx val="0"/><c:dLbls><c:dLbl><c:idx val="0"/><c:tx><c:rich><a:bodyPr rot="-5400000"/><a:p><a:r><a:rPr b="1"/><a:t>Up to </a:t></a:r><a:fld type="VALUE"><a:rPr b="0"/><a:t>[VALUE]</a:t></a:fld></a:p><a:p><a:fld type="CELLRANGE"><a:t>[CELLRANGE]</a:t></a:fld></a:p></c:rich></c:tx><c:showVal val="1"/></c:dLbl><c:showVal val="1"/></c:dLbls><c:extLst><c:ext><c15:datalabelsRange><c15:dlblRangeCache><c:pt idx="0"><c:v>best</c:v></c:pt></c15:dlblRangeCache></c15:datalabelsRange></c:ext></c:extLst></c:ser></c:barChart></c:plotArea>"#,
        );
        let own = l.series[0].label(0).unwrap();
        let text = |t: &str| Word::Text(t.into());
        assert_eq!(own.words, [text("Up to "), Word::Value, text("\n"), text("best")]);
        assert_eq!((own.rotation, own.text.bold), (-90.0, Some(true)));
        assert!(l.series[0].label(1).unwrap().words.is_empty());
    }

    #[test]
    fn places_axes_levels_and_lines() {
        let l = look(
            r#"<c:plotArea><c:layout><c:manualLayout><c:layoutTarget val="inner"/><c:xMode val="edge"/><c:yMode val="edge"/><c:x val="0.1"/><c:y val="0.2"/><c:w val="0.5"/><c:h val="0.6"/></c:manualLayout></c:layout><c:lineChart><c:ser><c:idx val="0"/><c:spPr><a:ln w="25400"><a:prstDash val="dash"/></a:ln></c:spPr><c:cat><c:multiLvlStrRef><c:multiLvlStrCache><c:ptCount val="3"/><c:lvl><c:pt idx="0"><c:v>a</c:v></c:pt></c:lvl><c:lvl><c:pt idx="0"><c:v>2014</c:v></c:pt><c:pt idx="2"><c:v>2015</c:v></c:pt></c:lvl></c:multiLvlStrCache></c:multiLvlStrRef></c:cat></c:ser></c:lineChart><c:catAx><c:delete val="1"/></c:catAx><c:catAx><c:delete val="0"/><c:tickLblPos val="low"/><c:txPr><a:bodyPr rot="-2700000"/><a:p><a:pPr><a:defRPr sz="900"/></a:pPr></a:p></c:txPr><c:tickLblSkip val="3"/></c:catAx></c:plotArea><c:legend><c:legendEntry><c:idx val="1"/><c:delete val="1"/></c:legendEntry></c:legend>"#,
        );
        assert_eq!(l.plot_at, Some(Placed { x: Some(0.1), y: Some(0.2), w: Some(0.5), h: Some(0.6), inner: true }));
        let a = &l.category_axis;
        assert_eq!((a.rotation, a.skip, a.text.size, a.labels.as_str()), (Some(-45.0), Some(3), Some(9.0), "low"));
        assert_eq!(l.outer_categories, [vec![(0, "2014".to_string()), (2, "2015".to_string())]]);
        assert_eq!(l.legend_hidden, [1]);
        let line = l.series[0].line.as_ref().unwrap();
        assert_eq!((line.width, line.dash.is_some()), (Some(2.0), true));
    }

    #[test]
    fn typefaces_of_a_title() {
        let l = look(
            r#"<c:title><c:tx><c:rich><a:p><a:pPr><a:defRPr i="1"><a:latin typeface="Inter"/><a:ea typeface="+mn-ea"/></a:defRPr></a:pPr><a:r><a:rPr><a:latin typeface="Lato"/><a:cs typeface=""/></a:rPr><a:t>x</a:t></a:r></a:p></c:rich></c:tx></c:title><c:plotArea/>"#,
        );
        let t = &l.title;
        assert_eq!((t.font.as_deref(), t.font_ea.as_deref(), t.font_cs.as_deref(), t.italic), (Some("Lato"), Some("+mn-ea"), None, Some(true)));
    }

    #[test]
    fn the_colours_and_font_of_its_own_theme() {
        use craft_drawingml::chart::{ChartKept, ChartRel};
        let theme = r#"<a:themeOverride xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:clrScheme name="x"><a:accent1><a:srgbClr val="123456"/></a:accent1></a:clrScheme><a:fontScheme name="x"><a:minorFont><a:latin typeface="Lato"/><a:ea typeface=""/></a:minorFont></a:fontScheme></a:themeOverride>"#;
        let part = craft_drawingml::chart::ChartPart {
            name: "ppt/theme/themeOverride1.xml".into(),
            content_type: String::new(),
            bytes: theme.as_bytes().to_vec(),
            native_entry: None,
        };
        let rel = ChartRel { rel_type: "x/themeOverride".into(), part: part.name.clone(), id: "rId1".into(), target: String::new(), external: false };
        let kept = ChartKept { rels: vec![rel], parts: vec![part] };
        let raw = format!(r#"<c:chartSpace {NS}><c:chart><c:plotArea/></c:chart></c:chartSpace>"#);
        let l = read(&Chart { raw: Some(raw), kept, ..Default::default() }).unwrap();
        assert_eq!(l.colors.unwrap().get(SchemeSlot::Accent1), Rgba::rgb(0x12, 0x34, 0x56));
        assert_eq!((l.text.font.as_deref(), l.text.font_ea), (Some("Lato"), None));
    }
}
