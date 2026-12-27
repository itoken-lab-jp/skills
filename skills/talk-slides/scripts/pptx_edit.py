"""既存の .pptx の文字・表・大きさ・位置を、PowerPoint で開いたままでも閉じていても直す（Windows の COM）。

  show    deck.pptx [ページの題名 …]       図形の名前・位置・今の文字を出す
  preview deck.pptx 直し.json 画像.png     写しに直しを入れ、折り返しとはみ出しを測り、直したページを画像にする
  apply   deck.pptx [--save]               preview で確かめた直しを反映する

直し.json は配列。{"page": 題名, "shape": 図形の名前, "text": 新しい文字}。
表のセルは "cell": [行, 列]（1から）。任意で "size"・"left"・"top"・"width"・"height"（pt）。箱の中の改行は \\n。
{"page": 題名, "delete": true} はページの削除。

- preview は写しだけを直すので、自動保存がオンでも、見直す前の直しは元の資料に入らない。
- apply は、開いている資料ならその画面で直す。保存はせず、--save を付けたときだけ保存する（自動保存がオンなら、すぐ保存される）。
- preview のあとに人が同じ所を直していたら、何も変えずに止まる。
- PowerPoint は、この道具が起動し、ほかの資料が開かれていないときだけ終了する。

終了コード：0 できた／1 何も変えずに止まった／3 この環境では使えない／4 PowerPoint が応答しないか、隔離された環境（サンドボックス）で動いていて届かない／5 開いている資料に一部だけ入った
"""
import hashlib, json, os, re, shutil, subprocess, sys, tempfile, threading

WAIT = float(os.environ.get("PPTX_EDIT_WAIT", 40))  # PowerPoint の起動を待つ秒数
GEOMETRY = ("left", "top", "width", "height")


def stop(msg, code=1):
    print(msg, file=sys.stderr)
    raise SystemExit(code)


def unreachable():
    stop("この命令は権限の低い隔離環境（サンドボックス）で動いていて、PowerPoint に届かない。サンドボックスの外で、同じ命令を走らせ直す。", 4)


def low_integrity():
    """Antigravity などは、命令を整合性レベル Low で動かすことがある。そこからは PowerPoint に届かない"""
    try:
        import win32api, win32con, win32security as sec
    except ImportError:
        return False
    sid = sec.GetTokenInformation(sec.OpenProcessToken(win32api.GetCurrentProcess(), win32con.TOKEN_QUERY), sec.TokenIntegrityLevel)[0]
    return sid.GetSubAuthority(sid.GetSubAuthorityCount() - 1) < 0x2000


def give_up():
    print(f"PowerPoint が {WAIT:g} 秒待っても起動しない。何も変えていない。終了しきれずに残った POWERPNT.EXE があると起きる。人に PowerPoint でその資料を開いてもらえば、開いたまま直せる。", file=sys.stderr, flush=True)
    os._exit(4)  # COM の呼び出しは途中で止められないので、処理ごと終える


def processes():
    try:
        out = subprocess.run(["tasklist", "/FO", "CSV", "/NH", "/FI", "IMAGENAME eq POWERPNT.EXE"], capture_output=True, text=True, errors="ignore", timeout=10).stdout
    except subprocess.TimeoutExpired:
        unreachable()
    return set(re.findall(r'"POWERPNT\.EXE","(\d+)"', out, re.I))


def connect():
    """(PowerPoint, この道具が起動したか)"""
    try:
        import win32com.client as com
    except ImportError:
        stop("この環境では使えない（Windows の PowerPoint と pywin32 が要る）。スクリプトで書き換える手順に進む。", 3)
    if low_integrity():
        unreachable()
    try:
        return com.GetActiveObject("PowerPoint.Application"), False
    except Exception:
        pass
    before = processes()
    timer = threading.Timer(WAIT, give_up)
    timer.daemon = True
    timer.start()
    try:
        app = com.DispatchEx("PowerPoint.Application")
        return app, bool(processes() - before)  # 増えていなければ、人が起動している途中の PowerPoint につながった
    except Exception as e:
        stop(f"この環境では使えない（PowerPoint を起動できない：{e}）。スクリプトで書き換える手順に進む。", 3)
    finally:
        timer.cancel()


def quit_if_ours(app, ours):
    """人の資料を閉じない。起動したのが自分で、画面にも出ておらず、開いている資料が無いときだけ終了する"""
    try:
        if ours and app.Presentations.Count == 0 and not app.Visible:
            app.Quit()
    except Exception:
        pass  # 終了できなくても直しは済んでいる


def locked(path):
    try:
        with open(path, "r+b"):
            return False
    except PermissionError:
        return True


def find_open(app, path):
    """path を開いている資料。OneDrive のファイルは FullName が https:// になるので、名前と書き込みの可否で見分ける"""
    same, cloud = [], []
    for p in app.Presentations:
        full = p.FullName
        if full.lower().startswith("http"):
            if p.Name.lower() == os.path.basename(path).lower():
                cloud.append(p)
        elif os.path.normcase(os.path.abspath(full)) == os.path.normcase(path):
            same.append(p)
    if same:
        return same[0]
    if not locked(path):
        if cloud:
            stop("同じ名前の資料が OneDrive から開かれていて、このファイルと同じ物か決められない。何も変えていない。その資料を閉じてもらってからやり直す。")
        return None
    if len(cloud) == 1:
        return cloud[0]
    stop("ファイルは開かれているが、どの PowerPoint の資料か決められない（読み取り専用の属性、別の人やアプリが開いている、同じ名前の資料が2つある、など）。閉じてもらってからやり直す。")


def title(slide):
    return slide.Shapes.Title.TextFrame.TextRange.Text if slide.Shapes.HasTitle else ""


def target(pres, op):
    pages = [s for s in pres.Slides if title(s) == op["page"]]
    if len(pages) != 1:
        stop(f"題名「{op['page']}」のページが {len(pages)} 枚ある。何も変えていない。")
    if op.get("delete"):
        return pages[0], None, None
    shapes = [h for h in pages[0].Shapes if h.Name == op["shape"]]
    if len(shapes) != 1:
        stop(f"「{op['page']}」に図形「{op['shape']}」が {len(shapes)} 個ある。何も変えていない。")
    box = shapes[0].Table.Cell(*op["cell"]).Shape if "cell" in op else shapes[0]
    return pages[0], shapes[0], box


def state(shape, box):
    """preview と apply の間に人が直していないかを比べるための、今の値"""
    now = {k: round(getattr(shape, k.capitalize()), 1) for k in GEOMETRY}
    if box.HasTextFrame:
        now["text"] = box.TextFrame.TextRange.Text
        now["size"] = box.TextFrame.TextRange.Font.Size
    return now


def cells(shape):
    return [[c.Shape.TextFrame.TextRange.Text for c in r.Cells] for r in shape.Table.Rows]


def page_state(slide):
    return [[h.Name, cells(h) if h.HasTable else h.TextFrame.TextRange.Text if h.HasTextFrame else ""] for h in slide.Shapes]


def change(pres, ops, expected=None):
    """全部の照合が済んでから書く。戻り値は (直したページ, 直す前の値, 直した図形)"""
    gone = {op["page"] for op in ops if op.get("delete")}
    if any(op["page"] in gone and not op.get("delete") for op in ops):
        stop("同じページの削除と修正が両方ある。何も変えていない。")
    found = [target(pres, op) for op in ops]
    before = [page_state(s) if h is None else state(h, b) for s, h, b in found]
    if expected is not None:
        for op, now, old in zip(ops, before, expected):
            if now != old:
                stop(f"「{op['page']}」の {op.get('shape', 'ページ')} が preview のあとに変わっている（今は {now}）。何も変えていない。preview からやり直す。")
    pages = []
    for op, (slide, shape, box) in zip(ops, found):
        if shape is None:
            slide.Delete()
            continue
        if "text" in op:
            box.TextFrame.TextRange.Text = op["text"].replace("\n", "\v")
        if "size" in op:
            box.TextFrame.TextRange.Font.Size = op["size"]
        for k in GEOMETRY:
            if k in op:
                setattr(shape, k.capitalize(), op[k])
        if slide.SlideID not in [s.SlideID for s in pages]:
            pages.append(slide)
    return pages, before, found


def report(ops, found):
    for op, (slide, _, box) in zip(ops, found):  # 題名を直すとページを題名で探せないので、直すときに見つけた物を使う
        if op.get("delete"):
            print(f"「{op['page']}」を削除")
            continue
        if not box.HasTextFrame:
            continue
        frame = box.TextFrame
        lines = [x.Text.strip() for x in frame.TextRange.Lines()]
        notes = []
        if "cell" not in op and frame.TextRange.BoundHeight > box.Height - frame.MarginTop - frame.MarginBottom + 1:
            notes.append("★文字が箱からはみ出す")
        if any(x[:1] in tuple("、。，．）」』") for x in lines) or (len(lines) > 1 and len(lines[-1]) <= 2):
            notes.append("★行の頭か最後の行が不自然")
        if len(lines) > 1:
            notes.append("▲／ で語が切れていないか読む")
        print(f"[{slide.SlideIndex}] {op['page']}・{op['shape']}：{' ／ '.join(lines)}  {' '.join(notes)}")


def picture(pres, pages, out):
    width, height = 960, round(960 * pres.PageSetup.SlideHeight / pres.PageSetup.SlideWidth)
    files = []
    base = os.path.splitext(os.path.abspath(out))[0]
    for s in pages:
        files.append(f"{base}-{s.SlideIndex}.png")
        s.Export(files[-1], "PNG", width, height)
    try:
        from PIL import Image
    except ImportError:
        print("画像：", *files)
        return
    cols = 1 if len(files) == 1 else 2
    sheet = Image.new("RGB", (width * cols, (height + 8) * -(-len(files) // cols)), "#888888")
    for i, f in enumerate(files):
        with Image.open(f) as im:
            sheet.paste(im.convert("RGB"), (i % cols * width, i // cols * (height + 8)))
        os.remove(f)
    sheet.save(out)
    print(f"画像：{os.path.abspath(out)}（ページ {', '.join(str(s.SlideIndex) for s in pages)}）")


def main(argv):
    if len(argv) < 2 or argv[0] not in ("show", "preview", "apply") or (argv[0] == "preview" and len(argv) != 4):
        stop(__doc__)
    cmd, path = argv[0], os.path.abspath(argv[1])
    if not os.path.isfile(path):
        stop(f"ファイルが無い：{path}")
    work = os.path.join(tempfile.gettempdir(), "pptx-edit", hashlib.sha256(os.path.normcase(path).encode()).hexdigest()[:16])
    copy, plan = os.path.join(work, "preview.pptx"), os.path.join(work, "plan.json")
    if cmd == "preview" and os.path.exists(plan):
        os.remove(plan)  # 途中で止まったとき、前の直しを apply させない
    app, ours = connect()
    opened = None
    try:
        live = find_open(app, path)
        if cmd == "show":
            pres = live
            if not live:
                pres = opened = app.Presentations.Open(path, True, False, False)
            print("人が PowerPoint で開いている資料" if live else "閉じている資料")
            for s in pres.Slides:
                if argv[2:] and title(s) not in argv[2:]:
                    continue
                print(f"\n[{s.SlideIndex}] {title(s)}")
                for h in s.Shapes:
                    where = f"  {h.Name} ({h.Left:.0f},{h.Top:.0f} {h.Width:.0f}x{h.Height:.0f})"
                    if h.HasTable:
                        print(where, "表", json.dumps(cells(h), ensure_ascii=False))
                    elif h.HasTextFrame:
                        print(where, f"{h.TextFrame.TextRange.Font.Size:g}pt", json.dumps(h.TextFrame.TextRange.Text, ensure_ascii=False))
                    else:
                        print(where)
        elif cmd == "preview":
            with open(argv[2], encoding="utf-8-sig") as f:
                ops = json.load(f)
            os.makedirs(work, exist_ok=True)
            stat = os.stat(path)
            if live:
                live.SaveCopyAs(copy)
            else:
                shutil.copyfile(path, copy)
            opened = app.Presentations.Open(copy, False, False, False)
            pages, before, found = change(opened, ops)
            report(ops, found)
            if pages:
                picture(opened, pages, argv[3])
            opened.Save()
            with open(plan, "w", encoding="utf-8") as f:
                json.dump({"ops": ops, "before": before, "live": bool(live), "stat": [stat.st_size, stat.st_mtime_ns]}, f, ensure_ascii=False)
            print("まだ反映していない。よければ apply。")
        else:
            if not os.path.exists(plan):
                stop("先に preview で確かめる。")
            with open(plan, encoding="utf-8") as f:
                p = json.load(f)
            backup = os.path.join(work, "before.pptx")
            if live:
                live.SaveCopyAs(backup)
                app.StartNewUndoEntry()  # 人の手直しと分ける。Ctrl+Z 1回で、この直しだけが戻る
                try:
                    change(live, p["ops"], p["before"])
                    if "--save" in argv:
                        live.Save()
                except Exception as e:  # 照合で止まるとき（SystemExit）は、まだ何も書いていない
                    os.remove(plan)
                    stop(f"反映か保存の途中で失敗した（{e}）。開いている資料に一部か全部が入っている。show で今の値を見て、戻すなら画面で Ctrl+Z を1回。直す前の控え：{backup}", 5)
                if live.Saved:
                    done = "保存した"
                elif getattr(live, "AutoSaveOn", False):  # 古い PowerPoint には無い
                    done = "自動保存がオンなので、まもなく保存される"
                else:
                    done = "未保存（人が Ctrl+S で保存する。頼まれていれば --save）"
                print(f"開いている資料に反映した。{done}。")
            else:
                stat = os.stat(path)
                if p["live"] or p["stat"] != [stat.st_size, stat.st_mtime_ns]:
                    stop("preview のあとにファイルが変わっている（閉じた・保存された）。何も変えていない。preview からやり直す。")
                shutil.copyfile(path, backup)
                near = path + ".new"
                shutil.copyfile(copy, near)
                os.replace(near, path)
                print("ファイルに反映した。")
            os.remove(plan)
            print("直す前の控え：", backup)
    except Exception as e:
        if type(e).__name__ == "com_error" or (isinstance(e, AttributeError) and "PowerPoint" in str(e)):
            stop(f"PowerPoint が応答しない（保存などの画面を開いたままだと起きる。閉じてもらってからやり直す）：{e}", 4)
        raise
    finally:
        if opened is not None:
            try:
                opened.Saved = True
                opened.Close()
            except Exception:
                pass
        quit_if_ours(app, ours)


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    sys.stderr.reconfigure(encoding="utf-8")
    main(sys.argv[1:])
