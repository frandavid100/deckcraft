//! How a chart read from a file is drawn beyond its data: its own colours, where its parts were
//! placed, what each data label says and the 3-D view. Worked out from [`Chart::raw`] on reading
//! and only used while that part is kept: a chart written again from the model has none of it.
//!
//! [`Chart::raw`]: crate::chart::Chart::raw

use serde::{Deserialize, Serialize};

use crate::style::{ColorRef, Fill, Line};
use deckcraft_color::ColorScheme;

/// A `c:manualLayout`: fractions of the chart's size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Placed {
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub w: Option<f64>,
    pub h: Option<f64>,
    /// `c:layoutTarget val="inner"`: the plot itself, without its axis labels.
    pub inner: bool,
}

/// Text settings of one part of the chart; what is absent comes from the chart's.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TextLook {
    pub size: Option<f64>,
    pub bold: Option<bool>,
    pub color: Option<ColorRef>,
    pub italic: Option<bool>,
    /// Latin, East Asian and complex script families, or references to the theme's.
    pub font: Option<String>,
    pub font_ea: Option<String>,
    pub font_cs: Option<String>,
}

impl TextLook {
    /// This text over `under`: what it doesn't set comes from there.
    #[must_use]
    pub fn over(&self, under: &TextLook) -> TextLook {
        TextLook {
            size: self.size.or(under.size),
            bold: self.bold.or(under.bold),
            color: self.color.clone().or_else(|| under.color.clone()),
            italic: self.italic.or(under.italic),
            font: self.font.clone().or_else(|| under.font.clone()),
            font_ea: self.font_ea.clone().or_else(|| under.font_ea.clone()),
            font_cs: self.font_cs.clone().or_else(|| under.font_cs.clone()),
        }
    }
}

/// What is painted behind the title or the legend.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BoxLook {
    pub fill: Option<Fill>,
    pub line: Option<Line>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AxisLook {
    pub text: TextLook,
    /// Degrees the labels are turned, clockwise. `None`: automatic.
    pub rotation: Option<f64>,
    /// `c:tickLblSkip`: one label every so many.
    pub skip: Option<usize>,
    /// `c:tickLblPos`: `nextTo`, `low`, `high` or `none`.
    pub labels: String,
    /// `c:delete`: the axis isn't drawn at all.
    pub hidden: bool,
    /// The axis' own line, and its major gridlines'. `None`: the file gives none.
    pub line: Option<Line>,
    pub grid: Option<Line>,
    /// The text of its title.
    pub title: TextLook,
    /// `c:orientation val="maxMin"`: it runs backwards.
    pub reversed: bool,
    /// Where on the other axis this one is (`c:crosses`, `c:crossesAt`): `autoZero`, `min`, `max`
    /// or a value.
    pub crosses: String,
}

impl AxisLook {
    pub fn unlabelled(&self) -> bool {
        self.hidden || self.labels == "none"
    }
}

/// `c:view3D` and the bars' `c:shape`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct View3D {
    /// Degrees the chart leans towards the viewer.
    pub rot_x: f64,
    /// Degrees it is turned; on a pie, where the first slice starts.
    pub rot_y: f64,
    /// `box`, `cylinder`, `cone`, `pyramid`…
    pub shape: String,
}

/// A piece of a label typed by hand: words, or a value filled in for them (`a:fld`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Word {
    Text(String),
    Value,
    Category,
    Series,
    Percent,
}

/// What a data label shows and where (`c:dLbls`, `c:dLbl`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LabelLook {
    pub value: bool,
    pub category: bool,
    pub series: bool,
    pub percent: bool,
    pub separator: Option<String>,
    /// `c:dLblPos`: `bestFit`, `ctr`, `inEnd`, `inBase`, `outEnd`, `t`, `b`, `l`, `r`.
    pub position: Option<String>,
    pub text: TextLook,
    /// Words typed over the label (`c:tx/c:rich`).
    pub words: Vec<Word>,
    /// Degrees the label is turned, clockwise.
    pub rotation: f64,
    /// How far it was moved by hand, as fractions of the chart's size.
    pub moved: Option<(f64, f64)>,
    pub number_format: Option<String>,
}

impl LabelLook {
    pub fn shown(&self) -> bool {
        self.value || self.category || self.series || self.percent
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SeriesLook {
    /// `c:idx`, which gives the series its automatic colour whatever its place in the chart.
    pub index: Option<usize>,
    /// How far a pie's slices are pulled out, in percent of the radius.
    pub explosion: f64,
    pub point_explosion: Vec<(usize, f64)>,
    pub labels: LabelLook,
    /// Labels of single points; `None` for one that was deleted.
    pub point_labels: Vec<(usize, Option<LabelLook>)>,
    pub leader_lines: bool,
    /// The lines of the series, of its trendlines and of its error bars. `None`: automatic.
    pub line: Option<Line>,
    pub trendlines: Vec<Option<Line>>,
    pub error_bars: Option<Line>,
}

impl SeriesLook {
    /// The label of point `i`, if it has one.
    pub fn label(&self, i: usize) -> Option<&LabelLook> {
        match self.point_labels.iter().find(|(k, _)| *k == i) {
            Some((_, own)) => own.as_ref(),
            None => Some(&self.labels),
        }
        .filter(|l| l.shown())
    }

    pub fn exploded(&self, i: usize) -> f64 {
        let v = self.point_explosion.iter().find(|(k, _)| *k == i).map_or(self.explosion, |(_, v)| *v);
        if v.is_finite() { v.clamp(0.0, 400.0) / 100.0 } else { 0.0 }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ChartLook {
    /// The chart style, 1 to 48 (`c:style`).
    pub style: u32,
    /// The chart's own theme colours (its `themeOverride` part) and colour map (`c:clrMapOvr`).
    pub colors: Option<ColorScheme>,
    pub color_map: Vec<(String, String)>,
    /// The chart's text (`c:chartSpace/c:txPr`).
    pub text: TextLook,
    pub title: TextLook,
    pub legend: TextLook,
    pub title_box: BoxLook,
    pub legend_box: BoxLook,
    pub category_axis: AxisLook,
    pub value_axis: AxisLook,
    pub plot_at: Option<Placed>,
    pub title_at: Option<Placed>,
    pub legend_at: Option<Placed>,
    /// Entries taken out of the legend (`c:legendEntry/c:delete`), from 0.
    pub legend_hidden: Vec<usize>,
    /// Categories that are numbers or dates, written the way their axis shows them.
    pub category_labels: Vec<String>,
    /// The outer levels of categories in several levels, innermost first: where each name starts
    /// and the name.
    pub outer_categories: Vec<Vec<(usize, String)>>,
    /// Degrees from 12 o'clock to a pie's first slice.
    pub first_slice: f64,
    pub view: Option<View3D>,
    /// By position in [`Chart::series`](crate::chart::Chart::series).
    pub series: Vec<SeriesLook>,
}
