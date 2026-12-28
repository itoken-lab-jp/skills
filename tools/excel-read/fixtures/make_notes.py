# コメントと図形の試験用のダミー（notes.xlsx）を作る。開発の時だけ使う（openpyxl が要る）。
#   python3 make_notes.py
# メモは openpyxl で書き、スレッドのコメントと図形は Excel が書く形（MS-XLSX の threadedComments、DrawingML）を真似て足す。
import os, tempfile, zipfile
import openpyxl
from openpyxl.comments import Comment

here = os.path.dirname(os.path.abspath(__file__))
wb = openpyxl.Workbook()
ws = wb.active
ws.title = "見積"
for r in [["品目", "金額"], ["設計", 300], ["開発", 800], ["試験", 200]]:
    ws.append(r)
ws["B3"].comment = Comment("佐藤:\n前年は 700。A&B 社の値上げ分", "佐藤")
ws["B4"].comment = Comment("[スレッド化されたコメント] この版の Excel では読めません", "tc={11111111-1111-1111-1111-111111111111}")
wb.create_sheet("メモなし")["A1"] = "何もないシート"
# 図形の使われ方：選択肢の丸囲み、チェックボックス、セルを指す吹き出し、貼った画像、グラフ、リンク
ws = wb.create_sheet("申請")
for r in [["支払方法", "現金", "振込"], ["同意", None, None], ["見積書", "こちら", "内訳"], ["金額", 1000, None]]:
    ws.append(r)
ws["B3"].hyperlink = "https://example.com/q?id=1&v=2"
ws["C3"].hyperlink = openpyxl.worksheet.hyperlink.Hyperlink(ref="C3", location="'見積'!A1")
ws.column_dimensions["B"].width = 20
ws.row_dimensions[2].height = 30
# セルには何も無く、図形だけで描いた流れ図
wb.create_sheet("流れ")
# セルに合わせて描いた丸と矢印。Excel の記録では、端が隣のセルにわずかに掛かる（Excel が書いた値を写した）
ws = wb.create_sheet("丸")
ws.append(["支払方法", "現金", "振込"])
ws["C5"] = "可"
# 隠していないが、つぶしてほとんど見えない列と行
ws = wb.create_sheet("つぶし")
for r in [["品目", "社内メモ", "金額"], ["設計", "値引き前", 300], ["開発", None, 800]]:
    ws.append(r)
ws.column_dimensions["B"].width = 0.3
ws.row_dimensions[3].height = 1

P = "http://schemas.openxmlformats.org/package/2006/relationships"
O = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
M = "http://schemas.microsoft.com/office/2017/10/relationships"
XDR = 'xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"'

def pos(tag, c, co, r, ro):
    return f"<xdr:{tag}><xdr:col>{c}</xdr:col><xdr:colOff>{co}</xdr:colOff><xdr:row>{r}</xdr:row><xdr:rowOff>{ro}</xdr:rowOff></xdr:{tag}>"

def sp(name, paras, extra=""):
    body = "".join("<a:p>" + "".join("<a:br/>" if t is None else f"<a:r><a:rPr/><a:t>{t}</a:t></a:r>" for t in p) + "</a:p>" for p in paras)
    return f'<xdr:sp macro="" textlink=""><xdr:nvSpPr><xdr:cNvPr id="2" name="{name}"{extra}/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr/><xdr:txBody><a:bodyPr/><a:lstStyle/>{body}</xdr:txBody></xdr:sp>'

two = lambda a, b, x: f"<xdr:twoCellAnchor>{a}{b}{x}<xdr:clientData/></xdr:twoCellAnchor>"
drawing = f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><xdr:wsDr {XDR}>' + "".join([
    # 吹き出し：終わりが D 列の左端ちょうどなので、掛かるのは C 列まで。段落と改行
    two(pos("from", 2, 100, 1, 0), pos("to", 3, 0, 3, 100000), sp("吹き出し 1", [["金額は", "税抜き"], ["R&amp;D 分は", None, "別紙"]])),
    # 文字の無い四角も、掛かっている所を出す
    two(pos("from", 0, 0, 6, 0), pos("to", 1, 100000, 7, 100000), sp("四角 2", [[]])),
    # グループの中の2つ。位置はグループのもの
    two(pos("from", 4, 0, 5, 0), pos("to", 6, 10, 8, 10), "<xdr:grpSp><xdr:nvGrpSpPr><xdr:cNvPr id=\"9\" name=\"グループ\"/></xdr:nvGrpSpPr>" + sp("箱 A", [["承認前"]]) + sp("箱 B", [["部長確認"]], ' hidden="1"') + "</xdr:grpSp>"),
    # 新旧2通りの書き方が並ぶ図形は1つにする。右下の決まらない置き方
    "<mc:AlternateContent><mc:Choice Requires=\"a14\"><xdr:oneCellAnchor>" + pos("from", 7, 0, 9, 0) + '<xdr:ext cx="1" cy="1"/>' + sp("ボタン 5", [["集計する"]]) + "<xdr:clientData/></xdr:oneCellAnchor></mc:Choice><mc:Fallback>" + sp("ボタン 5", [["集計する"]]) + "</mc:Fallback></mc:AlternateContent>",
]) + "</xdr:wsDr>"

def shape(i, name, geom, w, h, text="", av="", extra="", nv=""):
    body = f"<xdr:txBody><a:bodyPr/><a:p><a:r><a:t>{text}</a:t></a:r></a:p></xdr:txBody>" if text else ""
    return (f'<xdr:sp><xdr:nvSpPr><xdr:cNvPr id="{i}" name="{name}"{nv}/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr><a:xfrm{extra}><a:off x="0" y="0"/><a:ext cx="{w}" cy="{h}"/></a:xfrm>'
            f'<a:prstGeom prst="{geom}"><a:avLst>{av}</a:avLst></a:prstGeom></xdr:spPr>{body}</xdr:sp>')

def line(i, ends="", flip="", heads='<a:tailEnd type="triangle"/>'):
    return (f'<xdr:cxnSp><xdr:nvCxnSpPr><xdr:cNvPr id="{i}" name="線 {i}"/><xdr:cNvCxnSpPr>{ends}</xdr:cNvCxnSpPr></xdr:nvCxnSpPr>'
            f'<xdr:spPr><a:xfrm{flip}><a:off x="0" y="0"/><a:ext cx="1" cy="1"/></a:xfrm><a:prstGeom prst="straightConnector1"><a:avLst/></a:prstGeom><a:ln>{heads}</a:ln></xdr:spPr></xdr:cxnSp>')

px = 9525
gd = lambda a, b: f'<a:gd name="adj1" fmla="val {a}"/><a:gd name="adj2" fmla="val {b}"/>'
wsdr = lambda x: f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><xdr:wsDr {XDR} xmlns:r="{O}">{x}</xdr:wsDr>'
form = wsdr("".join([
    two(pos("from", 2, 0, 0, 0), pos("to", 2, 40 * px, 0, 20 * px), shape(2, "楕円 1", "ellipse", 40 * px, 20 * px)),
    # D6 から F9 の手前までの箱。先は中心から左へ幅の1.5倍・上へ高さの1.1倍の所で、B4 に入る（1列 64px、B は 145px、1行 20px）
    two(pos("from", 3, 0, 5, 0), pos("to", 5, 0, 8, 0), shape(3, "吹き出し 2", "wedgeRectCallout", 128 * px, 60 * px, "税抜き", gd(-150000, -110000))),
    # チェックボックスは、隠した図形として入り、状態は ctrlProps にある
    "<mc:AlternateContent><mc:Choice Requires=\"a14\">" + two(pos("from", 1, 0, 1, 0), pos("to", 1, 90 * px, 1, 20 * px), shape(1025, "Check Box 1", "rect", 0, 0, "同意する", nv=' hidden="1"')) + "</mc:Choice><mc:Fallback/></mc:AlternateContent>",
    two(pos("from", 0, 0, 9, 0), pos("to", 2, 0, 14, 0), '<xdr:pic><xdr:nvPicPr><xdr:cNvPr id="5" name="図 4" descr="画面の写し"/><xdr:cNvPicPr/></xdr:nvPicPr><xdr:blipFill><a:blip r:embed="rId1"/></xdr:blipFill><xdr:spPr/></xdr:pic>'),
    two(pos("from", 3, 0, 9, 0), pos("to", 6, 0, 14, 0), '<xdr:graphicFrame><xdr:nvGraphicFramePr><xdr:cNvPr id="6" name="グラフ 5"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><a:graphic/></xdr:graphicFrame>'),
]))
marks = wsdr("".join([
    two(pos("from", 1, 668020, 0, 0), pos("to", 2, 665480, 1, 0), shape(2, "丸 1", "ellipse", 670560, 238125)),
    two(pos("from", 1, 617220, 3, 190500), pos("to", 3, 43180, 5, 38100), shape(3, "丸 2", "ellipse", 772160, 323850)),
    two(pos("from", 2, 665480, 2, 114300), pos("to", 4, 660400, 2, 114300),
        line(4).replace('<a:ext cx="1" cy="1"/>', '<a:ext cx="1341120" cy="0"/>')),
]))
link = lambda a, b: f'<a:stCxn id="{a}" idx="2"/><a:endCxn id="{b}" idx="0"/>'
flow = wsdr("".join([
    two(pos("from", 1, 0, 1, 0), pos("to", 3, 0, 3, 0), shape(2, "箱 1", "rect", 1, 1, "受付")),
    two(pos("from", 1, 0, 5, 0), pos("to", 3, 0, 7, 0), shape(3, "判断 2", "flowChartDecision", 1, 1, "審査")),
    two(pos("from", 2, 0, 3, 0), pos("to", 2, 0, 5, 0), line(4, link(2, 3))),
    # 矢じりが始めの側にある線は、向きが逆
    two(pos("from", 3, 0, 1, 5), pos("to", 4, 5, 6, 0), line(5, link(2, 3), heads='<a:headEnd type="triangle"/><a:tailEnd type="none"/>')),
    # 図形につながっていない線。左右が反転しているので、右上から左下へ引いてある
    two(pos("from", 1, 5, 9, 5), pos("to", 5, 20 * px, 11, 10 * px), line(6, flip=' flipH="1"')),
]))
control = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><formControlPr xmlns="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" objectType="CheckBox" checked="Checked" lockText="1"/>'
rel = lambda *r: '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="' + P + '">' + "".join(f'<Relationship Id="{i}" Type="{O}/{t}" Target="{x}"/>' for i, t, x in r) + "</Relationships>"
T = "http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments"
threads = (f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><ThreadedComments xmlns="{T}">'
           '<threadedComment ref="B4" dT="2026-12-01T01:00:00.00" personId="{P1}" id="{11111111-1111-1111-1111-111111111111}" done="1"><text>工数は足りる？</text></threadedComment>'
           '<threadedComment ref="B4" dT="2026-12-01T02:00:00.00" personId="{P2}" id="{22222222-2222-2222-2222-222222222222}" parentId="{11111111-1111-1111-1111-111111111111}"><text>あと 50 要ります</text></threadedComment>'
           '</ThreadedComments>')
people = f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><personList xmlns="{T}"><person displayName="田中 一郎" id="{{P1}}" userId="a" providerId="None"/><person displayName="伊藤 花" id="{{P2}}" userId="b" providerId="None"/></personList>'

def once(text, a, b):
    assert text.count(a) == 1, (a, text.count(a))
    return text.replace(a, b)

with tempfile.TemporaryDirectory() as tmp:
    src = os.path.join(tmp, "notes.xlsx")
    wb.save(src)
    zin = zipfile.ZipFile(src)
    with zipfile.ZipFile(os.path.join(here, "notes.xlsx"), "w", zipfile.ZIP_DEFLATED) as zout:
        for item in zin.infolist():
            data = zin.read(item.filename)
            if item.filename == "xl/worksheets/_rels/sheet1.xml.rels":
                data = once(data.decode(), "</Relationships>", f'<Relationship Id="rIdD" Type="{O}/drawing" Target="../drawings/drawing1.xml"/><Relationship Id="rIdT" Type="{M}/threadedComment" Target="../threadedComments/threadedComment1.xml"/></Relationships>').encode()
            if item.filename == "xl/worksheets/sheet1.xml":
                t = data.decode()
                t = once(t, "<legacyDrawing ", f'<drawing xmlns:r="{O}" r:id="rIdD"/><legacyDrawing ')
                data = t.encode()
            if item.filename == "xl/worksheets/_rels/sheet3.xml.rels":
                data = once(data.decode(), "</Relationships>", f'<Relationship Id="rIdD" Type="{O}/drawing" Target="../drawings/drawing2.xml"/><Relationship Id="rIdC" Type="{O}/ctrlProp" Target="../ctrlProps/ctrlProp1.xml"/></Relationships>').encode()
            if item.filename == "xl/worksheets/sheet3.xml":
                data = once(data.decode(), "</worksheet>", f'<drawing xmlns:r="{O}" r:id="rIdD"/><controls><control xmlns:r="{O}" shapeId="1025" r:id="rIdC" name="Check Box 1"/></controls></worksheet>').encode()
            if item.filename == "xl/worksheets/sheet5.xml":
                data = once(data.decode(), "</worksheet>", f'<drawing xmlns:r="{O}" r:id="rId1"/></worksheet>').encode()
            if item.filename == "xl/worksheets/sheet4.xml":
                data = once(data.decode(), "</worksheet>", f'<drawing xmlns:r="{O}" r:id="rId1"/></worksheet>').encode()
            if item.filename == "xl/_rels/workbook.xml.rels":
                data = once(data.decode(), "</Relationships>", f'<Relationship Id="rIdP" Type="{M}/person" Target="persons/person.xml"/></Relationships>').encode()
            if item.filename == "[Content_Types].xml":
                data = once(data.decode(), "</Types>", '<Override PartName="/xl/drawings/drawing1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawing+xml"/><Override PartName="/xl/drawings/drawing2.xml" ContentType="application/vnd.openxmlformats-officedocument.drawing+xml"/><Override PartName="/xl/drawings/drawing3.xml" ContentType="application/vnd.openxmlformats-officedocument.drawing+xml"/><Override PartName="/xl/drawings/drawing4.xml" ContentType="application/vnd.openxmlformats-officedocument.drawing+xml"/><Override PartName="/xl/ctrlProps/ctrlProp1.xml" ContentType="application/vnd.ms-excel.controlproperties+xml"/><Override PartName="/xl/threadedComments/threadedComment1.xml" ContentType="application/vnd.ms-excel.threadedcomments+xml"/><Override PartName="/xl/persons/person.xml" ContentType="application/vnd.ms-excel.person+xml"/></Types>').encode()
            zout.writestr(item, data)
        zout.writestr("xl/drawings/drawing1.xml", drawing)
        zout.writestr("xl/threadedComments/threadedComment1.xml", threads)
        zout.writestr("xl/persons/person.xml", people)
        zout.writestr("xl/drawings/drawing2.xml", form)
        zout.writestr("xl/drawings/_rels/drawing2.xml.rels", rel(("rId1", "image", "../media/image1.png")))
        zout.writestr("xl/drawings/drawing3.xml", flow)
        zout.writestr("xl/worksheets/_rels/sheet4.xml.rels", rel(("rId1", "drawing", "../drawings/drawing3.xml")))
        zout.writestr("xl/drawings/drawing4.xml", marks)
        zout.writestr("xl/worksheets/_rels/sheet5.xml.rels", rel(("rId1", "drawing", "../drawings/drawing4.xml")))
        zout.writestr("xl/ctrlProps/ctrlProp1.xml", control)
print("notes.xlsx を作った")
