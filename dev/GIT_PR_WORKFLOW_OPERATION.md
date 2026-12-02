# Git/PR運用ルール

最終更新: 2026-11-29

## 目的

- `develop` の履歴汚染と不要な競合を防ぐ
- PR前チェック漏れ（特に `cargo fmt --check`）を防ぐ

## 必須ルール

1. `develop` で直接実装しない

- 実装・修正・ドキュメント更新は必ず feature ブランチで実施

1. 作業開始前に同期確認

- `git checkout develop`
- `git pull --ff-only origin develop`
- `git checkout -b feature/<topic>`

1. `develop` が `ahead` のまま次作業へ進まない

- `git status -sb` で `ahead` を確認したら原因を解消してから作業開始

1. PR前の品質チェックを実施

- `scripts/check_all_before_push.ps1` を実行し、すべて通ることを確認する
- 検査項目: `cargo fmt` / `cargo clippy`（`-D warnings`）/ `cargo test --workspace` / 実行時文言の言語ポリシー / ソースコード中の GitHub 固有情報 / 呼び出し元のない公開メソッド・trait定義のメソッド（警告のみ）

1. PR作成後の追いpush前にも同じ品質チェックを再実行

- 追加コミットを push する前に、必ず `check_all_before_push.ps1` を再実行する
- ルール対象: 「PR作成後の修正コミット」「レビュー指摘対応コミット」「fmt/clippy修正コミット」

1. レビューの回数の制限に合わせて、PR とコミットをまとめる

- Copilot のコードレビューも CodeRabbit のレビューも、回数に限りがある。1 回のレビューで見てもらえる量を増やし、回数を減らす
- Copilot のコードレビューは月ごとの利用枠を大きく消費する（差分が大きいほど消費が増えると見られる）
	- 自動では付かない（ルールセットから自動のレビューを外した）。依頼するかどうかは利用者が決める
- CodeRabbit のレビューの回数は、開発者ごと・リポジトリごとに、直前の 1 時間に使った回数で数える。このリポジトリでは、およそ 1 時間に 1 回で制限にかかっている
	- CodeRabbit の文書（https://docs.coderabbit.ai/management/plans の「Rate limits」）では、オープンソースの枠は 1 時間に 1〜10 回で、スターの数で変わるとある。ただし、スターが 0 のほかのリポジトリで 1 時間に 10 回できた例があり、このリポジトリの回数が何で決まっているかは分かっていない
	- 数えるのは push の単位で、コミットの数ではない
	- `@coderabbitai` を付けた返信（チャット）は、レビューとは別の枠（1 時間に 25 回）で数える
	- スターが 10 未満のリポジトリには自動のレビューが付かない。PR の CodeRabbit のコメントの「Trigger review」に印を付けるか、`@coderabbitai full review` を送って始める
	- 枠は PR ごとではなく、同じ開発者のこのリポジトリのすべての PR で分け合う。ある PR のレビューが枠を使うと、ほかの PR はその後およそ 1 時間待つ
	- 制限にかかったときの PR の警告（「Review limit reached」）は、次にレビューが通るまで書き換わらない。時間が経っても警告が残っているのは、制限が続いているからとは限らない
	- 制限にかかった依頼は、待った後で自動ではやり直されない。返信の「next included review will be available in N minutes」の時刻を過ぎてから、`@coderabbitai full review` を 1 回だけ送る（待っている間に続けて送らない）
	- `@coderabbitai review` は、自動のレビューを止めているときのもの。一度レビューしたコミットはもう一度見ないため、見てもらえないことがある
- PR を出す前に、品質チェックに加えて差分のセルフレビュー（例: Claude Code の `/code-review`）を行い、見つけた不具合を直してから PR を出す（レビューで見つかる指摘を減らし、直した後の再レビューを減らす）
- PR は、1 回で見てもらえる大きさに分ける（例: 幾何の演算の追加と、それを使う機能を別の PR にする）。ただし細かく分けすぎると、レビューの回数が PR の数だけ増える
- 複数の PR を続けて出すときは、CodeRabbit のレビューが終わってから次の PR を出す（同じ時間に出すと、後の PR が制限にかかる）
- 指摘への対応は、すべての指摘を 1 つのコミットにまとめて直してから push する（指摘ごとにコミットして push しない）。Copilot の再レビューは最後に 1 回だけ依頼する
- push の前に、まだ push していないコミットを見直してまとめる（fmt・clippy の直しは、直す元のコミットに含める）。push したコミットは書き換えない（強制 push はしない）

1. CodeRabbit のレビューは、push を終えてから頼む

- いまは、スターが 10 未満のため自動のレビューが付かない。レビューは、push を終えてから「Trigger review」に印を付けるか、`@coderabbitai full review` を送って頼む（上の項）
- PR は下書き（ドラフト）で開き、push を終えてから「Ready for review」にしてレビューを頼む
- 指摘への対応は、まとめて直して push した後に、`@coderabbitai full review` を 1 回送って再レビューを頼む（修正のたびに頼まない）
- 設定（`.coderabbit.yaml`）は、自動のレビューが付くようになったときに備えて、push のたびの自動の再レビュー（`auto_incremental_review: false`）と下書きの PR のレビュー（`drafts: false`）を止めている。そのときは Ready にしたときに自動のレビューが 1 回走り、develop に向く PR に来なければ `reviews.auto_review.base_branches` に `^develop$` を足す
- レビューの基準は、`.github/copilot-instructions.md`・`.github/skills/` と、`.coderabbit.yaml` の `knowledge_base.code_guidelines` で指定した `dev/architecture/` の規則の文書。規則の文書を増やしたら、`.coderabbit.yaml` にも足す。規則は対象の `.rs` を変えた PR にだけ当たる

1. PR の題名の形を固定する

- PR の題名は、次の形にする（Conventional Commits の形に、Issue の番号を足したもの）
	- `<種別>(<範囲>): <要約> (#<Issue の番号>)`
- 種別は、次のどれか 1 つにする

| 種別 | 使うとき | 主な Issue の種別のラベル（`dev/ISSUE_LABEL_OPERATION.md`） |
|---|---|---|
| `feat` | 機能を足す・変える | `enhancement` |
| `fix` | 不具合を直す | `bug` |
| `perf` | 振る舞いを変えずに速くする・メモリを減らす | `enhancement`（領域の `performance`） |
| `refactor` | 振る舞いを変えずにコードを整理する | `refactor`・`tech-debt` |
| `docs` | 文書だけを変える | `documentation`・`design`・`investigation` |
| `test` | 試験だけを足す・直す | （Issue の種別によらない） |
| `chore` | 依存・ビルド・CI・開発の環境など、上のどれにも当たらないもの | `tech-debt` |

- PR の種別は、Issue の種別のラベルではなく、PR で変えるものの中身で選ぶ（表の右の欄は目安。たとえば `tech-debt` の Issue でも、コードの整理だけなら `refactor`、依存・設定だけなら `chore`）

- 範囲は、主に変える領域を小文字で書く（例: `cam`・`app`・`view`・`job`・`ci`・`dev`・`deps`）。多くの領域にまたがり、1 つに絞れないときは省いてよい
- 要約は日本語で、何がどう変わるかを書く（作業の名前ではなく、変わった後の結果）
- Issue の番号は末尾に括弧で書く。複数の Issue を閉じるときは `(#553, #667)` のように並べる。Issue のない PR（Dependabot など）は付けない
- Dependabot の PR の題名は、Dependabot が付けたまま（`chore(deps): Bump …`。要約は英語）でよい。種別と範囲は `.github/dependabot.yml` の `commit-message` で決める
- コミットの題名も同じ形にする（PR の題名は、マージのコミットの題名にもなる）
- 例:
	- `feat(cam): 工程リストの条件エラーの行に、理由を吹き出しで出す (#1282)`
	- `perf(cam): 条件の確かめで加工の対象の形状を手順ごとに 1 回だけ作る (#1281)`
	- `chore: すべてのクレートの edition をワークスペースで決め 2024 にそろえる (#1280)`
	- `docs(dev): Issue のラベルの軸と付け方を決め直し、作成時の既定と週次の確認を自動にする (#553, #667)`

1. 作業を複数の PR に分けるときの書き方を固定する

- 1 つの Issue を複数の PR に分けるときは、どの PR にも同じ Issue の番号を付け、要約でその PR が受け持つ部分を書く。段階の番号（`Phase`・`[A-1]` など）は付けない
	- 例: `feat(cam): ツールパスの点の数がメモリの上限を超えたら、使い切る前に計算を止める (#1234)` と `feat(cam): 計算を始める前にツールパスの大きさを見積もり、大きければ確かめ、上限を超えれば計算しない (#1234)`
- 途中の PR は Issue を閉じない（本文に `Closes` を書かず、`Refs #<番号>` とする）。最後の PR で `Closes #<番号>` とする
- 途中の PR の本文の先頭には、この PR に含むものと、別の PR に回すものを書く
- 大きな作業は、まとめの Issue（エピック）と子の Issue に分け、PR には子の Issue の番号を付ける。エピックの本文に子の Issue を並べ、子をすべて閉じたらエピックを閉じる

1. 題名を直す条件を固定する

- レビューを始めた後でも、題名が上の形に合わないときは直してよい
- 直すときは、本文の Issue の番号（`Closes`・`Refs`）も合わせて直す

1. PRマージ後の後処理を固定

- `git checkout develop`
- `git pull --ff-only origin develop`
- `git branch -d <feature-branch>`
- 必要なら `git push origin --delete <feature-branch>`

## 推奨コマンド

```powershell
# PR前・PR作成後の追いpush前のチェック（必須）
pwsh -NoProfile -File .\scripts\check_all_before_push.ps1
```

## 運用メモ

- `git pull` は原則 `--ff-only` を使う
- 競合発生時は安易に続行せず、どちらを採用するか方針を先に決める
- CIで `fmt` が落ちた場合は `cargo fmt --all` 実行後に再チェックする
- PR作成後の追加コミットでも、push前に `check_all_before_push.ps1` を再実行する
- コメントや命名規則の用語は `dev/AI_TERMINOLOGY_GLOSSARY.md` を参照し、業界用語を優先する

## ローカル文書運用

- 正本は GitHub Issue / PR 本文とし、ローカル md は補助用途に限定する
- 一時的なチェックリスト、進捗ログ、テスト結果、完了報告は恒久 md としてコミットしない
- クローズ済み Issue 文書の archive 配置を CI 合否条件にしない

### 文書種別の制御ルール

- 正本:
	- Issue の背景、目的、完了条件、実施タスク、判断経緯の正本は GitHub Issue / PR 本文とコメントに置く
	- 実装と独立に長期参照される設計判断だけを `dev/architecture/` 配下の設計文書に残す
	- 複数 Issue で再利用する文書整理基準、分類基準、命名・配置の判断基準は運用書正本として repo に残してよい
- リポジトリに残してよい補助文書:
	- 複数 Issue / 複数 PR をまたいで参照される設計判断
	- 正本アーキテクチャ文書から参照される設計補助文書
	- クローズ後も判断履歴として残す価値がある archive 文書
	- 複数の過去文書を同じ基準で分類するための分類表テンプレート、分類カテゴリ定義、判定ルール
	- 一時的な作業方針書の作成条件、命名、寿命、後処理を定義する運用ルール
- 原則として残してはいけない文書:
	- Issue 本文の下書き
	- 着手前チェックリストだけを目的とした実施準備メモ
	- 一時的な棚卸し結果、進捗ログ、完了報告、テスト結果の貼り付け
	- 「その Issue の本文やコメントに書けば足りる内容」を重複記録した md

### 分類表の扱い

- 個別 Issue の分類結果そのものは作業成果物であり、まず Issue 本文・コメントまたは専用設計文書に整理する
- ただし、分類表の列定義、判定カテゴリ、判断ルール、記入例は再利用可能な運用資産として repo に残してよい
- その場合、個別の対象一覧を正本にしない
- 正本として残すのは次のような「分類の枠組み」だけとする
	- 分類カテゴリ: `残す / 統合 / archive / 削除`
	- 判定観点: 正本との重複、長期参照価値、履歴価値、複数 Issue 再利用性
	- 実施順: 正本化 → 参照置換 → archive / 削除
- 個別 Issue の実データを残す必要がある場合は、Issue 本文か、用途が継続する設計文書へ要約転記する

### 一時的な作業方針書の扱い

- 一時的な作業方針書そのものを無制限に許可しない
- 作成を許容するのは次の条件を全て満たす場合だけとする
	- 1 つの Issue / PR の本文だけでは判断順序や除外範囲を保持しきれない
	- 複数回の実施で同じ判断基準を参照する必要がある
	- 単なる進捗メモやチェックリストではなく、作業境界の固定が主目的である
- 一時的な作業方針書を作る場合のルール:
	- 1 Issue あたり原則 1 ファイルまで
	- `ISSUE_` 接頭辞を使わない
	- 用途が分かる名前を使う: `_POLICY.md` `_PLAN.md` `_SUMMARY.md`
	- 役割を冒頭で明記する: 一時方針 / 正本ではない / 後処理先
	- 作業完了時に `正本へ要約転記 / archive / 削除` のいずれにするかを決める
- 一時的な作業方針書を repo に恒久保存するのは、複数 Issue で再利用される運用ルールへ昇格した場合に限る

### 分類表テンプレート正本

個別文書の分類結果そのものはコミットせず、一時管理または GitHub Issue 側へ要約する。
repo に残すのは、分類時に使う列定義と判定ルールだけとする。

推奨列定義:

| 列名 | 必須 | 内容 | 例 |
| --- | --- | --- | --- |
| `path` | 必須 | 対象文書のパス | `dev/architecture/GEOMETRY_REFACTOR_ISSUE_DRAFT.md` |
| `kind` | 必須 | 文書種別 | `design` `issue-draft` `implementation-prep` `archive-note` |
| `status` | 必須 | 現在の状態 | `active` `stale` `archived` `closed-context` |
| `source_of_truth` | 必須 | 正本の所在 | `github-issue` `github-pr` `architecture-doc` `archive-only` |
| `decision` | 必須 | 分類結果 | `keep` `merge` `archive` `delete` |
| `naming_action` | 任意 | 命名の扱い | `keep-name` `rename` `rename-on-merge` |
| `reason` | 必須 | 判定理由の要約 | `Issue本文と重複` `長期参照価値あり` |
| `follow_up` | 任意 | 後続作業 | `Issue本文へ要約転記` `参照リンク置換後に削除` |
| `owner_issue` | 任意 | 管理元 Issue | `#429` |

`decision` の定義:

- `keep`: 文書内容を維持対象とする。現名維持は意味せず、必要なら命名変更を併用する
- `merge`: 正本へ要約転記したうえで、元文書は archive または削除候補にする
- `archive`: 現行正本ではないが履歴価値があるため archive へ置く
- `delete`: 正本でも履歴資産でもなく、repo に残さない

`naming_action` の定義:

- `keep-name`: 現在のファイル名をそのまま使う
- `rename`: 内容は維持するが、命名規約に沿った名前へ変更する
- `rename-on-merge`: `merge` 実施時に転記先の正本名へ統一する

判定時の確認順序:

1. 正本が GitHub Issue / PR 本文か、既存設計文書として定まっているか
2. 内容が単なる下書き、進捗、チェックリスト、完了報告ではないか
3. closed 後も履歴価値があるか
4. 複数 Issue で再利用される判断基準を含むか
5. 現行文書から参照されているか

運用ルール:

- 分類表の実データは原則コミットしない
- 分類の進捗共有は GitHub Issue コメントへ要約する
- 分類結果を repo に残す必要がある場合は、一覧表ではなく設計判断だけを正本へ要約転記する
- 一時ファイルを使う場合は作業完了時に削除し、残さない
- `keep` 判定でも命名規約違反が残る場合は `naming_action=rename` を付けて扱う

### 配置ルール

- `dev/architecture/`:
	- 現行方針として参照される設計文書のみ置く
	- 特定 Issue 起点でも、内容が Issue の進捗管理ではなく設計判断そのものである場合に限る
- `dev/architecture/issues/`:
	- 現行進行中の設計補助文書を置く
	- ただし Issue 本文の代替や下書き置き場として使わない
- `dev/archive/issues/`:
	- closed Issue の履歴として保持する価値があるものだけ置く
	- archive は保管場所であり、現行作業の参照元を増やす場所として使わない

### 既存旧メモの扱い

- 既存の `ISSUE_*_IMPLEMENTATION_PREP.md` や `*_ISSUE_DRAFT.md` は、新規作成を禁止する
- 既存ファイルは次の 3 区分で扱う
	- 正本化する: 複数箇所から継続参照される設計判断だけを、用途が分かる設計文書へ要約転記する
	- archive へ退避する: 履歴価値はあるが現行正本ではないもの
	- 削除する: 下書き、進捗、チェックリスト、完了報告など、履歴としても repo に残す価値が低いもの
- 旧メモを参照する現行文書がある場合は、参照先を新しい正本へ置き換えてから archive / 削除する

### 新規追加前の判断基準

- その内容は GitHub Issue / PR 本文かコメントで足りないか
- 1 つの Issue が閉じた後も読む価値が残るか
- 実装作業の進行管理ではなく、設計判断の保存になっているか
- 正本アーキテクチャ文書から参照する必要があるか
- 分類表の場合、個別対象一覧ではなく判定枠組みを残そうとしているか
- 作業方針書の場合、終了時の後処理先が最初から決まっているか

上記のいずれにも当てはまらない場合、新しい md を増やさず GitHub 側へ記録する

### 設計として残す場合の命名規則

- 設計文書は `dev/architecture/` または `dev/architecture/issues/` に置く
- 新規ファイル名の先頭に `ISSUE_` を使わない
- closed 済み Issue 起点の正本文書も、正本として残すなら `ISSUE_` 接頭辞を外した名前へ寄せる
- ファイル名で用途が分かる語尾を付ける: `_DESIGN.md` `_PLAN.md` `_POLICY.md` `_SUMMARY.md`
- Issue 関連の設計は `2026-03-<topic>.md` または `issue-426-<topic>-design.md` のように、Issue 管理用文書と区別できる命名にする

### 旧命名の扱い

- `ISSUE_*.md` は既存資産としてのみ許容し、新規追加しない
- closed Issue に紐づく既存 `ISSUE_*.md` が現行正本として残る場合は、そのまま恒久維持せず、次回更新時に用途が分かる正本名へ rename することを原則とする
- 上記 rename では `ISSUE_` 接頭辞を外し、必要なら Issue 番号は小文字の `issue-<番号>-...` として保持してよい
- `*_IMPLEMENTATION_PREP.md` は archive 済み履歴を除き、新規追加しない
- `*_ISSUE_DRAFT.md` は正本へ昇格しない限り repo に残さない
- archive 配下で履歴保持する文書へ改名する場合は、`ISSUE_` 接頭辞を外し、英小文字の kebab-case で `issue-<番号>-<topic>-archive-note.md` に統一する
- `<topic>` は文書の主題を 2 から 5 語程度で表し、`implementation-prep` のような旧工程名をそのまま残さない
- topic を短く特定できない場合は、内容の役割語を使って `issue-<番号>-decision-history-archive-note.md` または `issue-<番号>-design-history-archive-note.md` を使う
- 配置先が `dev/archive/issues/architecture/` の場合でも、ファイル名規則は同一とし、ディレクトリで分野、ファイル名で Issue と主題を表す
