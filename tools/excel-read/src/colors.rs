// 文字の色・塗りつぶし・取り消し線・条件付き書式を読む所（.xlsx・.xlsm）。
// セルの色は styles.xml の番号（cellXfs）で決まり、テーマの色と濃淡（tint）・昔の色番号（indexed）は RGB に直す。
use crate::pkg::{attrs, unescape, Runs};
use quick_xml::events::Event;
use quick_xml::Reader;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead, Read};

// 色はどれも "#RRGGBB"。標準の文字の色（黒とブックの既定の色）と、塗りなし・白の塗りは None
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Style {
    pub font: Option<String>,
    pub fill: Option<String>,
    pub strike: bool,
}

impl Style {
    pub fn is_plain(&self) -> bool {
        self.font.is_none() && self.fill.is_none() && !self.strike
    }
}

// 1つのセルの中で、文字の一部だけに付いた書式
#[derive(Clone, PartialEq, Debug)]
pub struct Part {
    pub text: String,
    pub font: Option<String>,
    pub strike: bool,
}

pub struct Rule {
    pub kind: String,
    pub range: String,
    pub op: Option<String>,
    pub formulas: Vec<String>,
    pub text: Option<String>,
    pub style: Style,
    // カラースケール・データバーの色と、区切りの点。アイコンの種類
    pub colors: Vec<String>,
    pub points: Vec<String>,
    pub icons: Option<String>,
    pub priority: i64,
    x14: bool,
}

type Attrs = HashMap<String, String>;

fn on(a: &Attrs) -> bool {
    !matches!(a.get("val").map(String::as_str), Some("0" | "false"))
}

// ---- 色の値 -----------------------------------------------------------------------------------------

// 昔の色番号 8〜63（ECMA-376 Part 1 の 18.8.27）。0〜7 は 8〜15 と同じ
const INDEXED: [u32; 56] = [
    0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF, 0x800000, 0x008000, 0x000080, 0x808000, 0x800080, 0x008080,
    0xC0C0C0, 0x808080, 0x9999FF, 0x993366, 0xFFFFCC, 0xCCFFFF, 0x660066, 0xFF8080, 0x0066CC, 0xCCCCFF, 0x000080, 0xFF00FF, 0xFFFF00, 0x00FFFF,
    0x800080, 0x800000, 0x008080, 0x0000FF, 0x00CCFF, 0xCCFFFF, 0xCCFFCC, 0xFFFF99, 0x99CCFF, 0xFF99CC, 0xCC99FF, 0xFFCC99, 0x3366FF, 0x33CCCC,
    0x99CC00, 0xFFCC00, 0xFF9900, 0xFF6600, 0x666699, 0x969696, 0x003366, 0x339966, 0x003300, 0x333300, 0x993300, 0x993366, 0x333399, 0x333333,
];

// テーマの無いブックで使う Office の色。並びは theme 属性の番号（lt1・dk1・lt2・dk2・accent1〜6・hlink・folHlink）
const OFFICE: [u32; 12] =
    [0xFFFFFF, 0x000000, 0xE7E6E6, 0x44546A, 0x4472C4, 0xED7D31, 0xA5A5A5, 0xFFC000, 0x5B9BD5, 0x70AD47, 0x0563C1, 0x954F72];

fn hex(s: &str) -> Option<u32> {
    // ARGB の A は Excel が見ないので捨てる
    let s = s.get(s.len().checked_sub(6)?..)?;
    u32::from_str_radix(s, 16).ok()
}

fn hsl(rgb: u32) -> (f64, f64, f64) {
    let [r, g, b] = [(rgb >> 16) & 255, (rgb >> 8) & 255, rgb & 255].map(|v| v as f64 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((max + min) / 2.0, max - min);
    if d == 0.0 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == r { ((g - b) / d).rem_euclid(6.0) } else if max == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    (h * 60.0, s, l)
}

fn from_hsl(h: f64, s: f64, l: f64) -> u32 {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    [r, g, b].iter().fold(0, |acc, v| (acc << 8) | ((v + m) * 255.0).round().clamp(0.0, 255.0) as u32)
}

// 色番号とテーマの色の表。色の要素（rgb・theme・indexed と tint）を "#RRGGBB" にする
pub struct Palette {
    theme: Vec<u32>,
    indexed: Vec<u32>,
}

impl Palette {
    fn color(&self, a: &Attrs) -> Option<String> {
        let rgb = if let Some(v) = a.get("rgb") {
            hex(v)?
        } else if let Some(t) = a.get("theme") {
            *self.theme.get(t.parse::<usize>().ok()?)?
        } else {
            // 64・65 は画面の標準の文字と背景の色で、auto と同じに扱う
            let i: usize = a.get("indexed")?.parse().ok()?;
            *self.indexed.get(i)?
        };
        let tint: f64 = a.get("tint").and_then(|t| t.parse().ok()).unwrap_or(0.0);
        let rgb = if tint == 0.0 {
            rgb
        } else {
            let (h, s, l) = hsl(rgb);
            from_hsl(h, s, if tint < 0.0 { l * (1.0 + tint) } else { l * (1.0 - tint) + tint }.clamp(0.0, 1.0))
        };
        Some(format!("#{rgb:06X}"))
    }
}

// 人が呼ぶおおよその色の名前を付ける。"赤 #FF0000"
pub fn label(color: &str) -> String {
    let (code, rest) = color.split_at(color.len().min(7));
    let Some(rgb) = hex(code) else { return color.to_string() };
    let (h, s, l) = hsl(rgb);
    let chroma = s * (1.0 - (2.0 * l - 1.0).abs());
    let name = if chroma < 0.06 {
        match l {
            _ if l > 0.97 => "白",
            _ if l < 0.08 => "黒",
            _ => "灰",
        }
    } else {
        match h {
            _ if !(15.0..345.0).contains(&h) => "赤",
            _ if h < 47.0 && l < 0.4 => "茶",
            _ if h < 40.0 || (h < 47.0 && l < 0.6) => "オレンジ",
            _ if h < 70.0 => "黄",
            _ if h < 100.0 => "黄緑",
            _ if h < 165.0 => "緑",
            _ if h < 200.0 => "水色",
            _ if h < 255.0 => "青",
            _ if h < 290.0 => "紫",
            _ => "ピンク",
        }
    };
    let tone = match name {
        "白" | "黒" | "茶" => "",
        _ if l > 0.8 => "薄い",
        _ if l < 0.3 => "濃い",
        _ => "",
    };
    format!("{tone}{name} {code}{rest}")
}

// ---- styles.xml --------------------------------------------------------------------------------------

pub struct Styles {
    // cellXfs の番号 → 書式
    pub xfs: Vec<Style>,
    dxfs: Vec<Style>,
    palette: Palette,
    base: Option<String>,
}

// fill・font の中の要素を1つずつ受けて、書式を組み立てる。セルの書式でも条件付き書式（dxf）でも使う
#[derive(Default)]
struct Builder {
    font: Option<String>,
    strike: bool,
    pattern: Option<String>,
    fg: Option<String>,
    bg: Option<String>,
    stops: Vec<String>,
}

impl Builder {
    fn feed(&mut self, name: &str, a: &Attrs, parent: &str, p: &Palette) {
        match (parent, name) {
            ("font" | "rPr", "color") => self.font = p.color(a),
            ("font" | "rPr", "strike") => self.strike = on(a),
            (_, "patternFill") => self.pattern = Some(a.get("patternType").cloned().unwrap_or_default()),
            ("patternFill", "fgColor") => self.fg = p.color(a),
            ("patternFill", "bgColor") => self.bg = p.color(a),
            ("stop", "color") => self.stops.extend(p.color(a)),
            _ => {}
        }
    }

    fn fill(&self, dxf: bool) -> Option<String> {
        if let Some(c) = self.stops.last() {
            return Some(format!("{c}（グラデーション）"));
        }
        let c = match self.pattern.as_deref()? {
            // 条件付き書式の塗りは、種類を省くと塗りつぶしで、色は bgColor に入る
            "" | "solid" if dxf => self.bg.clone().or_else(|| self.fg.clone()),
            "" | "none" => None,
            "solid" => self.fg.clone(),
            _ => Some(format!("{}（網かけ）", self.fg.clone().or_else(|| self.bg.clone()).unwrap_or("#000000".into()))),
        };
        c.filter(|c| dxf || c != "#FFFFFF")
    }
}

fn theme_colors(xml: Option<String>) -> Vec<u32> {
    let mut found: HashMap<String, u32> = HashMap::new();
    if let Some(xml) = xml {
        let mut rd = Reader::from_str(&xml);
        let (mut slot, mut inside) = (String::new(), false);
        while let Ok(ev) = rd.read_event() {
            match ev {
                Event::Eof => break,
                Event::End(e) if e.local_name().as_ref() == "clrScheme" => break,
                Event::Start(e) | Event::Empty(e) => {
                    let name = e.local_name().as_ref().to_string();
                    let a = attrs(&e);
                    match name.as_str() {
                        "clrScheme" => inside = true,
                        "srgbClr" | "sysClr" if inside => {
                            if let Some(c) = a.get("lastClr").or(a.get("val")).and_then(|v| hex(v)) {
                                found.entry(slot.clone()).or_insert(c);
                            }
                        }
                        _ => slot = name,
                    }
                }
                _ => {}
            }
        }
    }
    let slots = ["lt1", "dk1", "lt2", "dk2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"];
    slots.iter().zip(OFFICE).map(|(s, d)| found.get(*s).copied().unwrap_or(d)).collect()
}

impl Styles {
    pub fn read(styles: Option<String>, theme: Option<String>) -> Styles {
        let indexed = INDEXED[..8].iter().chain(&INDEXED).copied().collect();
        let mut st = Styles { xfs: Vec::new(), dxfs: Vec::new(), palette: Palette { theme: theme_colors(theme), indexed }, base: None };
        let Some(xml) = styles else { return st };
        // ブックが色番号の表を持っていれば、色を読む前に入れ替える（表は styles.xml の終わりの方にある）
        if xml.contains("indexedColors") {
            let own: Vec<u32> = crate::pkg::elements(&xml, "rgbColor").iter().filter_map(|a| hex(a.get("rgb")?)).collect();
            for (slot, c) in st.palette.indexed.iter_mut().zip(own) {
                *slot = c;
            }
        }
        let (mut fonts, mut fills): (Vec<(Option<String>, bool)>, Vec<Option<String>>) = (Vec::new(), Vec::new());
        let mut path: Vec<String> = Vec::new();
        let mut b = Builder::default();
        let mut rd = Reader::from_str(&xml);
        rd.config_mut().expand_empty_elements = true;
        while let Ok(ev) = rd.read_event() {
            match ev {
                Event::Eof => break,
                Event::Start(e) => {
                    let name = e.local_name().as_ref().to_string();
                    let a = attrs(&e);
                    let parent = path.last().map_or("", String::as_str);
                    match (parent, name.as_str()) {
                        ("fonts", "font") | ("fills", "fill") | ("dxfs", "dxf") => b = Builder::default(),
                        ("cellXfs", "xf") => {
                            let id = |k: &str| a.get(k).and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
                            let (font, strike) = fonts.get(id("fontId")).cloned().unwrap_or_default();
                            st.xfs.push(Style { font, strike, fill: fills.get(id("fillId")).cloned().flatten() });
                        }
                        _ => b.feed(&name, &a, parent, &st.palette),
                    }
                    path.push(name);
                }
                Event::End(_) => {
                    let name = path.pop().unwrap_or_default();
                    match (path.last().map_or("", String::as_str), name.as_str()) {
                        ("fonts", "font") => fonts.push((b.font.clone(), b.strike)),
                        ("fills", "fill") => fills.push(b.fill(false)),
                        ("dxfs", "dxf") => st.dxfs.push(Style { font: b.font.clone(), fill: b.fill(true), strike: b.strike }),
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        // 先頭の書式（標準のスタイル）の文字の色は、そのブックの地の色なので色として数えない
        st.base = st.xfs.first().and_then(|s| s.font.clone());
        for i in 0..st.xfs.len() {
            let font = st.xfs[i].font.take();
            st.xfs[i].font = st.plain_font(font);
        }
        st
    }

    fn plain_font(&self, c: Option<String>) -> Option<String> {
        c.filter(|c| c != "#000000" && Some(c) != self.base.as_ref())
    }
}

// ---- 文字の一部の書式 -------------------------------------------------------------------------------

// 書式の区切りごとの文字。own は自分の書式を持つか（無ければセルの書式のまま）
#[derive(Clone)]
pub struct Run {
    text: String,
    own: bool,
    font: Option<String>,
    strike: bool,
}

// si か is の中を、閉じるまで読む。ふりがな（rPh）は飛ばす
pub fn read_runs<B: BufRead>(rd: &mut Reader<B>, st: &Styles) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    let mut path: Vec<String> = Vec::new();
    let mut b = Builder::default();
    let mut buf = Vec::new();
    loop {
        buf.clear();
        let text = match rd.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let name = e.local_name().as_ref().to_string();
                if name == "r" {
                    b = Builder::default();
                    runs.push(Run { text: String::new(), own: false, font: None, strike: false });
                }
                b.feed(&name, &attrs(&e), path.last().map_or("", String::as_str), &st.palette);
                path.push(name);
                continue;
            }
            Ok(Event::Empty(e)) => {
                b.feed(e.local_name().as_ref(), &attrs(&e), path.last().map_or("", String::as_str), &st.palette);
                continue;
            }
            Ok(Event::End(_)) => {
                let Some(name) = path.pop() else { break };
                if let Some(r) = runs.last_mut().filter(|_| name == "rPr") {
                    (r.own, r.font, r.strike) = (true, st.plain_font(b.font.clone()), b.strike);
                }
                continue;
            }
            Ok(Event::Text(t)) => t.xml10_content().into_owned(),
            Ok(Event::GeneralRef(g)) => unescape(&format!("&{};", g.xml10_content())),
            Ok(Event::Eof) | Err(_) => break,
            Ok(_) => continue,
        };
        if path.last().is_some_and(|p| p == "t") && path.first().is_some_and(|p| p == "r") {
            if let Some(r) = runs.last_mut() {
                r.text.push_str(&text);
            }
        }
    }
    runs
}

// 共有の文字列のうち、文字の一部に書式のあるもの。番号 → 区切り。
// ほとんどのブックには無いので、書式の印（rPr）があるときだけ XML として読む
pub fn rich_strings(z: &mut zip::ZipArchive<std::fs::File>, part: &str, st: &Styles) -> HashMap<u32, Vec<Run>> {
    let mut found = HashMap::new();
    let Ok(mut first) = z.by_name(part) else { return found };
    let mut buf = vec![0u8; 1 << 16];
    let mut keep = 0;
    loop {
        let n = first.read(&mut buf[keep..]).unwrap_or(0);
        if n == 0 {
            return found;
        }
        let end = keep + n;
        if buf[..end].windows(3).any(|w| w == b"rPr") {
            break;
        }
        // 印が読み取りの切れ目をまたいでも見つかるように、終わりの2バイトを残す
        keep = end.min(2);
        buf.copy_within(end - keep..end, 0);
    }
    drop(first);
    let Ok(second) = z.by_name(part) else { return found };
    let mut rd = Reader::from_reader(std::io::BufReader::new(second));
    let mut buf = Vec::new();
    let mut i = 0;
    loop {
        buf.clear();
        match rd.read_event_into(&mut buf) {
            Ok(Event::Start(e)) if e.local_name().as_ref() == "si" => {
                let runs = read_runs(&mut rd, st);
                if runs.iter().any(|r| r.own) {
                    found.insert(i, runs);
                }
                i += 1;
            }
            Ok(Event::Empty(e)) if e.local_name().as_ref() == "si" => i += 1,
            Ok(Event::Eof) | Err(_) => return found,
            Ok(_) => {}
        }
    }
}

// ---- 1枚のシートの色 --------------------------------------------------------------------------------

pub struct Colors {
    pub xfs: Vec<Style>,
    // 色のある番号を使うセル。行か列の全体に色があるシートでは、色の無いセルも入れる（色の無いセルが行の色を打ち消すため）
    cells: Runs,
    rows: BTreeMap<u32, u32>,
    cols: Vec<(u32, u32, u32)>,
    // 文字の一部に書式のあるセルの、セル全体としての書式と、一部だけの書式
    rich: HashMap<(u32, u32), (Style, Vec<Part>)>,
    pub rules: Vec<Rule>,
}

pub struct Spot {
    pub style: Style,
    pub parts: Vec<Part>,
}

impl Colors {
    pub fn new(xfs: Vec<Style>) -> Colors {
        Colors { xfs, cells: Runs::default(), rows: BTreeMap::new(), cols: Vec::new(), rich: HashMap::new(), rules: Vec::new() }
    }

    fn colored(&self, xf: u32) -> bool {
        self.xfs.get(xf as usize).is_some_and(|s| !s.is_plain())
    }

    pub fn add_col(&mut self, min: u32, max: u32, xf: u32) {
        if self.colored(xf) {
            self.cols.push((min, max, xf));
        }
    }

    pub fn add_row(&mut self, r: u32, xf: u32) {
        if self.colored(xf) || !self.cols.is_empty() {
            self.rows.insert(r, xf);
        }
    }

    pub fn add_cell(&mut self, r: u32, c: u32, xf: u32) {
        if self.colored(xf) || self.rows.contains_key(&r) || !self.cols.is_empty() {
            self.cells.add(r, c, xf);
        }
    }

    pub fn add_rich(&mut self, r: u32, c: u32, xf: u32, runs: &[Run]) {
        let base = self.xfs.get(xf as usize).cloned().unwrap_or_default();
        let parts: Vec<Part> = runs
            .iter()
            .filter(|r| !r.text.trim().is_empty())
            .map(|r| if r.own { (r, r.font.clone(), r.strike) } else { (r, base.font.clone(), base.strike) })
            .map(|(r, font, strike)| Part { text: r.text.clone(), font, strike })
            .collect();
        let Some(first) = parts.first().cloned() else { return };
        let mut whole = base.clone();
        if parts.iter().all(|p| (&p.font, p.strike) == (&first.font, first.strike)) {
            (whole.font, whole.strike) = (first.font, first.strike);
            if whole != base {
                self.rich.insert((r, c), (whole, Vec::new()));
            }
        } else {
            (whole.font, whole.strike) = (None, false);
            self.rich.insert((r, c), (whole, parts.into_iter().filter(|p| p.font.is_some() || p.strike).collect()));
        }
    }

    pub fn finish(&mut self) {
        self.cells.sort();
        // x14 の写し（データバーの拡張の設定）は、同じ範囲の元の規則があれば捨てる
        let base: HashSet<(String, String)> = self.rules.iter().filter(|r| !r.x14).map(|r| (r.kind.clone(), r.range.clone())).collect();
        self.rules.retain(|r| !r.x14 || r.kind != "dataBar" || !base.contains(&(r.kind.clone(), r.range.clone())));
        self.rules.sort_by_key(|r| r.priority);
    }

    // セルの色が1つも無い（条件付き書式は別）
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty() && self.rich.is_empty() && self.cols.is_empty() && self.rows.is_empty()
    }

    fn xf_at(&self, r: u32, c: u32) -> Option<u32> {
        // 書いてあるセルはセルの書式だけ。書いてないセルは行、列の順に見る
        self.cells.get(r, c).or_else(|| self.rows.get(&r).copied()).or_else(|| self.cols.iter().find(|x| (x.0..=x.1).contains(&c)).map(|x| x.2))
    }

    pub fn get(&self, r: u32, c: u32) -> Option<Spot> {
        if let Some((style, parts)) = self.rich.get(&(r, c)) {
            return Some(Spot { style: style.clone(), parts: parts.clone() }).filter(|s| !s.style.is_plain() || !s.parts.is_empty());
        }
        let style = self.xfs.get(self.xf_at(r, c)? as usize)?;
        (!style.is_plain()).then(|| Spot { style: style.clone(), parts: Vec::new() })
    }

    // 色のあるセルを含む範囲（行か列の全体の色は端が無いので数えない）
    pub fn extent(&self) -> Option<(u32, u32, u32, u32)> {
        let cells = self.cells.spans().filter(|(_, _, _, xf)| self.colored(*xf)).map(|(c, a, b, _)| (a, c, b, c));
        cells.chain(self.rich.keys().map(|&(r, c)| (r, c, r, c))).reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
    }

    // 範囲の中を、列ごとに、同じ書式の続く行にまとめて返す：(始めの行, 終わりの行, 列, 色)。skip（結合で覆われたセル）は除く
    fn spans(&self, (r0, c0, r1, c1): (u32, u32, u32, u32), skip: &HashSet<(u32, u32)>) -> Vec<(u32, u32, u32, Spot)> {
        let mut breaks: HashMap<u32, Vec<u32>> = HashMap::new();
        for &(r, c) in skip.iter().chain(self.rich.keys()) {
            breaks.entry(c).or_default().push(r);
        }
        let mut out = Vec::new();
        for c in c0..=c1 {
            // 書式の変わりうる行で区切り、区切りごとに先頭のセルの書式を見る
            let mut cuts = vec![r0, r1 + 1];
            let mut cut = |a: u32, b: u32| cuts.extend([a, b + 1].into_iter().filter(|r| (r0..=r1).contains(r)));
            self.cells.of(c).iter().for_each(|&(a, b, _)| cut(a, b));
            self.rows.range(r0..=r1).for_each(|(&r, _)| cut(r, r));
            breaks.get(&c).into_iter().flatten().for_each(|&r| cut(r, r));
            cuts.sort_unstable();
            cuts.dedup();
            for w in cuts.windows(2) {
                if !skip.contains(&(w[0], c)) {
                    if let Some(s) = self.get(w[0], c) {
                        out.push((w[0], w[1] - 1, c, s));
                    }
                }
            }
        }
        out
    }

    // 色ごとのまとめ。出てくる順（上の行から）
    pub fn groups(&self, range: (u32, u32, u32, u32), skip: &HashSet<(u32, u32)>) -> Vec<Group> {
        let mut found: Vec<Group> = Vec::new();
        let mut at: HashMap<(&'static str, String), usize> = HashMap::new();
        for (a, b, c, spot) in self.spans(range, skip) {
            for (kind, color) in spot.marks() {
                let i = *at.entry((kind, color.clone())).or_insert_with(|| {
                    found.push(Group { kind, color, cells: 0, rects: Vec::new(), parts: Vec::new() });
                    found.len() - 1
                });
                let g = &mut found[i];
                g.cells += (b - a + 1) as usize;
                g.rects.push((a, c, b, c));
                if kind == "part" {
                    g.parts.push(((a, c), spot.parts.iter().filter(|p| p.color() == g.color).map(|p| p.text.clone()).collect()));
                }
            }
        }
        for g in &mut found {
            g.join();
        }
        found.sort_by_key(|g| g.rects.first().map(|r| (r.0, r.1)));
        found
    }
}

impl Part {
    fn color(&self) -> String {
        match (&self.font, self.strike) {
            (Some(c), false) => c.clone(),
            (Some(c), true) => format!("{c}・取り消し線"),
            (None, _) => "取り消し線".into(),
        }
    }
}

impl Spot {
    // (種類, 色)。種類は font・fill・strike・part（文字の一部）
    pub fn marks(&self) -> Vec<(&'static str, String)> {
        let mut m = Vec::new();
        m.extend(self.style.font.iter().map(|c| ("font", c.clone())));
        m.extend(self.style.fill.iter().map(|c| ("fill", c.clone())));
        if self.style.strike {
            m.push(("strike", String::new()));
        }
        for p in &self.parts {
            if !m.iter().any(|(k, c)| *k == "part" && *c == p.color()) {
                m.push(("part", p.color()));
            }
        }
        m
    }

    pub fn describe(&self) -> String {
        let mut d: Vec<String> = self.marks().into_iter().filter(|(k, _)| *k != "part").map(|(k, c)| mark_label(k, &c)).collect();
        d.extend(self.parts.iter().map(|p| format!("{}「{}」", mark_label("part", &p.color()), p.text.trim())));
        d.join("・")
    }
}

// "文字 赤 #FF0000" など
pub fn mark_label(kind: &str, color: &str) -> String {
    match kind {
        "font" => format!("文字 {}", label(color)),
        "fill" => format!("塗り {}", label(color)),
        "strike" => "取り消し線".into(),
        _ if color.starts_with('#') => format!("一部の文字 {}", label(color)),
        _ => format!("一部の文字 {color}"),
    }
}

pub struct Group {
    pub kind: &'static str,
    pub color: String,
    pub cells: usize,
    // (始めの行, 始めの列, 終わりの行, 終わりの列)。行の順
    pub rects: Vec<(u32, u32, u32, u32)>,
    // 文字の一部だけの色のときの、セルと色の付いた文字
    pub parts: Vec<((u32, u32), Vec<String>)>,
}

impl Group {
    // 同じ列で続く行をつなぎ、そのあと同じ行の範囲が並ぶ列を1つの四角にまとめる（列の順に入っている前提）
    fn join(&mut self) {
        let mut cols: Vec<(u32, u32, u32, u32)> = Vec::new();
        for &r in &self.rects {
            match cols.last_mut() {
                Some(p) if p.1 == r.1 && p.2 + 1 == r.0 => p.2 = r.2,
                _ => cols.push(r),
            }
        }
        let mut out: Vec<(u32, u32, u32, u32)> = Vec::new();
        let mut open: HashMap<(u32, u32), usize> = HashMap::new();
        for r in cols {
            match open.get(&(r.0, r.2)) {
                Some(&i) if out[i].3 + 1 == r.1 => out[i].3 = r.3,
                _ => {
                    open.insert((r.0, r.2), out.len());
                    out.push(r);
                }
            }
        }
        out.sort_unstable();
        self.rects = out;
    }
}

// ---- 条件付き書式 -----------------------------------------------------------------------------------

// conditionalFormatting の中を、閉じるまで読む。x14 の規則は範囲が後ろの sqref に入る
pub fn read_rules<B: BufRead>(rd: &mut Reader<B>, range: Option<String>, x14: bool, st: &Styles, out: &mut Vec<Rule>) {
    let start = out.len();
    let mut range = range;
    let mut path: Vec<String> = Vec::new();
    let mut b = Builder::default();
    let mut buf = Vec::new();
    loop {
        buf.clear();
        let (e, empty) = match rd.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => (e, false),
            Ok(Event::Empty(e)) => (e, true),
            Ok(Event::End(_)) => {
                let Some(name) = path.pop() else { break };
                if let Some(r) = out[start..].last_mut().filter(|_| name == "dxf") {
                    r.style = Style { font: b.font.clone(), fill: b.fill(true), strike: b.strike };
                }
                continue;
            }
            Ok(ev @ (Event::Text(_) | Event::GeneralRef(_))) => {
                let text = match ev {
                    Event::Text(t) => t.xml10_content().into_owned(),
                    Event::GeneralRef(g) => unescape(&format!("&{};", g.xml10_content())),
                    _ => unreachable!(),
                };
                let parent = path.iter().rev().nth(1).map_or("", String::as_str);
                match path.last().map_or("", String::as_str) {
                    "sqref" => range.get_or_insert_with(String::new).push_str(&text),
                    "formula" | "f" => {
                        if let Some(r) = out[start..].last_mut() {
                            let list = if parent == "cfvo" { &mut r.points } else { &mut r.formulas };
                            if let Some(f) = list.last_mut() {
                                f.push_str(&text);
                            }
                        }
                    }
                    _ => {}
                }
                continue;
            }
            Ok(Event::Eof) | Err(_) => break,
            Ok(_) => continue,
        };
        let name = e.local_name().as_ref().to_string();
        let a = attrs(&e);
        let parent = path.last().map_or("", String::as_str);
        if name == "cfRule" {
            let s = |k: &str| a.get(k).cloned();
            let n = |k: &str| a.get(k).map(|v| format!("{k}={v}"));
            // 上位10件（top10）と平均より上（aboveAverage）は、条件が属性に入る
            let kind = s("type").unwrap_or_default();
            let keys: &[&str] = match kind.as_str() {
                "top10" => &["rank", "percent", "bottom"],
                "aboveAverage" => &["aboveAverage", "equalAverage", "stdDev"],
                "timePeriod" => &["timePeriod"],
                _ => &[],
            };
            let op = s("operator").or_else(|| {
                let l: Vec<String> = keys.iter().filter_map(|k| n(k)).collect();
                (!l.is_empty()).then(|| l.join(" "))
            });
            let style = s("dxfId").and_then(|v| v.parse::<usize>().ok()).and_then(|i| st.dxfs.get(i).cloned()).unwrap_or_default();
            let priority = s("priority").and_then(|v| v.parse().ok()).unwrap_or(i64::MAX);
            out.push(Rule {
                kind,
                range: String::new(),
                op,
                formulas: Vec::new(),
                text: s("text").filter(|t| !t.is_empty()),
                style,
                colors: Vec::new(),
                points: Vec::new(),
                icons: None,
                priority,
                x14,
            });
        } else if let Some(r) = out[start..].last_mut() {
            match (parent, name.as_str()) {
                (_, "dxf") => b = Builder::default(),
                ("cfRule", "formula" | "f") => r.formulas.push(String::new()),
                ("colorScale", "color") | ("dataBar", "color" | "fillColor") => r.colors.extend(st.palette.color(&a)),
                (_, "iconSet") => r.icons = Some(a.get("iconSet").cloned().unwrap_or("3TrafficLights1".into())),
                (_, "cfvo") => {
                    let v = a.get("val").map_or(String::new(), |v| format!(" {v}"));
                    r.points.push(format!("{}{v}", a.get("type").map_or("", String::as_str)));
                }
                ("cfvo", "f") => {
                    if let Some(p) = r.points.last_mut() {
                        p.push(' ');
                    }
                }
                _ => b.feed(&name, &a, parent, &st.palette),
            }
        }
        if !empty {
            path.push(name);
        }
    }
    for r in &mut out[start..] {
        r.range = range.clone().unwrap_or_default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_tint_and_indexed() {
        let p = Palette { theme: OFFICE.to_vec(), indexed: INDEXED[..8].iter().chain(&INDEXED).copied().collect() };
        let c = |l: &[(&str, &str)]| p.color(&l.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect());
        assert_eq!(c(&[("rgb", "FFFF0000")]).as_deref(), Some("#FF0000"));
        assert_eq!(c(&[("indexed", "10")]).as_deref(), Some("#FF0000"));
        assert_eq!(c(&[("indexed", "64")]), None);
        assert_eq!(c(&[("auto", "1")]), None);
        // Excel の「オレンジ、アクセント 2、白 + 基本色 80%」「青、アクセント 1、黒 + 基本色 50%」
        assert_eq!(c(&[("theme", "5"), ("tint", "0.79998168889431442")]).as_deref(), Some("#FBE5D6"));
        assert_eq!(c(&[("theme", "4"), ("tint", "-0.499984740745262")]).as_deref(), Some("#203864"));
    }

    #[test]
    fn names() {
        for (c, n) in [
            ("#FF0000", "赤"), ("#FFC000", "オレンジ"), ("#FFFF00", "黄"), ("#92D050", "黄緑"), ("#00B050", "緑"), ("#00B0F0", "水色"),
            ("#0070C0", "青"), ("#7030A0", "紫"), ("#FFC7CE", "薄い赤"), ("#FFEB9C", "薄い黄"), ("#FFF2CC", "薄い黄"), ("#C6EFCE", "薄い緑"),
            ("#D9D9D9", "薄い灰"), ("#FFFFFF", "白"), ("#833C0B", "茶"),
        ] {
            assert_eq!(label(c), format!("{n} {c}"));
        }
    }
}
