// セルの外に書かれた文字を読む所（.xlsx・.xlsm）：セルのコメント（昔からのメモと、返信の付くスレッド）と、図形・テキストボックスの文字。
use crate::pkg::{attrs, open_zip, parse_cell, rels, sheet_parts, text_part, unescape};
use quick_xml::events::Event;
use quick_xml::Reader;
use std::collections::HashMap;

pub struct Comment {
    pub at: (u32, u32),
    pub author: Option<String>,
    pub text: String,
    pub replies: Vec<(Option<String>, String)>,
    pub done: bool,
}

// シートの上に置いた物。位置はセルの範囲 (始めの行, 始めの列, 終わりの行, 終わりの列) で、セルに結び付かない置き方なら None
pub struct Item {
    pub kind: Kind,
    pub name: String,
    pub text: String,
    pub hidden: bool,
    pub at: Option<Rect>,
    id: String,
    // 図形の形（ellipse・wedgeRectCallout など）と、形の調整の値
    pub geom: String,
    adj: HashMap<String, f64>,
    // 図形の大きさ（EMU）・左右と上下の反転・回転
    size: (f64, f64),
    flip: (bool, bool),
    rotated: bool,
    // 線の両端がつながる図形の id と、矢じりの有無（始め・終わり）
    ends: [Option<String>; 2],
    heads: [bool; 2],
    corner: [[i64; 4]; 2],
    // 吹き出しの先が指すセル。線なら「どこからどこへ」。画像の入っているファイル。チェックの状態
    pub points_to: Option<(u32, u32)>,
    // 文字の無い図形（丸囲みなど）が2つ以上のセルに掛かるときの、中心のあるセル
    pub center: Option<(u32, u32)>,
    pub path: Option<String>,
    pub file: Option<String>,
    pub checked: Option<&'static str>,
    pub radio: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Shape,
    Line,
    Image,
    Frame,
}

pub type Rect = (u32, u32, u32, u32);

pub struct Link {
    pub at: String,
    pub url: String,
}

pub struct SheetNotes {
    pub sheet: String,
    pub comments: Vec<Comment>,
    pub items: Vec<Item>,
    pub links: Vec<Link>,
}

type Attrs = HashMap<String, String>;

enum Node<'a> {
    Open(&'a str, Attrs),
    Close(&'a str),
    Text(String),
}

// XML を順にたどり、要素の始まりと終わり・文字を、外側の要素の並びと一緒に f に渡す（要素の名前は接頭辞を除く）
fn walk(xml: &str, mut f: impl FnMut(Node, &[String])) {
    let mut rd = Reader::from_str(xml);
    rd.config_mut().expand_empty_elements = true;
    let mut path: Vec<String> = Vec::new();
    loop {
        match rd.read_event() {
            Ok(Event::Start(e)) => {
                let name = e.local_name().as_ref().to_string();
                f(Node::Open(&name, attrs(&e)), &path);
                path.push(name);
            }
            Ok(Event::End(_)) => {
                if let Some(name) = path.pop() {
                    f(Node::Close(&name), &path);
                }
            }
            Ok(Event::Text(t)) => f(Node::Text(t.xml10_content().into_owned()), &path),
            Ok(Event::CData(t)) => f(Node::Text(t.xml10_content().into_owned()), &path),
            Ok(Event::GeneralRef(g)) => f(Node::Text(unescape(&format!("&{};", g.xml10_content()))), &path),
            Ok(Event::Eof) | Err(_) => return,
            Ok(_) => {}
        }
    }
}

fn last(path: &[String]) -> &str {
    path.last().map_or("", String::as_str)
}

fn within(path: &[String], name: &str) -> bool {
    path.iter().any(|p| p == name)
}

// 昔からのコメント（メモ）。スレッドのあるセルには、古い Excel 向けの案内文が同じ形で入る（作者が tc=…）ので除く
fn legacy(xml: &str) -> Vec<Comment> {
    let mut authors: Vec<String> = Vec::new();
    let mut out: Vec<Comment> = Vec::new();
    walk(xml, |n, path| match n {
        Node::Open("author", _) => authors.push(String::new()),
        Node::Open("comment", a) => {
            let author = a.get("authorId").and_then(|i| i.parse::<usize>().ok()).and_then(|i| authors.get(i).cloned());
            let at = a.get("ref").and_then(|r| parse_cell(r)).unwrap_or((0, 0));
            out.push(Comment { at, author, text: String::new(), replies: Vec::new(), done: false });
        }
        Node::Text(t) if last(path) == "author" => {
            if let Some(a) = authors.last_mut() {
                a.push_str(&t);
            }
        }
        Node::Text(t) if last(path) == "t" && within(path, "comment") && !within(path, "rPh") => {
            if let Some(c) = out.last_mut() {
                c.text.push_str(&t);
            }
        }
        _ => {}
    });
    out.retain(|c| !c.author.as_deref().is_some_and(|a| a.starts_with("tc=")));
    for c in &mut out {
        c.author = c.author.take().filter(|a| !a.trim().is_empty());
    }
    out
}

fn threaded(xml: &str, people: &HashMap<String, String>) -> Vec<Comment> {
    struct Post {
        id: String,
        parent: Option<String>,
        c: Comment,
    }
    let mut items: Vec<Post> = Vec::new();
    walk(xml, |n, path| match n {
        Node::Open("threadedComment", a) => items.push(Post {
            id: a.get("id").cloned().unwrap_or_default(),
            parent: a.get("parentId").cloned(),
            c: Comment {
                at: a.get("ref").and_then(|r| parse_cell(r)).unwrap_or((0, 0)),
                author: a.get("personId").and_then(|p| people.get(p).cloned()),
                text: String::new(),
                replies: Vec::new(),
                done: matches!(a.get("done").map(String::as_str), Some("1" | "true")),
            },
        }),
        Node::Text(t) if last(path) == "text" => {
            if let Some(i) = items.last_mut() {
                i.c.text.push_str(&t);
            }
        }
        _ => {}
    });
    // 返信は、元のコメントの下に書いてある順に入れる。元が見つからない返信は1件のコメントとして残す
    let (heads, replies): (Vec<Post>, Vec<Post>) = items.into_iter().partition(|i| i.parent.is_none());
    let index: HashMap<String, usize> = heads.iter().enumerate().map(|(n, i)| (i.id.clone(), n)).collect();
    let mut out: Vec<Comment> = heads.into_iter().map(|i| i.c).collect();
    for r in replies {
        match r.parent.and_then(|p| index.get(&p).copied()) {
            Some(n) => out[n].replies.push((r.c.author, r.c.text)),
            None => out.push(r.c),
        }
    }
    out
}

fn yes(v: Option<&String>) -> bool {
    matches!(v.map(String::as_str), Some("1" | "true"))
}

// 図形・線・画像・グラフ。グループの中の物も1つずつ出し、位置はグループのものを使う
fn items(xml: &str) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    // from・to の (列, 列の中のずれ, 行, 行の中のずれ)
    let mut corner = [[0i64; 4]; 2];
    let mut seen = [false; 2];
    let mut first = 0;
    walk(xml, |n, path| {
        // 同じ図形の、古い Excel 向けの写し
        if within(path, "Fallback") {
            return;
        }
        let anchor = |s: &str| matches!(s, "twoCellAnchor" | "oneCellAnchor" | "absoluteAnchor");
        match n {
            Node::Open(s, _) if anchor(s) => (corner, seen, first) = ([[0; 4]; 2], [false; 2], out.len()),
            Node::Open(s @ ("sp" | "cxnSp" | "pic" | "graphicFrame"), _) => out.push(Item {
                kind: match s {
                    "sp" => Kind::Shape,
                    "cxnSp" => Kind::Line,
                    "pic" => Kind::Image,
                    _ => Kind::Frame,
                },
                name: String::new(),
                text: String::new(),
                hidden: false,
                at: None,
                id: String::new(),
                geom: String::new(),
                adj: HashMap::new(),
                size: (0.0, 0.0),
                flip: (false, false),
                rotated: false,
                ends: [None, None],
                heads: [false; 2],
                corner: [[0; 4]; 2],
                points_to: None,
                center: None,
                path: None,
                file: None,
                checked: None,
                radio: false,
            }),
            Node::Open(name, a) => {
                let Some(s) = out[first..].last_mut() else { return };
                let num = |k: &str| a.get(k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
                match (last(path), name) {
                    ("nvSpPr" | "nvCxnSpPr" | "nvPicPr" | "nvGraphicFramePr", "cNvPr") => {
                        s.id = a.get("id").cloned().unwrap_or_default();
                        s.name = a.get("name").cloned().unwrap_or_default();
                        s.hidden = yes(a.get("hidden"));
                        // 画像の説明（代替テキスト）は、画像の文字として出す
                        if s.kind == Kind::Image {
                            s.text = a.get("descr").cloned().unwrap_or_default();
                        }
                    }
                    (_, "stCxn") => s.ends[0] = a.get("id").cloned(),
                    (_, "endCxn") => s.ends[1] = a.get("id").cloned(),
                    ("ln", "headEnd") => s.heads[0] = a.get("type").is_some_and(|t| t != "none"),
                    ("ln", "tailEnd") => s.heads[1] = a.get("type").is_some_and(|t| t != "none"),
                    ("spPr", "xfrm") => {
                        s.flip = (yes(a.get("flipH")), yes(a.get("flipV")));
                        s.rotated = num("rot") != 0.0;
                    }
                    ("xfrm", "ext") if within(path, "spPr") => s.size = (num("cx"), num("cy")),
                    ("spPr", "prstGeom") => s.geom = a.get("prst").cloned().unwrap_or_default(),
                    ("avLst", "gd") => {
                        let v = a.get("fmla").and_then(|f| f.strip_prefix("val ")).and_then(|v| v.trim().parse().ok());
                        if let (Some(k), Some(v)) = (a.get("name"), v) {
                            s.adj.insert(k.clone(), v);
                        }
                    }
                    (_, "blip") => s.file = a.get("embed").or(a.get("link")).cloned(),
                    _ => {}
                }
            }
            Node::Text(t) => {
                let side = match path.iter().rev().nth(1).map(String::as_str) {
                    Some("from") => Some(0),
                    Some("to") => Some(1),
                    _ => None,
                };
                let slot = ["col", "colOff", "row", "rowOff"].iter().position(|k| *k == last(path));
                if let (Some(i), Some(k)) = (side, slot) {
                    corner[i][k] = t.trim().parse().unwrap_or(0).max(0);
                    seen[i] = true;
                } else if last(path) == "t" && within(path, "txBody") {
                    if let Some(s) = out.last_mut() {
                        s.text.push_str(&t);
                    }
                }
            }
            Node::Close("p" | "br") if within(path, "txBody") => {
                if let Some(s) = out.last_mut() {
                    s.text.push('\n');
                }
            }
            Node::Close(s) if anchor(s) && seen[0] => {
                let [f, t] = corner;
                // 終わりがセルの左端・上端ちょうどなら、1つ手前のセルまで
                let end = |start: i64, at: i64, off: i64| if !seen[1] { start } else if off == 0 && at > start { at - 1 } else { at.max(start) };
                let at = (f[2] as u32, f[0] as u32, end(f[2], t[2], t[3]) as u32, end(f[0], t[0], t[1]) as u32);
                let alone = out.len() == first + 1 && seen[1];
                for s in &mut out[first..] {
                    s.at = Some(at);
                    // グループの中の物は、自分の角が分からないので、先や両端のセルを計算しない
                    if alone {
                        s.corner = corner;
                    } else {
                        s.size = (0.0, 0.0);
                    }
                }
            }
            _ => {}
        }
    });
    for s in &mut out {
        s.text = s.text.trim().to_string();
    }
    out
}

// 列の幅と行の高さ、リンク、フォームの部品（チェックボックスなど）の番号。シートを1回たどって集める
struct Sheet {
    cols: Vec<(u32, u32, f64)>,
    default_col: f64,
    rows: HashMap<u32, f64>,
    default_row: f64,
    links: Vec<(String, Option<String>, Option<String>)>,
    controls: Vec<(String, String)>,
}

fn sheet_info(z: &mut zip::ZipArchive<std::fs::File>, part: &str) -> Option<Sheet> {
    let mut s = Sheet { cols: Vec::new(), default_col: 8.43, rows: HashMap::new(), default_row: 15.0, links: Vec::new(), controls: Vec::new() };
    let mut rd = Reader::from_reader(std::io::BufReader::new(z.by_name(part).ok()?));
    let mut buf = Vec::new();
    let mut row = 0;
    loop {
        buf.clear();
        let e = match rd.read_event_into(&mut buf) {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => e,
            Ok(Event::Eof) | Err(_) => return Some(s),
            Ok(_) => continue,
        };
        let name = e.local_name();
        if !matches!(name.as_ref(), "sheetFormatPr" | "col" | "row" | "hyperlink" | "control") {
            continue;
        }
        let a = attrs(&e);
        let num = |k: &str| a.get(k).and_then(|v| v.parse::<f64>().ok());
        match name.as_ref() {
            "sheetFormatPr" => {
                s.default_col = num("defaultColWidth").unwrap_or(num("baseColWidth").unwrap_or(8.0) + 0.43);
                s.default_row = num("defaultRowHeight").unwrap_or(15.0);
            }
            "col" => {
                let w = if yes(a.get("hidden")) { 0.0 } else { num("width").unwrap_or(s.default_col) };
                s.cols.push((num("min").unwrap_or(1.0) as u32, num("max").unwrap_or(1.0) as u32, w));
            }
            "row" => {
                row = num("r").map_or(row + 1, |r| r as u32);
                if yes(a.get("hidden")) {
                    s.rows.insert(row, 0.0);
                } else if let Some(h) = num("ht") {
                    s.rows.insert(row, h);
                }
            }
            "hyperlink" => s.links.push((a.get("ref").cloned().unwrap_or_default(), a.get("id").cloned(), a.get("location").cloned())),
            _ => s.controls.extend(a.get("shapeId").cloned().zip(a.get("id").cloned())),
        }
    }
}

// セル start の端から d だけ進んだ所のセル。size は番号（0 始まり）→ 大きさ
fn step(start: i64, d: f64, size: impl Fn(i64) -> f64) -> Option<u32> {
    let (mut at, mut d) = (start, d);
    while d < 0.0 {
        at -= 1;
        if at < 0 {
            return None;
        }
        d += size(at);
    }
    while at < 1_048_576 && d >= size(at) {
        d -= size(at);
        at += 1;
    }
    Some(at as u32)
}

// 吹き出しの先のセル。先の位置は、図形の大きさに対する割合で入っている
fn tip(s: &Item, sh: &Sheet) -> Option<(u32, u32)> {
    let adj = |k: &str, d: f64| s.adj.get(k).copied().unwrap_or(d) / 100_000.0;
    // 図形の左上から見た先の位置（割合）
    let (mut x, mut y) = match s.geom.as_str() {
        "wedgeRectCallout" | "wedgeRoundRectCallout" | "wedgeEllipseCallout" | "cloudCallout" => (0.5 + adj("adj1", -20833.0), 0.5 + adj("adj2", 62500.0)),
        "borderCallout1" | "callout1" | "accentCallout1" | "accentBorderCallout1" => (adj("adj4", -38333.0), adj("adj3", 112_500.0)),
        _ => return None,
    };
    if s.flip.0 {
        x = 1.0 - x;
    }
    if s.flip.1 {
        y = 1.0 - y;
    }
    cell_at(s, sh, x, y)
}

impl Sheet {
    fn chars(&self, c: i64) -> f64 {
        self.cols.iter().find(|k| (k.0..=k.1).contains(&(c as u32 + 1))).map_or(self.default_col, |k| k.2)
    }
    fn points(&self, r: i64) -> f64 {
        self.rows.get(&(r as u32 + 1)).copied().unwrap_or(self.default_row)
    }
}

// 列の幅1文字分と、行の高さ1ポイント分の長さ（EMU）。列の実際の幅は標準のフォントで変わり、画面の倍率でも丸まるので、
// 図形が列や行をまたいでいれば、図形の大きさから逆算する。またいでいなければ目安を返し、2つ目を false にする
fn scale(s: &Item, sh: &Sheet) -> Option<((f64, bool), (f64, bool))> {
    let [f, t] = s.corner;
    let (w, h) = s.size;
    if s.rotated || (w <= 0.0 && h <= 0.0) {
        return None;
    }
    let solve = |spanned: f64, len: f64, guess: f64| {
        let unit = len / spanned;
        // 記録された大きさが古くて合わないときは使わない
        if spanned > 0.0 && (guess * 0.6..guess * 1.6).contains(&unit) { (unit, true) } else { (guess, false) }
    };
    Some((
        solve((f[0]..t[0]).map(|c| sh.chars(c)).sum(), w + (f[1] - t[1]) as f64, 7.6 * 9525.0),
        solve((f[2]..t[2]).map(|r| sh.points(r)).sum(), h + (f[3] - t[3]) as f64, 12700.0),
    ))
}

// 図形の左上から見た位置（図形の大きさに対する割合）にあるセル
fn cell_at(s: &Item, sh: &Sheet, x: f64, y: f64) -> Option<(u32, u32)> {
    let ((col_unit, _), (row_unit, _)) = scale(s, sh)?;
    let f = s.corner[0];
    let col = step(f[0], f[1] as f64 + x * s.size.0, |c| sh.chars(c) * col_unit)?;
    let row = step(f[2], f[3] as f64 + y * s.size.1, |r| sh.points(r) * row_unit)?;
    Some((row, col.min(16383)))
}

// 隣のセルに 1 ピクセル足らず掛かっているだけなら、そのセルは範囲に入れない（セルにぴったり合わせて描いた図形でも、
// Excel の記録では端がわずかにはみ出す）
fn trim(s: &Item, sh: &Sheet) -> Option<Rect> {
    const PIXEL: f64 = 9525.0;
    let mut r = s.at?;
    let [f, t] = s.corner;
    if s.corner == [[0; 4]; 2] {
        return Some(r);
    }
    if r.3 > r.1 && r.3 as i64 == t[0] && (t[1] as f64) < PIXEL {
        r.3 -= 1;
    }
    if r.2 > r.0 && r.2 as i64 == t[2] && (t[3] as f64) < PIXEL {
        r.2 -= 1;
    }
    if let Some(((col_unit, col_ok), (row_unit, row_ok))) = scale(s, sh) {
        if col_ok && r.3 > r.1 && sh.chars(f[0]) * col_unit - (f[1] as f64) < PIXEL {
            r.1 += 1;
        }
        if row_ok && r.2 > r.0 && sh.points(f[2]) * row_unit - (f[3] as f64) < PIXEL {
            r.0 += 1;
        }
    }
    Some(r)
}

// 線の「どこからどこへ」。図形につながっていれば図形の文字、つながっていなければ端のセル
fn describe_line(s: &Item, labels: &HashMap<String, String>, cell: impl Fn(u32, u32) -> String) -> Option<String> {
    let free = s.corner != [[0; 4]; 2];
    let r = s.at?;
    let end = |i: usize| -> Option<String> {
        if let Some(l) = s.ends[i].as_ref().and_then(|id| labels.get(id)) {
            return Some(format!("「{l}」"));
        }
        // 線は左上から右下へ引いたものとして記録され、向きは反転で表す
        let (right, low) = ((i == 1) != s.flip.0, (i == 1) != s.flip.1);
        (free && !s.rotated).then(|| cell(if low { r.2 } else { r.0 }, if right { r.3 } else { r.1 }))
    };
    let (a, b) = (end(0)?, end(1)?);
    Some(match s.heads {
        [false, true] => format!("{a} → {b}"),
        [true, false] => format!("{b} → {a}"),
        [true, true] => format!("{a} ⇔ {b}"),
        _ => format!("{a} ― {b}"),
    })
}

// チェックの状態と、ラジオボタンか
fn checked(xml: &str) -> Option<(&'static str, bool)> {
    let mut found = None;
    walk(xml, |n, _| {
        if let Node::Open("formControlPr", a) = n {
            if let Some(kind @ ("CheckBox" | "Radio")) = a.get("objectType").map(String::as_str) {
                let state = match a.get("checked").map(String::as_str) {
                    Some("Checked") => "on",
                    Some("Mixed") => "mixed",
                    _ => "off",
                };
                found = Some((state, kind == "Radio"));
            }
        }
    });
    found
}

// sheet を省くと全部のシート。deep でなければ、数を数えるのに要る所だけを読む（シートの XML をたどらない）
pub fn read(file: &str, sheet: Option<&str>, deep: bool, cell: impl Fn(u32, u32) -> String + Copy) -> Result<Vec<SheetNotes>, String> {
    let mut z = open_zip(file)?;
    let mut people = HashMap::new();
    for (_, part) in rels(&mut z, "xl/workbook.xml").into_iter().filter(|(_, t)| t.contains("/persons/")) {
        walk(&text_part(&mut z, &part).unwrap_or_default(), |n, _| {
            if let Node::Open("person", a) = n {
                if let (Some(id), Some(name)) = (a.get("id"), a.get("displayName")) {
                    people.insert(id.clone(), name.clone());
                }
            }
        });
    }
    let mut out = Vec::new();
    for (name, part) in sheet_parts(&mut z)? {
        if sheet.is_some_and(|s| s != name) {
            continue;
        }
        let mut s = SheetNotes { sheet: name, comments: Vec::new(), items: Vec::new(), links: Vec::new() };
        let info = if deep { sheet_info(&mut z, &part) } else { None };
        let sheet_rels = rels(&mut z, &part);
        for (_, target) in &sheet_rels {
            let file = target.rsplit('/').next().unwrap_or("");
            if !file.ends_with(".xml") {
                continue; // 昔の図（.vml）には、コメントの枠と昔の部品だけが入る
            }
            if target.contains("/threadedComments/") {
                s.comments.extend(threaded(&text_part(&mut z, target).unwrap_or_default(), &people));
            } else if file.starts_with("comment") || target.contains("/comments/") {
                s.comments.extend(legacy(&text_part(&mut z, target).unwrap_or_default()));
            } else if target.contains("/drawings/") {
                let mut found = items(&text_part(&mut z, target).unwrap_or_default());
                let media = rels(&mut z, target);
                for i in &mut found {
                    i.file = i.file.take().and_then(|id| media.iter().find(|m| m.0 == id)).map(|m| m.1.clone());
                }
                s.items.extend(found);
            }
        }
        if let Some(info) = info {
            let labels: HashMap<String, String> =
                s.items.iter().map(|i| (i.id.clone(), if i.text.is_empty() { i.name.clone() } else { i.text.replace('\n', " ") })).collect();
            for (shape, id) in &info.controls {
                let Some((_, target)) = sheet_rels.iter().find(|r| r.0 == *id) else { continue };
                let state = checked(&text_part(&mut z, target).unwrap_or_default());
                if let Some(i) = s.items.iter_mut().find(|i| i.id == *shape) {
                    // 部品は、図としては隠した図形で入っている
                    (i.checked, i.radio, i.hidden) = (state.map(|s| s.0), state.is_some_and(|s| s.1), false);
                }
            }
            for i in &mut s.items {
                i.at = trim(i, &info);
                i.points_to = tip(i, &info);
                if i.kind == Kind::Shape && i.text.is_empty() && i.at.is_some_and(|r| (r.0, r.1) != (r.2, r.3)) {
                    i.center = cell_at(i, &info, 0.5, 0.5);
                }
                if i.kind == Kind::Line {
                    i.path = describe_line(i, &labels, cell);
                }
            }
            for (at, id, location) in info.links {
                let url = id.and_then(|id| link_target(&mut z, &part, &id));
                let place = location.map(|l| format!("#{l}")).unwrap_or_default();
                s.links.push(Link { at, url: url.unwrap_or_default() + &place });
            }
        }
        s.comments.sort_by_key(|c| c.at);
        s.items.sort_by_key(|x| x.at.map(|a| (a.0, a.1)));
        out.push(s);
    }
    Ok(out)
}

// リンク先は外のアドレスなので、zip の中のパスとして解かずに書いてあるまま使う
fn link_target(z: &mut zip::ZipArchive<std::fs::File>, part: &str, id: &str) -> Option<String> {
    let (dir, f) = part.rsplit_once('/')?;
    let xml = text_part(z, &format!("{dir}/_rels/{f}.rels"))?;
    crate::pkg::elements(&xml, "Relationship").into_iter().find(|a| a.get("Id").is_some_and(|i| i == id))?.remove("Target")
}
