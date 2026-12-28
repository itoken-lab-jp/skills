# 色の試験用のダミー（colors.xlsx）を作る。開発の時だけ使う（openpyxl が要る）。
#   python3 make_colors.py
# openpyxl が書けない形（共有の文字列の一部の色、行の全体の色、Excel 2010 からの条件付き書式）は、XML を書き換えて入れる。
import os, re, tempfile, zipfile
import openpyxl
from openpyxl.formatting.rule import CellIsRule, ColorScaleRule, DataBarRule, FormulaRule
from openpyxl.styles import Color, Font, PatternFill

here = os.path.dirname(os.path.abspath(__file__))
solid = lambda c: PatternFill("solid", fgColor=c)
wb = openpyxl.Workbook()

# 点検表：見出しは青の塗りに白い文字、塗りの種類ごとに1セル、結合、値の無い入力欄
ws = wb.active
ws.title = "点検表"
for r, row in enumerate([["品目", "数量", "金額", "備考"], ["りんご", 3, 120, "済み"], ["みかん", 5, 80, "至急 確認"], ["ぶどう", 1, 450, "中止"],
                         ["もも", 2, 300, "共同"], ["なし", 4, 90, None], ["かき", 6, 70, "全部赤"], ["くり", 8, 60, "塗りの形"]], start=1):
    for c, v in enumerate(row, start=1):
        ws.cell(r, c, v)
for c in range(1, 5):
    ws.cell(1, c).font = Font(color="FFFFFFFF", bold=True)
    ws.cell(1, c).fill = solid(Color(theme=4))
ws["C2"].font = Font(color="FFFF0000")
ws["C3"].font = Font(color=Color(indexed=10))
ws["B3"].fill = solid(Color(theme=5, tint=0.79998168889431442))
for c in range(1, 5):
    ws.cell(4, c).font = Font(color="FFFF0000", strike=True)
ws.merge_cells("D5:D6")
ws["D5"].fill = ws["D6"].fill = solid("FFFFFF00")
ws["B8"].fill = PatternFill("lightUp", fgColor="FFFF0000")
ws["C8"].fill = solid("FFFFFFFF")
ws["C8"].font = Font(color="FF000000")
ws["F2"].fill = solid("FFFFFF00")  # 値の無い入力欄（値のある範囲の外）

# 縞：1行おきの塗りと、列の全部の行に付いた文字の色。どちらも印ではない
st = wb.create_sheet("縞")
st.append(["番号", "名前"])
for i in range(1, 9):
    st.append([i, f"人{i}"])
    st.cell(i + 1, 1).font = Font(color="FF0070C0")
    if i % 2 == 0:
        st.cell(i + 1, 1).fill = st.cell(i + 1, 2).fill = solid("FFDDEBF7")

# 条件：条件付き書式だけ
cf = wb.create_sheet("条件")
cf.append(["支店", "達成率", "件数", "状態"])
for row in [["東京", 0.8, 5, "遅延"], ["大阪", 1.1, 9, "完了"], ["福岡", 0.95, 2, "完了"]]:
    cf.append(row)
cf.conditional_formatting.add("B2:B4", CellIsRule(operator="lessThan", formula=["1"], font=Font(color="FF9C0006"), fill=PatternFill(bgColor="FFFFC7CE")))
cf.conditional_formatting.add("A2:D4", FormulaRule(formula=['$D2="遅延"'], fill=PatternFill(bgColor="FFFFFF00")))
cf.conditional_formatting.add("C2:C4", ColorScaleRule(start_type="min", start_color="FFF8696B", end_type="max", end_color="FF63BE7B"))
cf.conditional_formatting.add("C2:C4", DataBarRule(start_type="min", end_type="max", color="FF638EC6"))

# 行と列：行の全体と列の全体に付いた色。書いてあるセルは自分の書式が勝つ
rc = wb.create_sheet("行と列")
for r, row in enumerate([["a", "b", "c"], ["d", None, "f"], ["g", "h", None]], start=1):
    for c, v in enumerate(row, start=1):
        if v is not None:
            rc.cell(r, c, v)
rc["A2"].fill = solid("FFFFFF00")

with tempfile.TemporaryDirectory() as tmp:
    src = os.path.join(tmp, "colors.xlsx")
    wb.save(src)
    zin = zipfile.ZipFile(src)
    assert "xl/sharedStrings.xml" not in zin.namelist(), "openpyxl が共有の文字列を書いた。下の足し方を直す"
    # 行と列の全体の色に使う書式の番号：黄の塗りだけのもの
    yellow = re.search(r'<c r="A2" s="(\d+)"', zin.read("xl/worksheets/sheet4.xml").decode()).group(1)
    red = '<rPr><sz val="11"/><color rgb="FFFF0000"/><rFont val="Calibri"/></rPr>'
    def once(text, a, b):
        assert text.count(a) == 1, (a, text.count(a))
        return text.replace(a, b)
    with zipfile.ZipFile(os.path.join(here, "colors.xlsx"), "w", zipfile.ZIP_DEFLATED) as zout:
        for item in zin.infolist():
            data = zin.read(item.filename)
            if item.filename == "xl/worksheets/sheet1.xml":
                t = data.decode()
                # D3 は共有の文字列の2つ目（番号 1）、D7 はセルの中の文字
                t, n3 = re.subn(r'(<c r="D3"[^>]*?) t="inlineStr"><is>.*?</is></c>', r'\1 t="s"><v>1</v></c>', t)
                t, n7 = re.subn(r'(<c r="D7"[^>]*>)<is>.*?</is>', rf"\1<is><r>{red}<t>全部</t></r><r>{red}<t>赤</t></r></is>", t)
                assert (n3, n7) == (1, 1), (n3, n7)
                data = t.encode()
            if item.filename == "[Content_Types].xml":
                data = once(data.decode(), "</Types>", '<Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/></Types>').encode()
            if item.filename == "xl/_rels/workbook.xml.rels":
                data = once(data.decode(), "</Relationships>", '<Relationship Id="rIdShared" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/></Relationships>').encode()
            if item.filename == "xl/worksheets/sheet3.xml":
                t = data.decode()
                ext = ('<extLst><ext xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" uri="{78C0D931-6437-407d-A8EE-F0AAD7539E65}">'
                       '<x14:conditionalFormattings>'
                       '<x14:conditionalFormatting xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main"><x14:cfRule type="dataBar" id="{A}"><x14:dataBar><x14:cfvo type="autoMin"/><x14:cfvo type="autoMax"/></x14:dataBar></x14:cfRule><xm:sqref>C2:C4</xm:sqref></x14:conditionalFormatting>'
                       '<x14:conditionalFormatting xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main"><x14:cfRule type="expression" priority="9" id="{B}"><xm:f>A2=点検表!$A$2</xm:f><x14:dxf><font><color rgb="FF00B050"/></font></x14:dxf></x14:cfRule><xm:sqref>A2:A4</xm:sqref></x14:conditionalFormatting>'
                       '</x14:conditionalFormattings></ext></extLst>')
                data = once(t, "</worksheet>", ext + "</worksheet>").encode()
            if item.filename == "xl/worksheets/sheet4.xml":
                t = data.decode()
                t = re.sub(r'<row r="3"[^>]*>', f'<row r="3" s="{yellow}" customFormat="1">', t)
                t = once(t, "<sheetData>", f'<cols><col min="3" max="3" width="9" style="{yellow}"/></cols><sheetData>')
                data = t.encode()
            zout.writestr(item, data)
        # 書式なし（セルの書式のまま）の区切り、&amp;、ふりがなも入れる
        zout.writestr("xl/sharedStrings.xml", '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="1" uniqueCount="2">'
                      f'<si><t>使わない</t></si><si><r>{red}<t>至急</t></r><r><rPr><strike/></rPr><t>A&amp;B</t></r><r><t xml:space="preserve"> 確認</t></r><rPh sb="0" eb="2"><t>シキュウ</t></rPh></si></sst>')
print("colors.xlsx を作った")
