"""PowerPoint の無い環境でも、.pptx の中身を読む・ページを複製する（Python の標準の部品だけで動く）。

  read deck.pptx                          全ページの題名・文字・表・グラフの値・画像の代替の文・ノート・コメントを出す（.potx・.ppsx も）
  copy deck.pptx "ページの題名" "複製の題名" out.pptx
      そのページの複製をすぐ後ろに入れ、題名を変えて、別のファイルに保存する（グラフの値も別の物になる。ノートは写さない）

終了コード：0 できた／1 できなかった（元のファイルは変わらない）
"""
import os, posixpath, re, sys, zipfile
import xml.etree.ElementTree as ET
from xml.sax.saxutils import escape, unescape

A = "{http://schemas.openxmlformats.org/drawingml/2006/main}"
P = "{http://schemas.openxmlformats.org/presentationml/2006/main}"
C = "{http://schemas.openxmlformats.org/drawingml/2006/chart}"
R = "{http://schemas.openxmlformats.org/officeDocument/2006/relationships}"


def stop(msg):
    print(msg, file=sys.stderr)
    raise SystemExit(1)


def rels_of(part):
    return posixpath.join(posixpath.dirname(part), "_rels", posixpath.basename(part) + ".rels")


def links(z, part):
    """部品が指す先：Id → (種類, 部品の名前)。外へのリンクは入れない"""
    name = rels_of(part)
    if name not in z.namelist():
        return {}
    out = {}
    for r in ET.fromstring(z.read(name)):
        if r.get("TargetMode") != "External":
            t = r.get("Target")
            t = t.lstrip("/") if t.startswith("/") else posixpath.normpath(posixpath.join(posixpath.dirname(part), t))
            out[r.get("Id")] = (r.get("Type").rsplit("/", 1)[-1], t)
    return out


def open_deck(path):
    if not os.path.isfile(path):
        stop(f"{path} が無い")
    if not zipfile.is_zipfile(path):
        stop(f"{path} は開けない（壊れている、パスワード付き、または古い .ppt。.ppt は PowerPoint か LibreOffice で .pptx に保存し直す）")
    z = zipfile.ZipFile(path)
    if "ppt/presentation.xml" not in z.namelist():
        stop(f"{path} は PowerPoint のファイルでない")
    by_id = links(z, "ppt/presentation.xml")
    ids = ET.fromstring(z.read("ppt/presentation.xml")).iter(P + "sldId")
    return z, [by_id[s.get(R + "id")][1] for s in ids]


def text_of(el):
    """段落ごとの文字。箱の中の改行（a:br）も改行にする"""
    return "\n".join("".join("\n" if n.tag == A + "br" else n.text or "" for n in p.iter() if n.tag in (A + "t", A + "br")) for p in el.iter(A + "p")).strip()


def is_title(sp):
    ph = sp.find(f"{P}nvSpPr/{P}nvPr/{P}ph")
    return ph is not None and ph.get("type") in ("title", "ctrTitle")


def title_of(root):
    """題名の欄の文字。欄が無いページは、いちばん上にある文字の箱の1行目"""
    boxes = [s for s in root.iter(P + "sp") if text_of(s)]
    for s in boxes:
        if is_title(s):
            return " ".join(text_of(s).split())
    boxes.sort(key=lambda s: place(s))
    return text_of(boxes[0]).split("\n")[0].strip() if boxes else ""


def place(el):
    off = el.find(f".//{A}off")
    if off is None:
        off = el.find(f".//{P}xfrm/{A}off")
    return (int(off.get("y")), int(off.get("x"))) if off is not None else (-1, -1)


def table(rows):
    rows = [[" / ".join(str(c).split("\n")).replace("|", "\\|") for c in r] for r in rows]
    return ["| " + " | ".join(r) + " |" for r in rows[:1]] + ["|" + " --- |" * len(rows[0])] + ["| " + " | ".join(r) + " |" for r in rows[1:]] if rows else []


def chart(xml):
    root = ET.fromstring(xml)
    values = lambda el: {int(p.get("idx")): (p.findtext(C + "v") or "") for p in el.iter(C + "pt")} if el is not None else {}
    series = []
    for s in root.iter(C + "ser"):
        cat = s.find(C + "cat") if s.find(C + "cat") is not None else s.find(C + "xVal")
        val = s.find(C + "val") if s.find(C + "val") is not None else s.find(C + "yVal")
        name = s.find(C + "tx")
        series.append(("".join(values(name).values()) or (name.findtext(C + "v") if name is not None else "") or "", values(cat), values(val)))
    head = root.find(f"{C}chart/{C}title")
    out = ["グラフ：" + (" ".join(text_of(head).split()) if head is not None else "（題名なし）")]
    cats = {i: v for _, c, _ in reversed(series) for i, v in c.items()}
    keys = sorted(set(cats) | {i for _, _, v in series for i in v})
    return out + table([["項目"] + [n for n, _, _ in series]] + [[cats.get(i, str(i + 1))] + [v.get(i, "") for _, _, v in series] for i in keys])


def shapes(z, tree, rel):
    out = []
    for el in sorted(tree, key=place):
        if el.tag == P + "sp" and text_of(el) and not is_title(el):
            out.append(text_of(el))
        elif el.tag == P + "grpSp":
            out += shapes(z, el, rel)
        elif el.tag == P + "pic":
            pr = el.find(f"{P}nvPicPr/{P}cNvPr")
            out.append(f"画像：{pr.get('descr') or '（代替の文なし）'}（{pr.get('name')}）")
        elif el.tag == P + "graphicFrame":
            tbl, ref = el.find(f".//{A}tbl"), el.find(f".//{C}chart")
            if tbl is not None:
                out.append("\n".join(table([[text_of(c) for c in r.iter(A + "tc")] for r in tbl.iter(A + "tr")])))
            elif ref is not None and ref.get(R + "id") in rel:
                out.append("\n".join(chart(z.read(rel[ref.get(R + "id")][1]))))
            else:
                out.append("（文字を取り出せない部品。ページの画像で見る）")
    return out


def authors(z):
    """コメントを書いた人：Id → 名前。前の形式（commentAuthors.xml）と今の形式（authors.xml）"""
    out = {}
    for name in ("ppt/commentAuthors.xml", "ppt/authors.xml"):
        if name in z.namelist():
            out.update({a.get("id"): a.get("name") or "" for a in ET.fromstring(z.read(name)) if a.get("id")})
    return out


def comments(xml, who):
    """コメント：書いた人・日付・文。返信は矢印を付けて続ける。前の形式は p:text、今の形式は本文の段落に文がある"""
    out = []
    for c in ET.fromstring(xml).iter():
        kind = c.tag.rsplit("}", 1)[-1]
        if kind not in ("cm", "reply"):
            continue
        body = next((e for e in c if e.tag.rsplit("}", 1)[-1] in ("text", "txBody")), None)
        words = "" if body is None else (body.text or "").strip() if body.tag == P + "text" else text_of(body)
        about = "、".join(x for x in (who.get(c.get("authorId"), ""), (c.get("dt") or c.get("created") or "")[:10], "解決済み" if c.get("status") in ("resolved", "closed") else "") if x)
        out.append(("→ 返信" if kind == "reply" else "コメント") + (f"（{about}）" if about else "") + "：" + (words or "（文は無い）"))
    return out


def read(path):
    z, slides = open_deck(path)
    who = authors(z)
    for n, part in enumerate(slides, 1):
        root, rel = ET.fromstring(z.read(part)), links(z, part)
        hidden = "（非表示）" if root.get("show") == "0" else ""
        print(f"## {n}. {title_of(root) or '（題名なし）'}{hidden}\n")
        for block in shapes(z, root.find(f"{P}cSld/{P}spTree"), rel):
            print(block + "\n")
        for kind, target in rel.values():
            if kind == "notesSlide":
                notes = [text_of(s) for s in ET.fromstring(z.read(target)).iter(P + "sp") if (ph := s.find(f"{P}nvSpPr/{P}nvPr/{P}ph")) is not None and ph.get("type") == "body"]
                if any(notes):
                    print("ノート：" + "\n".join(notes) + "\n")
            elif kind == "comments":
                print("\n".join(comments(z.read(target), who)) + "\n")


def retitle(xml, old, new):
    """題名の箱の文字だけを替える。書式は、箱の最初の文字のものが残る"""
    run = r"<a:t(?: [^>]*)?>([^<]*)</a:t>"
    for box in re.findall(r"<p:sp>.*?</p:sp>|<p:sp .*?</p:sp>", xml, re.S):
        # 題名が2行以上のときは、行の切れ目が title_of では空白になるので、空白を除いて比べる
        if "".join(unescape("".join(re.findall(run, box)), {"&quot;": '"', "&apos;": "'"}).split()) == "".join(old.split()):
            first = True
            def swap(_):
                nonlocal first
                text, first = (escape(new) if first else ""), False
                return f"<a:t>{text}</a:t>"
            def para(m):
                # 新しい題名は最初の段落に入れる。文字が無くなった2行目からは、空の行を残さないように外す
                was_first, p = first, re.sub(run, swap, m[0])
                return "" if not was_first and p != m[0] else re.sub(r"<a:br\s*/>|<a:br>.*?</a:br>", "", p, flags=re.S)
            return xml.replace(box, re.sub(r"<a:p(?: [^>]*)?>.*?</a:p>", para, box, flags=re.S), 1)
    return None


def copy(path, title, new_title, out):
    if os.path.abspath(out) == os.path.abspath(path):
        stop("元と別の名前で保存する（確かめてから差し替える）")
    z, slides = open_deck(path)
    titles = [title_of(ET.fromstring(z.read(s))) for s in slides]
    hit = [i for i, t in enumerate(titles) if t == title] or [i for i, t in enumerate(titles) if title in t]
    if len(hit) != 1:
        stop(f"「{title}」のページが{'無い' if not hit else ' %d 枚ある' % len(hit)}。今の題名：" + " ／ ".join(titles))
    names, types = set(z.namelist()), z.read("[Content_Types].xml").decode("utf-8")
    new = {}

    def clone(part):
        """部品と、その部品だけが使うグラフ・図・埋め込みの表を写す。レイアウトと画像は同じ物を指したままにする"""
        nonlocal types
        base, ext = re.fullmatch(r"(.*?)\d*(\.\w+)", part).groups()
        n = 1
        while f"{base}{n}{ext}" in names:
            n += 1
        dest = f"{base}{n}{ext}"
        names.add(dest)
        new[dest] = z.read(part)
        found = re.search(r'<Override\b[^>]*PartName="/%s"[^>]*>' % re.escape(part), types)
        if found:
            types = types.replace(found[0], found[0] + found[0].replace("/" + part, "/" + dest))
        if rels_of(part) in z.namelist():
            text = z.read(rels_of(part)).decode("utf-8")
            for rid, (kind, target) in links(z, part).items():
                tag = next(t for t in re.findall(r"<Relationship\b[^>]*>", text) if re.search(r'\sId="%s"' % re.escape(rid), t))
                if kind in ("notesSlide", "comments"):
                    text = text.replace(tag, "")
                elif re.match(r"ppt/(charts|embeddings|diagrams)/", target):
                    text = text.replace(tag, re.sub(r'Target="[^"]*"', f'Target="/{clone(target)}"', tag))
            new[rels_of(dest)] = text.encode("utf-8")
        return dest

    dest = clone(slides[hit[0]])
    # 今の形式のコメントは、ページの側にも参照がある。残すと指す先の無い参照になる
    page = re.sub(r"<p:ext\b[^>]*(?<!/)>(?:(?!</p:ext>).)*?<\w+:commentRel\b.*?</p:ext>", "", new[dest].decode("utf-8"), flags=re.S)
    new[dest] = re.sub(r"<p:extLst>\s*</p:extLst>|<p:extLst\s*/>", "", page).encode("utf-8")
    changed = retitle(new[dest].decode("utf-8"), titles[hit[0]], new_title)
    if changed:
        new[dest] = changed.encode("utf-8")
    pres, prel = z.read("ppt/presentation.xml").decode("utf-8"), z.read("ppt/_rels/presentation.xml.rels").decode("utf-8")
    rid = "rId%d" % (max([int(x) for x in re.findall(r'Id="rId(\d+)"', prel)] or [0]) + 1)
    prel = prel.replace("</Relationships>", f'<Relationship Id="{rid}" Type="{R[1:-1]}/slide" Target="/{dest}"/></Relationships>')
    tag = re.findall(r"<p:sldId\b[^>]*?/>|<p:sldId\b.*?</p:sldId>", pres, re.S)[hit[0]]
    old = re.search(r'\sid="(\d+)"', tag)[1]
    sid = str(max(int(x) for x in re.findall(r'<p:sldId\b[^>]*?\sid="(\d+)"', pres)) + 1)
    pres = pres.replace(tag, f'{tag}<p:sldId id="{sid}" r:id="{rid}"/>')
    # セクションのある資料では、元のページと同じセクションに入れる
    pres = re.sub(r'(<(\w+):sldId id="%s"\s*/>)' % old, lambda m: f'{m[1]}<{m[2]}:sldId id="{sid}"/>', pres)
    new.update({"[Content_Types].xml": types.encode("utf-8"), "ppt/presentation.xml": pres.encode("utf-8"), "ppt/_rels/presentation.xml.rels": prel.encode("utf-8")})
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as w:
        for i in z.infolist():
            w.writestr(i.filename, new.pop(i.filename, None) or z.read(i.filename))
        for name, data in new.items():
            w.writestr(name, data)
    print(f"{hit[0] + 2} 枚目に「{titles[hit[0]]}」の複製を入れて {out} に保存した。" + (f"題名は「{new_title}」。" if changed else "題名は替えられなかった（題名が1つの箱にまとまっていない）。2枚とも同じ題名なので、先に変える。"))


if __name__ == "__main__":
    for s in (sys.stdout, sys.stderr):
        s.reconfigure(encoding="utf-8")
    a = sys.argv[1:]
    if a[:1] == ["read"] and len(a) == 2:
        read(a[1])
    elif a[:1] == ["copy"] and len(a) == 5:
        copy(*a[1:])
    else:
        stop(__doc__)
