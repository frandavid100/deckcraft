//! What plays on a slide, as PowerPoint 2002 and later keep it: a tree of time nodes in the
//! slide's `___PPT10` tag ([MS-PPT] 2.8.15). A `.pptx` has the same tree as XML, so this writes
//! that, and the slide's list of effects is read from it as from any `.pptx`.

use std::collections::HashMap;
use std::fmt::Write;

use deckcraft_model::{KeptTiming, MediaId, ShapeId};

use crate::cfb::u32_at;
use crate::doc::{binary_tag, cstring};
use crate::record::{MAX_DEPTH, Rec};
use crate::sound::Added;

mod kind {
    pub const CONDITION: u16 = 0xF125;
    pub const NODE_ATOM: u16 = 0xF127;
    pub const CONDITION_ATOM: u16 = 0xF128;
    pub const MODIFIER: u16 = 0xF129;
    pub const BEHAVIOR: u16 = 0xF12A;
    pub const ANIMATE: u16 = 0xF12B;
    pub const COLOR: u16 = 0xF12C;
    pub const EFFECT: u16 = 0xF12D;
    pub const MOTION: u16 = 0xF12E;
    pub const ROTATION: u16 = 0xF12F;
    pub const SCALE: u16 = 0xF130;
    pub const SET: u16 = 0xF131;
    pub const COMMAND: u16 = 0xF132;
    pub const BEHAVIOR_ATOM: u16 = 0xF133;
    /// The atom of a kind of behaviour comes this far after its container.
    pub const ATOM: u16 = 9;
    pub const TARGET: u16 = 0xF13C;
    pub const PROPERTIES: u16 = 0xF13D;
    pub const STRINGS: u16 = 0xF13E;
    pub const VALUES: u16 = 0xF13F;
    pub const ITERATE: u16 = 0xF140;
    pub const SEQUENCE: u16 = 0xF141;
    pub const VARIANT: u16 = 0xF142;
    pub const VALUE: u16 = 0xF143;
    pub const NODE: u16 = 0xF144;
    pub const SUB_EFFECT: u16 = 0xF145;
    pub const SHAPE: u16 = 0x2AFB;
    pub const PAGE: u16 = 0x2B01;
    pub const BUILDS: u16 = 0x2B02;
    pub const BUILD_ATOM: u16 = 0x2B03;
    pub const CHART_BUILD: u16 = 0x2B04;
    pub const CHART_BUILD_ATOM: u16 = 0x2B05;
    pub const PARA_BUILD: u16 = 0x2B08;
    pub const PARA_BUILD_ATOM: u16 = 0x2B09;
    pub const LEVEL: u16 = 0x2B0A;
}

/// A shape of the slide as its effects name it.
#[derive(Clone, Debug)]
pub struct Drawn {
    pub id: ShapeId,
    /// The paragraphs of its text: where each ends, in characters and with its mark, and its level.
    pub paragraphs: Vec<(u32, u8)>,
    /// It is a video or a sound.
    pub clip: bool,
}

/// How a clip plays, as its node says.
#[derive(Clone, Copy, Debug)]
pub struct Plays {
    pub volume: f64,
    pub full_screen: bool,
    pub hides: bool,
    pub repeats: bool,
    pub rewinds: bool,
    pub goes_on: bool,
}

/// What plays, and how the clips among it do.
pub type Played = (Option<KeptTiming>, Vec<(ShapeId, Plays)>);

/// The tree of `slide` (or of a master), whose shapes `drawn` gives by their ids in the file.
pub fn timing(slide: &Rec, drawn: &HashMap<u32, Drawn>, sounds: &HashMap<u32, Added>) -> Played {
    let found: Vec<Rec> = binary_tag(slide, "___PPT10").into_iter().flatten().filter(|r| matches!(r.kind, kind::NODE | kind::BUILDS)).collect();
    let mut t = Tree {
        drawn,
        next: 1,
        next_sub: found.iter().map(|r| nodes(r, 0)).fold(1, u32::saturating_add),
        effects: 0,
        sounds: Sounds::new(sounds),
        clips: vec![],
    };
    let mut list = String::new();
    let mut builds = String::new();
    for r in found {
        match r.kind {
            kind::NODE => list = t.node(&r, 0).unwrap_or_default(),
            kind::BUILDS => builds = r.children().filter_map(|b| t.build(&b)).collect(),
            _ => {}
        }
    }
    if t.effects == 0 || list.is_empty() {
        return (None, t.clips);
    }
    let mut shapes: Vec<(u32, ShapeId)> = drawn.iter().map(|(spid, d)| (*spid, d.id)).collect();
    shapes.sort_unstable_by_key(|s| s.0);
    (Some(KeptTiming { xml: tree_xml(&list, &builds), shapes, media: t.sounds.used }), t.clips)
}

/// Does `slide` have such a tree? Then its shapes may still say what plays as PowerPoint 97 reads
/// it, but the tree is what counts, also when it is empty.
pub fn has_tree(slide: &Rec) -> bool {
    binary_tag(slide, "___PPT10").is_some_and(|mut tag| tag.any(|r| r.kind == kind::NODE))
}

/// A `p:timing` of a tree and the builds of its shapes.
pub fn tree_xml(tree: &str, builds: &str) -> String {
    let builds = if builds.is_empty() { String::new() } else { format!("<p:bldLst>{builds}</p:bldLst>") };
    format!(
        r#"<p:timing xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><p:tnLst>{tree}</p:tnLst>{builds}</p:timing>"#
    )
}

/// How many time nodes `r` holds, itself included.
fn nodes(r: &Rec, depth: usize) -> u32 {
    if depth > MAX_DEPTH {
        return 0;
    }
    let inside = r.children().filter(|c| matches!(c.kind, kind::NODE | kind::PARA_BUILD)).map(|c| nodes(&c, depth + 1));
    inside.fold(u32::from(r.kind == kind::NODE), u32::saturating_add)
}

struct Tree<'d> {
    drawn: &'d HashMap<u32, Drawn>,
    /// The id of the next time node. Conditions name nodes by their place in the file, so one that
    /// is left out still takes its number.
    next: u32,
    /// The same for the subordinate nodes, which are not counted: they come after all others.
    next_sub: u32,
    effects: usize,
    sounds: Sounds<'d>,
    clips: Vec<(ShapeId, Plays)>,
}

/// The sounds of the file, and those a tree plays.
pub struct Sounds<'d> {
    all: &'d HashMap<u32, Added>,
    pub used: Vec<(String, String, MediaId)>,
}

impl<'d> Sounds<'d> {
    pub fn new(all: &'d HashMap<u32, Added>) -> Self {
        Sounds { all, used: vec![] }
    }

    /// The target of a node that plays the sound `id`.
    pub fn target(&mut self, id: u32) -> Option<String> {
        let (media, name) = self.all.get(&id)?;
        let link = format!("rId{id}");
        if !self.used.iter().any(|u| u.0 == link) {
            self.used.push((link.clone(), "audio".into(), *media));
        }
        Some(format!(r#"<p:sndTgt r:embed="{link}" name="{}"/>"#, escaped(name)))
    }
}

impl Tree<'_> {
    /// A time node and what it holds, or `None` if that is nothing: what it acts on is gone.
    fn node(&mut self, r: &Rec, depth: usize) -> Option<String> {
        if depth > MAX_DEPTH {
            return None;
        }
        let sub = r.kind == kind::SUB_EFFECT;
        let next = if sub { &mut self.next_sub } else { &mut self.next };
        let id = *next;
        *next = next.saturating_add(1);
        let atom = r.child(kind::NODE_ATOM)?;
        let (mut children, mut subs) = (String::new(), String::new());
        for c in r.children() {
            match c.kind {
                kind::NODE => children.extend(self.node(&c, depth + 1)),
                kind::SUB_EFFECT => subs.extend(self.node(&c, depth + 1)),
                _ => {}
            }
        }
        let own = |flag: u32, at: usize| atom.u32(28).is_some_and(|f| f & flag != 0).then(|| atom.u32(at)).flatten();
        let what = own(0x8, 8).unwrap_or(0);
        let mut a = format!(r#"<p:cTn id="{id}""#);
        let props = Properties::of(r);
        let role = props.int(20).and_then(|v| {
            pick(
                &["clickEffect", "withEffect", "afterEffect", "mainSeq", "interactiveSeq", "clickPar", "withGroup", "afterGroup", "tmRoot"],
                v.checked_sub(1)?,
            )
        });
        if let Some(class) = props.int(11).and_then(|v| pick(&["entr", "exit", "emph", "path", "verb", "mediacall"], v.checked_sub(1)?)) {
            let _ = write!(a, r#" presetID="{}" presetClass="{class}" presetSubtype="{}""#, props.int(9).unwrap_or(0), props.int(10).unwrap_or(0));
        }
        if let Some(v) = own(0x10, 24) {
            let _ = match v as i32 {
                v if v < 0 => write!(a, r#" dur="indefinite""#),
                v => write!(a, r#" dur="{v}""#),
            };
        }
        modifiers(&mut a, r);
        if let Some(v) = own(0x2, 4) {
            attr(&mut a, "restart", pick(&["never", "always", "whenNotActive", "never"], v));
        }
        if let Some(v) = own(0x1, 12) {
            attr(&mut a, "fill", pick(&["hold", "remove", "transition", "hold", "remove"], v));
        }
        attr(&mut a, "tmFilter", props.text(16).as_deref());
        attr(&mut a, "evtFilter", props.text(17).as_deref());
        attr(&mut a, "display", props.int(2).filter(|&v| v == 1).map(|_| "0"));
        if sub {
            attr(&mut a, "masterRel", props.int(5).and_then(|v| pick(&["sameClick", "lastClick", "nextClick"], v)));
        }
        if let Some(group) = props.int(19) {
            let _ = write!(a, r#" grpId="{group}""#);
        }
        attr(&mut a, "nodeType", role);
        attr(&mut a, "afterEffect", props.int(13).filter(|&v| v != 0).map(|_| "1"));
        attr(&mut a, "nodePh", props.int(21).filter(|&v| v != 0).map(|_| "1"));
        a.push('>');
        for (instance, list) in [(1, "stCondLst"), (2, "endCondLst")] {
            a.push_str(&self.conditions(r, instance, list));
        }
        for c in r.children_of(kind::CONDITION).filter(|c| c.instance == 5) {
            a.extend(self.condition(&c, "endSync"));
        }
        a.extend(r.child(kind::ITERATE).map(|i| iterate(&i)));
        if !children.is_empty() {
            let _ = write!(a, "<p:childTnLst>{children}</p:childTnLst>");
        }
        if !subs.is_empty() {
            let _ = write!(a, "<p:subTnLst>{subs}</p:subTnLst>");
        }
        a.push_str("</p:cTn>");
        match what {
            // A group of nodes, at once or in turn. An effect with nothing left to do goes.
            0 | 1 if children.is_empty() => None,
            0 => {
                self.effects += usize::from(props.int(11).is_some());
                Some(format!("<p:par>{a}</p:par>"))
            }
            1 => {
                let mut s = String::from("<p:seq");
                if let Some(d) = r.child(kind::SEQUENCE) {
                    let own = |flag: u32, at: usize| d.u32(16).is_some_and(|f| f & flag != 0).then(|| d.u32(at)).flatten();
                    attr(&mut s, "concurrent", own(0x1, 0).and_then(|v| pick(&["0", "1"], v)));
                    attr(&mut s, "prevAc", own(0x4, 8).and_then(|v| pick(&["none", "skipTimed"], v)));
                    attr(&mut s, "nextAc", own(0x2, 4).and_then(|v| pick(&["none", "seek"], v)));
                }
                let (before, after) = (self.conditions(r, 4, "prevCondLst"), self.conditions(r, 3, "nextCondLst"));
                Some(format!("{s}>{a}{before}{after}</p:seq>"))
            }
            3 => r.children().find_map(|b| self.behavior(&b, &a)),
            4 => self.media(r, &props, &a),
            _ => None,
        }
    }

    /// A node that plays a sound of the file or the clip of a shape, on the time node `node`.
    fn media(&mut self, r: &Rec, props: &Properties, node: &str) -> Option<String> {
        let target = r.child(kind::TARGET)?;
        let atom = target.child(kind::SHAPE)?;
        let mute = props.int(23).is_some_and(|v| v != 0);
        let volume = f64::from(props.float(22).unwrap_or(0.5)).clamp(0.0, 1.0);
        let hides = props.int(18).is_some_and(|v| v != 0);
        let slides = props.int(15).filter(|&n| n > 1);
        let mut s = format!(r#"<p:cMediaNode vol="{}""#, (volume * 100_000.0).round());
        attr(&mut s, "mute", mute.then_some("1"));
        attr(&mut s, "numSld", slides.map(|n| n.to_string()).as_deref());
        attr(&mut s, "showWhenStopped", hides.then_some("0"));
        if atom.u32(4) == Some(2) {
            return Some(format!("<p:audio>{s}>{node}<p:tgtEl>{}</p:tgtEl></p:cMediaNode></p:audio>", self.sounds.target(atom.u32(8)?)?));
        }
        let shape = self.drawn.get(&atom.u32(8)?).filter(|d| d.clip)?;
        let video = atom.u32(0) == Some(4);
        let full_screen = video && props.int(26).is_some_and(|v| v != 0);
        let says = |what: &str| node.split('>').next().is_some_and(|a| a.contains(what));
        self.clips.push((
            shape.id,
            Plays {
                volume: if mute { 0.0 } else { volume },
                full_screen,
                hides,
                repeats: says(r#"repeatCount="indefinite""#),
                rewinds: says(r#"fill="remove""#),
                goes_on: slides.is_some(),
            },
        ));
        let (name, full) = (if video { "video" } else { "audio" }, if full_screen { r#" fullScrn="1""# } else { "" });
        Some(format!("<p:{name}{full}>{s}>{node}<p:tgtEl>{}</p:tgtEl></p:cMediaNode></p:{name}>", self.target(&target)?))
    }

    fn conditions(&self, r: &Rec, instance: u16, list: &str) -> String {
        let all: String = r.children_of(kind::CONDITION).filter(|c| c.instance == instance).filter_map(|c| self.condition(&c, "cond")).collect();
        if all.is_empty() { all } else { format!("<p:{list}>{all}</p:{list}>") }
    }

    fn condition(&self, r: &Rec, name: &str) -> Option<String> {
        let atom = r.child(kind::CONDITION_ATOM)?;
        let mut s = format!("<p:{name}");
        let events =
            ["", "onBegin", "onEnd", "begin", "end", "onClick", "onDblClick", "onMouseOver", "onMouseOut", "onNext", "onPrev", "onStopAudio"];
        attr(&mut s, "evt", atom.u32(4).and_then(|v| pick(&events, v)).filter(|e| !e.is_empty()));
        let _ = match atom.i32(12)? {
            -1 => write!(s, r#" delay="indefinite">"#),
            v => write!(s, r#" delay="{v}">"#),
        };
        match atom.u32(0)? {
            1 => {
                let _ = write!(s, "<p:tgtEl>{}</p:tgtEl>", self.target(&r.child(kind::TARGET)?)?);
            }
            2 => {
                let _ = write!(s, r#"<p:tn val="{}"/>"#, atom.u32(8)?);
            }
            3 => s.push_str(r#"<p:rtn val="all"/>"#),
            _ => {}
        }
        let _ = write!(s, "</p:{name}>");
        Some(s)
    }

    /// What a node acts on, or `None` if it isn't on the slide any more.
    fn target(&self, r: &Rec) -> Option<String> {
        if r.child(kind::PAGE).is_some() {
            return Some("<p:sldTgt/>".into());
        }
        // (A reference of another type is to a sound.)
        let atom = r.child(kind::SHAPE).filter(|a| a.u32(4) == Some(1))?;
        let spid = atom.u32(8)?;
        let shape = self.drawn.get(&spid)?;
        let (from, to) = (atom.u32(12)?, atom.u32(16)?);
        let part = match atom.u32(0)? {
            0 | 3 | 4 => return Some(format!(r#"<p:spTgt spid="{spid}"/>"#)),
            2 => shape.part(from, to)?,
            5 => {
                let element = pick(&["gridLegend", "series", "category", "seriesEl", "categoryEl"], from)?;
                format!(r#"<p:oleChartEl type="{element}" lvl="{}"/>"#, to.min(1 << 20))
            }
            6 => "<p:bg/>".into(),
            8 => shape.part(0, u32::MAX)?,
            _ => return None,
        };
        Some(format!(r#"<p:spTgt spid="{spid}">{part}</p:spTgt>"#))
    }

    /// Does the behaviour that `common` is of act on a clip?
    fn plays(&self, common: &Rec) -> bool {
        let shape = || common.child(kind::TARGET)?.child(kind::SHAPE)?.u32(8);
        shape().and_then(|id| self.drawn.get(&id)).is_some_and(|d| d.clip)
    }

    /// What the behaviour `r` does, on the time node `node`.
    fn behavior(&self, r: &Rec, node: &str) -> Option<String> {
        let atom = r.child(r.kind.checked_add(kind::ATOM).filter(|_| (kind::ANIMATE..=kind::COMMAND).contains(&r.kind))?)?;
        let common = r.child(kind::BEHAVIOR)?;
        let props = Properties::of(&common);
        let flags = atom.u32(0).unwrap_or(0);
        let text = |instance: u16| r.children_of(kind::VARIANT).find(|v| v.instance == instance).and_then(|v| Value::of(&v)).and_then(Value::text);
        let float = |at: usize| atom.u32(at).map(f32::from_bits).filter(|v| v.is_finite());

        let mut c = String::from("<p:cBhvr");
        let base = common.child(kind::BEHAVIOR_ATOM)?;
        let used = base.u32(0).unwrap_or(0);
        if used & 1 != 0 {
            attr(&mut c, "additive", base.u32(4).and_then(|v| pick(&["base", "sum", "repl", "mult", "none"], v)));
        }
        attr(&mut c, "override", props.int(6).filter(|&v| v == 1).map(|_| "childStyle"));
        attr(&mut c, "rctx", props.text(2).as_deref());
        let _ = write!(c, ">{node}<p:tgtEl>{}</p:tgtEl>", self.target(&common.child(kind::TARGET)?)?);
        let names: String = common
            .child(kind::STRINGS)
            .filter(|_| used & 4 != 0)
            .iter()
            .flat_map(|l| l.children_of(kind::VARIANT))
            .filter_map(|v| Value::of(&v)?.text())
            .map(|n| format!("<p:attrName>{}</p:attrName>", escaped(&n)))
            .collect();
        if !names.is_empty() {
            let _ = write!(c, "<p:attrNameLst>{names}</p:attrNameLst>");
        }
        c.push_str("</p:cBhvr>");

        // By how much, from and to: a pair of numbers each, when its flag says so.
        let pairs = |scale: f32| {
            let mut s = String::new();
            for (flag, name, at) in [(1, "by", 4), (2, "from", 12), (4, "to", 20)] {
                if flags & flag != 0
                    && let (Some(x), Some(y)) = (float(at), float(at + 4))
                {
                    let _ = write!(s, r#"<p:{name} x="{}" y="{}"/>"#, scaled(x, scale), scaled(y, scale));
                }
            }
            s
        };
        Some(match r.kind {
            kind::SET => format!("<p:set>{c}<p:to>{}</p:to></p:set>", Value::Text(text(1)?).xml()),
            kind::EFFECT => {
                let mut s = String::from("<p:animEffect");
                attr(&mut s, "transition", atom.u32(4).filter(|_| flags & 1 != 0).and_then(|v| pick(&["in", "out"], v)));
                attr(&mut s, "filter", text(1).as_deref());
                attr(&mut s, "prLst", props.text(1).as_deref());
                format!("{s}>{c}</p:animEffect>")
            }
            kind::ANIMATE => {
                let mode = atom.u32(0).and_then(|v| pick(&["discrete", "lin", "fmla"], v));
                let flags = atom.u32(4).unwrap_or(0);
                let values = r.child(kind::VALUES).filter(|_| flags & 0x10 != 0);
                let mut s = String::from("<p:anim");
                if values.is_none() {
                    for (flag, name, instance) in [(1, "by", 1), (2, "from", 2), (4, "to", 3)] {
                        attr(&mut s, name, text(instance).filter(|_| flags & flag != 0).as_deref());
                    }
                }
                attr(&mut s, "calcmode", mode.filter(|_| flags & 8 != 0));
                attr(&mut s, "valueType", atom.u32(8).filter(|_| flags & 0x20 != 0).and_then(|v| pick(&["str", "num", "clr"], v)));
                let _ = write!(s, ">{c}");
                if let Some(list) = values {
                    let _ = write!(s, "<p:tavLst>{}</p:tavLst>", key_points(&list));
                }
                s + "</p:anim>"
            }
            kind::COLOR => {
                let mut s = String::from("<p:animClr");
                attr(&mut s, "clrSpc", props.int(4).and_then(|v| pick(&["rgb", "hsl"], v)));
                attr(&mut s, "dir", props.int(5).and_then(|v| pick(&["cw", "ccw"], v)));
                let _ = write!(s, ">{c}");
                if flags & 1 != 0
                    && let Some(by) = offset_color(&atom)
                {
                    let _ = write!(s, "<p:by>{by}</p:by>");
                }
                for (flag, name, at) in [(2, "from", 20), (4, "to", 36)] {
                    if flags & flag != 0
                        && let Some(color) = color(&atom, at)
                    {
                        let _ = write!(s, "<p:{name}>{color}</p:{name}>");
                    }
                }
                s + "</p:animClr>"
            }
            kind::MOTION => {
                let mut s = String::from("<p:animMotion");
                let origin = atom.u32(28).filter(|_| flags & 8 != 0).unwrap_or(2);
                attr(&mut s, "origin", pick(&["parent", "parent", "layout"], origin));
                attr(&mut s, "path", text(1).filter(|_| flags & 0x10 != 0).as_deref());
                attr(&mut s, "pathEditMode", props.int(3).map(|v| if v != 0 { "relative" } else { "fixed" }));
                if let Some(v) = props.float(7) {
                    let _ = write!(s, r#" rAng="{}""#, scaled(v, 60_000.0));
                }
                attr(&mut s, "ptsTypes", props.text(10).as_deref());
                let _ = write!(s, ">{c}{}", pairs(1000.0));
                if let (Some(x), Some(y)) = (props.float(8), props.float(9)) {
                    let _ = write!(s, r#"<p:rCtr x="{}" y="{}"/>"#, scaled(x, 100_000.0), scaled(y, 100_000.0));
                }
                s + "</p:animMotion>"
            }
            kind::ROTATION => {
                let mut s = String::from("<p:animRot");
                for (flag, name, at) in [(1, "by", 4), (2, "from", 8), (4, "to", 12)] {
                    if let Some(v) = float(at).filter(|_| flags & flag != 0) {
                        let _ = write!(s, r#" {name}="{}""#, scaled(v, 60_000.0));
                    }
                }
                format!("{s}>{c}</p:animRot>")
            }
            kind::SCALE => {
                let whole = if flags & 8 != 0 && atom.u8(28) == Some(0) { r#" zoomContents="0""# } else { "" };
                format!("<p:animScale{whole}>{c}{}</p:animScale>", pairs(1000.0))
            }
            kind::COMMAND => {
                let what = atom.u32(4).filter(|_| flags & 1 != 0).unwrap_or(1);
                // Playing what was a clip, and here is its picture.
                if what == 1 && !self.plays(&common) {
                    return None;
                }
                let mut s = String::from("<p:cmd");
                attr(&mut s, "type", pick(&["evt", "call", "verb"], what));
                attr(&mut s, "cmd", text(1).filter(|_| flags & 2 != 0).as_deref());
                format!("{s}>{c}</p:cmd>")
            }
            _ => return None,
        })
    }

    /// How the text or the chart of a shape comes in, part by part.
    fn build(&mut self, r: &Rec) -> Option<String> {
        let atom = r.child(kind::BUILD_ATOM)?;
        let (group, spid) = (atom.u32(4)?, atom.u32(8)?);
        self.drawn.get(&spid)?;
        let mut s = format!(r#" spid="{spid}" grpId="{group}""#);
        match r.kind {
            kind::PARA_BUILD => {
                let b = r.child(kind::PARA_BUILD_ATOM)?;
                let how = pick(&["allAtOnce", "p", "cust", "whole"], b.u32(0)?)?;
                attr(&mut s, "build", Some(how).filter(|h| *h != "whole"));
                let level = b.u32(4).filter(|l| how == "p" && (2..=9).contains(l)).map(|l| l.to_string());
                attr(&mut s, "bldLvl", level.as_deref());
                for (name, at) in [("animBg", 8), ("rev", 9)] {
                    attr(&mut s, name, b.u8(at).filter(|&v| v != 0).map(|_| "1"));
                }
                attr(&mut s, "uiExpand", atom.u8(13).filter(|&v| v != 0).map(|_| "1"));
                if b.u8(11).is_some_and(|v| v != 0) {
                    let _ = write!(s, r#" advAuto="{}""#, b.u32(12).unwrap_or(0));
                }
                // A master says how each level of its text comes in.
                let mut levels = String::new();
                let mut level = 0;
                for c in r.children() {
                    match c.kind {
                        kind::LEVEL => level = c.u32(0).unwrap_or(0),
                        kind::NODE => {
                            if let Some(node) = self.node(&c, 0) {
                                let _ = write!(levels, r#"<p:tmpl lvl="{}"><p:tnLst>{node}</p:tnLst></p:tmpl>"#, level.min(9));
                            }
                        }
                        _ => {}
                    }
                }
                Some(if levels.is_empty() { format!("<p:bldP{s}/>") } else { format!("<p:bldP{s}><p:tmplLst>{levels}</p:tmplLst></p:bldP>") })
            }
            kind::CHART_BUILD => {
                let b = r.child(kind::CHART_BUILD_ATOM)?;
                let how = pick(&["allAtOnce", "series", "category", "seriesEl", "categoryEl"], b.u32(0)?)?;
                attr(&mut s, "bld", Some(how).filter(|h| *h != "allAtOnce"));
                attr(&mut s, "animBg", b.u8(4).filter(|&v| v == 0).map(|_| "0"));
                Some(format!("<p:bldOleChart{s}/>"))
            }
            _ => None,
        }
    }
}

/// How often, how fast and how evenly a node plays.
fn modifiers(a: &mut String, r: &Rec) {
    for m in r.children_of(kind::MODIFIER) {
        let Some((what, v)) = m.u32(0).zip(m.u32(4).map(f32::from_bits)).filter(|(_, v)| !v.is_nan()) else { continue };
        let _ = match what {
            // "Until the next click" is the largest number there is.
            0 if v >= 1e9 => write!(a, r#" repeatCount="indefinite""#),
            0 if v > 0.0 => write!(a, r#" repeatCount="{}""#, scaled(v, 1000.0)),
            1 if v >= 1e9 => write!(a, r#" repeatDur="indefinite""#),
            1 if v > 0.0 => write!(a, r#" repeatDur="{}""#, scaled(v, 1.0)),
            2 if v != 0.0 => write!(a, r#" spd="{}""#, scaled(v, 100_000.0)),
            3 if (0.0..=1.0).contains(&v) => write!(a, r#" accel="{}""#, scaled(v, 100_000.0)),
            4 if (0.0..=1.0).contains(&v) => write!(a, r#" decel="{}""#, scaled(v, 100_000.0)),
            5 if v != 0.0 => write!(a, r#" autoRev="1""#),
            _ => Ok(()),
        };
    }
}

/// The letters or words an effect takes one after another.
fn iterate(i: &Rec) -> String {
    let own = |flag: u32, at: usize, or: u32| if i.u32(16).is_some_and(|f| f & flag != 0) { i.u32(at).unwrap_or(or) } else { or };
    let by = pick(&["el", "wd", "lt"], own(0x2, 4, 0)).unwrap_or("el");
    let back = if own(0x1, 8, 1) == 0 { r#" backwards="1""# } else { "" };
    let every = own(0x4, 0, 0);
    let gap =
        if own(0x8, 12, 0) == 1 { format!(r#"<p:tmPct val="{}"/>"#, every.min(1_000_000) * 100) } else { format!(r#"<p:tmAbs val="{every}"/>"#) };
    format!(r#"<p:iterate type="{by}"{back}>{gap}</p:iterate>"#)
}

impl Drawn {
    /// Has it any text to bring in by parts?
    pub fn has_text(&self) -> bool {
        self.paragraphs.last().is_some_and(|p| p.0 > 1)
    }

    /// The paragraphs that come in together, when those down to `level` (the first is 1) come in
    /// one by one and deeper ones come with the one they are under. Empty ones don't count.
    pub fn steps(&self, level: u8) -> Vec<Vec<String>> {
        let mut steps: Vec<Vec<String>> = vec![];
        let mut from = 0;
        for (i, &(end, depth)) in self.paragraphs.iter().enumerate() {
            let empty = end.saturating_sub(from) <= 1;
            from = end;
            if empty {
                continue;
            }
            let part = format!(r#"<p:txEl><p:pRg st="{i}" end="{i}"/></p:txEl>"#);
            match steps.last_mut() {
                Some(step) if depth >= level => step.push(part),
                _ => steps.push(vec![part]),
            }
        }
        steps
    }

    /// The characters `from` to `to` of its text: paragraphs when they are whole.
    fn part(&self, from: u32, to: u32) -> Option<String> {
        let last = self.paragraphs.last()?.0;
        // The mark that ends a paragraph may or may not be counted.
        let to = if to >= last.saturating_sub(1) { last } else { to };
        if from >= to {
            return None;
        }
        let first = if from == 0 { Some(0) } else { self.paragraphs.iter().position(|p| p.0 == from).map(|i| i + 1) };
        let end = self.paragraphs.iter().position(|p| p.0 == to || p.0 == to + 1);
        let part = match (first, end) {
            (Some(st), Some(end)) if st <= end => format!(r#"<p:pRg st="{st}" end="{end}"/>"#),
            _ => format!(r#"<p:charRg st="{from}" end="{to}"/>"#),
        };
        Some(format!("<p:txEl>{part}</p:txEl>"))
    }
}

/// The values of an effect over its time (`TimeAnimationValueListEntry`).
fn key_points(list: &Rec) -> String {
    let mut out = String::new();
    let mut entry: Option<(i32, Option<Value>, Option<String>)> = None;
    let mut flush = |e: Option<(i32, Option<Value>, Option<String>)>| {
        let Some((time, value, formula)) = e else { return };
        let _ = match time {
            t if t < 0 => write!(out, r#"<p:tav tm="indefinite""#),
            t => write!(out, r#"<p:tav tm="{}""#, t.min(1000) * 100),
        };
        attr(&mut out, "fmla", formula.filter(|f| !f.is_empty()).as_deref());
        match value {
            Some(v) => {
                let _ = write!(out, "><p:val>{}</p:val></p:tav>", v.xml());
            }
            None => out.push_str("/>"),
        }
    };
    for r in list.children() {
        match (r.kind, &mut entry) {
            (kind::VALUE, e) => flush(e.replace((r.i32(0).unwrap_or(0), None, None))),
            (kind::VARIANT, Some(e)) if r.instance == 0 => e.1 = Value::of(&r),
            (kind::VARIANT, Some(e)) if r.instance == 1 => e.2 = Value::of(&r).and_then(Value::text),
            _ => {}
        }
    }
    flush(entry.take());
    out
}

/// A colour of a colour effect (`TimeAnimateColor`) at `at`.
fn color(atom: &Rec, at: usize) -> Option<String> {
    let part = |i: usize| atom.u32(at + 4 * i);
    match part(0)? {
        0 => Some(format!(r#"<a:srgbClr val="{:02X}{:02X}{:02X}"/>"#, part(1)?.min(255), part(2)?.min(255), part(3)?.min(255))),
        2 => scheme(part(1)?),
        _ => None,
    }
}

/// How far a colour effect moves each part of the colour (`TimeAnimateColorBy`).
fn offset_color(atom: &Rec) -> Option<String> {
    let part = |i: usize| atom.i32(4 + 4 * i).map(|v| i64::from(v.clamp(-360, 360)));
    let thousandths = |v: i64| v * 100_000 / 255;
    match part(0)? {
        0 => Some(format!(r#"<p:rgb r="{}" g="{}" b="{}"/>"#, thousandths(part(1)?), thousandths(part(2)?), thousandths(part(3)?))),
        1 => Some(format!(r#"<p:hsl h="{}" s="{}" l="{}"/>"#, part(1)? * 21_600_000 / 255, thousandths(part(2)?), thousandths(part(3)?))),
        _ => None,
    }
}

/// A colour by its place in the scheme.
pub fn scheme(index: u32) -> Option<String> {
    let name = pick(&["bg1", "tx1", "bg2", "tx2", "accent1", "accent2", "hlink", "folHlink"], index)?;
    Some(format!(r#"<a:schemeClr val="{name}"/>"#))
}

/// A value of any type (`TimeVariant`).
enum Value {
    Bool(bool),
    Int(i32),
    Float(f32),
    Text(String),
}

impl Value {
    fn of(r: &Rec) -> Option<Value> {
        let (kind, rest) = r.data.split_first()?;
        match kind {
            0 => Some(Value::Bool(*rest.first()? != 0)),
            1 => u32_at(rest, 0).map(|v| Value::Int(v as i32)),
            2 => u32_at(rest, 0).map(f32::from_bits).filter(|v| v.is_finite()).map(Value::Float),
            3 => Some(Value::Text(cstring(rest))),
            _ => None,
        }
    }

    fn text(self) -> Option<String> {
        match self {
            Value::Text(t) => Some(t),
            _ => None,
        }
    }

    fn xml(&self) -> String {
        match self {
            Value::Bool(v) => format!(r#"<p:boolVal val="{}"/>"#, u8::from(*v)),
            Value::Int(v) => format!(r#"<p:intVal val="{v}"/>"#),
            Value::Float(v) => format!(r#"<p:fltVal val="{v}"/>"#),
            // A colour is written "#3366cc [5]", with its place in the scheme.
            Value::Text(t) if t.starts_with('#') && t.ends_with(']') => {
                let place = t.rsplit_once('[').and_then(|(_, p)| p.trim_end_matches(']').trim().parse().ok());
                match place.and_then(scheme) {
                    Some(color) => format!("<p:clrVal>{color}</p:clrVal>"),
                    None => format!(r#"<p:strVal val="{}"/>"#, escaped(t)),
                }
            }
            Value::Text(t) => format!(r#"<p:strVal val="{}"/>"#, escaped(t)),
        }
    }
}

/// The `TimePropertyList` of a node or a behaviour.
struct Properties(Vec<(u16, Value)>);

impl Properties {
    fn of(r: &Rec) -> Properties {
        let list = r.child(kind::PROPERTIES);
        Properties(list.iter().flat_map(|l| l.children_of(kind::VARIANT)).filter_map(|v| Some((v.instance, Value::of(&v)?))).collect())
    }

    fn get(&self, id: u16) -> Option<&Value> {
        self.0.iter().find(|p| p.0 == id).map(|p| &p.1)
    }

    fn int(&self, id: u16) -> Option<u32> {
        match self.get(id)? {
            Value::Int(v) => u32::try_from(*v).ok(),
            Value::Bool(v) => Some(u32::from(*v)),
            _ => None,
        }
    }

    fn float(&self, id: u16) -> Option<f32> {
        match self.get(id)? {
            Value::Float(v) => Some(*v),
            _ => None,
        }
    }

    fn text(&self, id: u16) -> Option<String> {
        match self.get(id)? {
            Value::Text(t) if !t.is_empty() => Some(t.clone()),
            _ => None,
        }
    }
}

fn pick<'n>(names: &[&'n str], value: u32) -> Option<&'n str> {
    names.get(value as usize).copied()
}

fn scaled(v: f32, by: f32) -> i32 {
    (f64::from(v) * f64::from(by)).round() as i32
}

pub fn attr(out: &mut String, name: &str, value: Option<&str>) {
    if let Some(v) = value {
        let _ = write!(out, r#" {name}="{}""#, escaped(v));
    }
}

fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().filter(|c| !c.is_control() && !matches!(c, '\u{FFFE}' | '\u{FFFF}')) {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}
