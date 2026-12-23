# 読み手を、文脈を渡さずに立てる（道具ごと）

依頼文に「ほかは見ない」と書くだけでは文脈は切れない。自分の道具の所だけを読む。

## Claude Code

Claude Code の子は既定で CLAUDE.md の階層（全体とプロジェクト）と git の状態（ブランチと最近のコミット）を受け取るので、このリポジトリの `agents/claude/cold-reader.md`（`omitClaudeMd: true`、道具は `Read` だけ。v2.1.271 以降）に読ませる。それでも、環境の情報と git の状態は残る（公式 sub-agents の What loads at startup は、環境の情報の例に作業フォルダーを挙げ、git の状態は Explore と Plan のほかは外せないと書く。2026-11-01 にクラウドで `cold-reader` に尋ねると、作業フォルダーのパス・OS・日付・userEmail・モデルの名前があると答えた（自己申告）。子は依頼する側の作業フォルダーで始まるので、写しをリポジトリの外に置いても、フォルダーの名前と git の状態から何の文章かを推し量られる余地は残る。減らす手立ては確認していない）。

写しをリポジトリの外に置くのは、Claude Code では、中に置くとそのフォルダーの CLAUDE.md と path-scoped のルールも読み込まれるため（公式 sub-agents の What loads at startup）。

## Kiro

Kiro では、このリポジトリの `agents/kiro/cold-reader.md`（道具は `read_file` だけ）に読ませる。全体の steering は入り、定義では外せない。起動したフォルダーのワークスペースの `AGENTS.md` と `always` の steering も入る（2026-10-26 の観測）ので、写しのフォルダーで `kiro-cli chat --agent cold-reader` を起動して読ませる。委譲で呼んだ子は親のワークスペースのものを受け取る（委譲で呼んだ子に何が入るかは確認していない）。

## Antigravity

Antigravity では、このリポジトリの `agents/antigravity/cold-reader.md`（道具は `view_file` だけ）に読ませる（全体のルールとワークスペースのルールが子に入るかは確認していない）。

## 子が親の会話を引き継ぐ道具（Codex など）

引き継がない指定で起動する（Codex の組み込みの子は、`fork_turns` を受ける版では既定の `all` で会話を引き継ぐので `"none"` を明示する。`fork_context` を受ける版では、付けなければ引き継がない。どちらの版かは設定とモデルで変わる。openai/codex のソース rust-v0.163.0）。
