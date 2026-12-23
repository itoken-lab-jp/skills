---
name: powerbi-pbip
description: AI から Power BI Desktop のレポートとセマンティックモデルを作る・直す・確かめるときの手順。PBIP（PBIR の JSON・TMDL）を直接直す、DAX のメジャー・計算列・計算テーブルや Power Query（M）の表を書く、DAX のクエリで値を確かめる、開いている Desktop に読み直させて撮る（Desktop Bridge）、Power BI Authoring MCP（旧 Power BI Modeling MCP）やレポートの CLI を使うときに読む。手段の選び方と、変更の種類ごとの入れ方、未保存の変更を消さない守り。Power BI サービスへの発行・配置には使わない。リポジトリに Power BI の Skill や定めがあれば、そちらが先。
---

# AI から Power BI Desktop を操作する

PBIP は Power BI Desktop の保存形式の一つで、レポートとモデルをテキストのフォルダーに分けて保存する（`<名前>.pbip`、`<名前>.Report/`、`<名前>.SemanticModel/`）。レポートの中身が PBIR（JSON）、モデル（セマンティックモデル）の中身が TMDL。Desktop は Windows だけで動く。版と動きは2026-10時点で、どれもプレビューを含む。

## 手順の重さを、変更に合わせる

ファイル1か所で済み、値が変わらない変更（表示形式、説明、題や色）は、修正して差分を見たら終わり。レポートは `validate` が使えれば通す。Desktop で開いていると分かれば、先に保存してもらう。返事は、何をどう変えたかと、「Desktop で開いているなら、保存せずに閉じて開き直すと反映される（保存すると消えることがある。未保存の編集があれば先に知らせて）」の2文ほどにする。下の手順は、値・構造に及ぶ変更と、Desktop を動かすときに当てる。

## 始める前に確認する

1. **対象が PBIP か。** `.pbip` と `<名前>.SemanticModel/definition/` があれば PBIP。`.pbix` だけなら、Desktop の「名前を付けて保存」で「Power BI プロジェクト ファイル (*.pbip)」にしてもらうかをユーザーに聞く。返事を待つ間は、依頼された式の下書きまで進める。
2. **Desktop と同じ Windows で動いているか。** 違う（クラウドの Linux など）なら、ファイルを修正することと DAX の下書きまでにし、読み直しと値の確認は、手順を渡してユーザーに依頼する。
3. **Desktop が開いているか、誰が開いたか。** 自分が開いて `--claim` で記録したものと、ユーザーが任せると言ったもののほかは、ユーザーのものとして扱う。
4. **使える道具。** PATH に `powerbi-desktop`（Bridge の CLI）、ツールの一覧に `dax_query_operations`（Authoring MCP）、画面操作の道具があるか。Bridge の CLI が無ければ、保存と読み直しをユーザーに依頼する。MCP が無ければ DAX は Desktop の DAX クエリ ビューで流す。画面操作の道具が無ければ、押す所をユーザーに依頼する。

## 手段の順

届く一番上を使う。

1. **PBIP のファイルを直接修正する**（PBIR の JSON、TMDL）。レポートを修正したら、レポートの CLI（`@microsoft/powerbi-report-authoring-cli` の `powerbi-report-author validate <名前>.Report`）で検査する。
2. **開いている Desktop に読み直させて撮る。** Desktop Bridge の CLI（`@microsoft/powerbi-desktop-bridge-cli` の `powerbi-desktop`）の `status`・`reload`・`screenshot`。モデルの変更は、下の「Desktop に入れる」のモデルごとの読み直しが要る。
3. **MCP でモデルを読む・DAX を流す・取り込み直す。** Power BI Authoring MCP（`@microsoft/powerbi-modeling-mcp`）。モデルを書くのは 1 のファイルにする。
4. **画面操作。** 撮影に写らないもの（書式ペイン、クリック・ホバー・ドリル、ホームの「更新」）だけ。

## 守ること

- **未保存の変更は、Desktop の持ち主で扱いを分ける。** 読み直しは未保存の変更を確認なしに捨てる（2026-10-07）。未保存の印では、人の編集か機械の「更新」・MCP かを見分けられない。自分で開いて記録した（`--claim`）機械用の Desktop なら捨てて読み直してよい。人の Desktop では捨てず、聞かずに読み直し・取り込み直し（`RefreshWithXMLA` など）をしない。書く前に保存を待つ（`--wait-saved`）。読み直す前、Desktop を開く前は [references/unsaved.md](references/unsaved.md) を読む。
- **モデルは TMDL のファイルに書く**。Desktop に MCP で書くのは依頼されたときだけにし、先に [references/authoring-mcp.md](references/authoring-mcp.md) を読む。
- **Authoring MCP の EULA は、エージェントが受け入れない。** npm 版は EULA を受け入れるまでほかのツールを止める。`accept_eula` を呼ぶ・`--accept-eula` や `PBI_MODELING_MCP_ACCEPT_EULA` を付けるのは、ユーザーが条文を読んで同意すると自分の言葉で書いたときだけ。MCP が設定に無ければ、エージェントが自分で追加せず（MCP を登録する Microsoft の plugin も入れない）、入れるかをユーザーに聞く。
- **MCP の書き込みの確認に頼らない。** 既定は `--readwrite` で、確認は出ない。書き込む前に、対象のモデルと操作をユーザーに示す。読むだけなら `--readonly` で起動する。
- **npm の道具は版を固定する**（`npx -y @microsoft/powerbi-modeling-mcp@1.0.1 --start` のように）。Learn の例の `@latest` は写さない。

## PBIP を修正するとき

- 修正する前に、Desktop で開いているなら保存してもらう（Desktop は保存するまでファイルに書かない）。ディスクのファイルが正。
- **書いてから読み直すまで、Desktop で保存させない**（帯「Apply external changes」の間の保存で外の変更が消えた）。書いたあとに未保存の変更が見つかったら、保存も読み直しもせず止まる。読み直せないとき、まとめて書き換えるときは、閉じてから書く。
- 名前の変更やページの複製で参照を書き換える前に [references/pbir-refs.md](references/pbir-refs.md) を読む。
- 文字コードは BOM の無い UTF-8。パスは 260 文字まで。
- `unappliedChanges.json`（`.SemanticModel` のフォルダー）があるときは、Desktop で保留中の変更を先に適用してもらってから TMDL を修正する。適用しないままだと、外からの式の変更が捨てられる。
- 外から修正しない：`definition.pbir`、PBIR-Legacy の `report.json`、`mobileState.json`、`semanticModelDiagramLayout.json`、`diagramLayout.json`。ページ・ビジュアルのフォルダーを追加する・名前を変える前と、PBIR を読み始める前に [references/pbip-files.md](references/pbip-files.md) を読む（フォルダー名の規則、当たりの付け方）。レポートの CLI を使う前に [references/report-cli.md](references/report-cli.md) を読む。

## モデルを書く（DAX・M・TMDL）

- 表ごとに `definition/tables/<表>.tmdl`。メジャーは、集計する列のある表のファイルに `measure 名前 = 式` で書き、`formatString`（`0.0%`、`#,0` など）を付ける。説明は `///` の行に書く。
- 追加した物には `lineageTag` を書かず、ほかの物の `lineageTag` を写さない（保存のときに Desktop が付ける）。
- M でエラーの行を捨てる（`Table.RemoveRowsWithErrors` など）と、何が落ちたかが見えなくなる。依頼されない限り使わず、エラーは修正する。
- 書き方は、`https://github.com/microsoft/skills-for-fabric/blob/v0.3.20/skills/semantic-model-authoring/references/`（MIT）の要る所だけ読む。DAX は `dax-guidelines.md`、遅いメジャーは `dax-perf-decision-guide.md`、TMDL の書式は `tmdl-guidelines.md`。

### 値を確認する

メジャーを書いたら、ビジュアルに使う前に DAX のクエリで値を確認する。期待する数は、元のデータ（CSV・Excel・DB）の小さな範囲を集計して先に出しておき、クエリの結果と並べる。

```dax
EVALUATE
SUMMARIZECOLUMNS(
    '売上'[部門],
    "金額", [売上金額]
)
ORDER BY '売上'[部門]
```

次の 1〜4 の順に進める。順を変えると、TMDL への変更が消えたり、前の式の値を確認したりする。

1. **Desktop で PBIP を開き、保存してから TMDL を修正する。** 開いていなければ、`powerbi-desktop open <名前>.pbip` で開く。`.pbi/cache.abf` の無い PBIP（git から取り出したばかりのものなど）はデータが空のまま開くので、開いたらホームの「更新」で取り込み、保存する（画面操作か、ユーザーに依頼する）。
2. **TMDL を修正する。**
3. **Desktop に入れる**（下の表）。
4. **DAX を流す。** Authoring MCP がつながっていれば `connection_operations` でつなぎ、`dax_query_operations` で流す。つながっていなければ、Desktop の DAX クエリ ビューに貼って流す（画面操作か、クエリを渡してユーザーに依頼し、結果をもらう）。

DAX の結果が 0 行でエラーも無いときは、まずデータが取り込まれているか（1）を疑う。数字や表示がエラーなしにずれるときと、メジャーを作る前は [references/numbers-check.md](references/numbers-check.md) を読む。DAX のクエリで正しくても、ビジュアルに届く値が同じとは限らない（凡例・スライサー・ビジュアルのフィルターはクエリと違う文脈で入る）。ビジュアルに使うときは、撮影でも見る。

MCP につなぐ前に [references/authoring-mcp.md](references/authoring-mcp.md) を読む（引数の形、ポートの見つけ方、つなぐ先の取り違え）。

## Desktop に入れる

Bridge の CLI の `reload` はレポートだけを読み直し、**モデルの定義（TMDL）は読み直さない**（CLI 1.0.0・1.1.0）。データは、どちらの読み直しでも入らない。作者の環境（2026-10-06〜07、Desktop 2.158.1177.0）で確認した入れ方：

| 変更 | 入れ方 |
| --- | --- |
| レポート（ページ・ビジュアルの追加と削除・フィールドの付け替え）、テーマ、カスタムビジュアルの差し替え | `powerbi-desktop reload` |
| メジャー | モデルごとの読み直し |
| 表を追加する | モデルごとの読み直しのあと、ホームの「更新」（読み直しだけでは定義だけ入り、中身は空） |
| 計算列 | モデルごとの読み直し。「計算列を手動で更新する必要があります」の帯が出たら「今すぐ更新」 |
| リレーションシップ | モデルごとの読み直しのあと、帯の「今すぐ更新」（押すまで集計は前のまま） |
| データの値（M の式の中身） | ホームの「更新」 |

- **モデルごとの読み直し**は、同梱の `scripts/desktop-reload.mjs`（Node.js。Windows だけ）で行う。未保存の変更が無いと確認できなければ（応答に値が無いときも）止まり、Desktop が 2 つ以上開いていれば `--pid` を求める。Node.js が無い・動かないときは、保存して閉じ、開き直してもらう。断られたら [references/desktop-bridge.md](references/desktop-bridge.md)。

  ```
  node <この SKILL.md のあるフォルダー>/scripts/desktop-reload.mjs [--pid <pid>] [--discard-unsaved]
  ```

- 「更新」「今すぐ更新」のあとは未保存になる。人の Desktop なら、次の読み直しの前に保存してもらう。機械用なら `--discard-unsaved` で読み直す。保存すると Desktop が TMDL にも書く（自動の日付テーブル `LocalDateTable_…` など）。git で管理しているなら、この差分をコミットに入れるかをユーザーに聞く。
- 機械用の Desktop なら、「更新」「今すぐ更新」を MCP の `RefreshWithXMLA` に置き換えられる（種類の選び方は references/authoring-mcp.md）。

撮る前と、Bridge が切られているときは [references/desktop-bridge.md](references/desktop-bridge.md) を読む（撮影・色・代わりの手）。

## 出典

Microsoft Learn の [Power BI MCP servers overview](https://learn.microsoft.com/power-bi/developer/mcp/mcp-servers-overview)・[Desktop Bridge](https://learn.microsoft.com/power-bi/developer/agentic/power-bi-desktop-bridge-overview)・[Report Authoring skill](https://learn.microsoft.com/power-bi/developer/agentic/power-bi-report-authoring-skill-overview)・PBIP の各ページと、各 npm パッケージの README・CHANGELOG・`dist/cli.js` で、2026-10-06〜10-30 に確認した。日付と版の付いた動きは、作者の Windows の Desktop での実測。版が上がったら確認し直す。
