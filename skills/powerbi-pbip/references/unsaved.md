# 未保存の変更と Desktop の持ち主

読み直し（Bridge の CLI の `reload`、同梱の `scripts/desktop-reload.mjs`）は、Desktop の未保存の変更を確認なしに捨てる（2026-10-07）。外の変更の取り込み（「Apply external changes」）も同じで、未保存の変更を上書きする（Learn）。

未保存の印（`status` の `hasUnsavedChanges`）は 1 つだけで、誰の変更かは分からない。人が Desktop で触っても、機械がホームの「更新」・帯の「今すぐ更新」・MCP の `RefreshWithXMLA` や書き込みをしても、同じように true になる。印では見分けず、**Desktop の持ち主で分ける**。

## 機械用の Desktop と人の Desktop

| | 機械用の Desktop | 人の Desktop |
| --- | --- | --- |
| どれか | エージェントが自分で開き、`--claim` で記録したもの。ユーザーが「この Desktop は任せる（触らない）」と言い、`--claim` したもの | それ以外のすべて（記録の無いもの、記録と開いているファイルが違うもの） |
| 未保存の変更があるとき | 機械が出したものとみて、`--discard-unsaved` で捨てて読み直してよい | 捨てない。下の「人の Desktop で待つ」 |
| 取り込み直し（`RefreshWithXMLA`・「更新」） | 聞かずに行ってよい | 行う前にユーザーに聞く |

```
node <この SKILL.md のあるフォルダー>/scripts/desktop-reload.mjs --claim [--pid <pid>]        # 記録する
node <この SKILL.md のあるフォルダー>/scripts/desktop-reload.mjs --discard-unsaved [--pid <pid>]  # 記録の Desktop だけ、未保存でも読み直す
node <この SKILL.md のあるフォルダー>/scripts/desktop-reload.mjs --release [--pid <pid>]      # 記録から外す（閉じる前、人に返すとき）
```

- 記録は `os.tmpdir()` の `powerbi-pbip-owned.json` に、pid と開いているファイルの組で残す。`--discard-unsaved` は両方が合うときだけ捨てる（pid が使い回されても、人の Desktop を取り違えない）。記録に無い Desktop では、捨てずに終了コード 1 で止まる。
- 人が使っている PBIP を機械用の Desktop で開かない。2 つの Desktop が同じフォルダーに書くと、互いの変更を消す。機械用には、git の worktree（`git worktree add ../<名前>-agent`）かフォルダーのコピーを使い、結果はファイルの差分で人に返す。データ（`.pbi/cache.abf`）は git に入らないので、worktree で開いたら「更新」で取り込む（SKILL.md の「値を確認する」の 1）。
- 機械用の Desktop を人が触り始めたら（そう言われたら）、`--release` で外し、人の Desktop として扱う。
- 2 つ以上開いているときは、`status` の `pid` を `--pid` で渡し、`currentFilePath` が対象の PBIP かを見る。

- 人の未保存の変更があるところに「Apply external changes」の帯が出たら（git でブランチを切り替えた、ほかの道具で書いた）、押しても保存しても片方が消える。押すと人の変更が消え、保存すると外の変更が消える（2026-12-17、作者の環境の Desktop 2.161.732.0 で確認。押すと「保存されていない編集内容を上書きする」の確認が出て、元に戻せないと書いてある。押したあとは MCP をつなぎ直さないと前の状態が見えた）。どちらを残すかをユーザーに決めてもらい、外の変更を残すなら押し、人の変更を残すなら押さずに保存してもらう（外の変更は、そのあと書き直す）。

## 人の Desktop で待つ

止まってユーザーの判断を待つ代わりに、保存を待つ。

1. PBIP を書く前に、ユーザーに「保存したら取り込みます」と伝え、`--wait-saved <秒>` で保存を待つ（数秒ごとに状態を見て、保存されたら 0 で返る。読み直しはしない）。
2. 保存されたら、すぐに PBIP を書き、すぐに読み直す。
3. 書いてから読み直すまでに未保存の変更が出たら、保存も読み直しもせず止まる（人が触った。ここで保存すると、書いた変更が消える）。

`--wait-saved` を、書いたあとの読み直しの前に使わない。書いたあとの保存は、外の変更を上書きする。

## 機械の操作で未保存になるもの

| 操作 | 未保存になるか |
| --- | --- |
| ホームの「更新」・帯の「今すぐ更新」 | なる（Desktop 2.158） |
| MCP の `RefreshWithXMLA`（`Full`） | なる（Desktop 2.161.732.0、MCP 1.0.0、2026-12-16） |
| MCP の書き込み（メジャーの `Create`） | なる（同上） |
| モデルごとの読み直し（`--discard-unsaved` を含む） | ならない。読み直したあとは false（同上） |

機械用の Desktop で `--discard-unsaved` で読み直したときに残るもの・消えるもの（同上。埋め込みのデータの小さな表 1 つで確認。外部のデータ元と大きな表は試していない）：

- `RefreshWithXMLA` で取り込んだデータは残った（読み直しの前後で同じ行数）。読み直しは `cache.abf` を読まないが、Desktop の中のデータは捨てない。
- MCP で作ったメジャーは消えた（ディスクの TMDL に無いため）。機械用の Desktop でも、残したいモデルの変更は TMDL のファイルに書く。MCP で書いたら、捨てる読み直しの前に保存する。
