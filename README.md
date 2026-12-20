# P.A.I.M.O.N

**Personal Agent Interface for Memory Organization and Navigation**

P.A.I.M.O.N（Paimon）は、使うモデルやクライアントが変わっても、同じエージェントとして作業を続けるための基盤です。人格や行動方針、進行中の作業、必要なときにどこを調べるかを、利用者が選んだディレクトリで管理します。

**v0.1.0 開発版** は、プロファイルの初期化、構成と生成物の検査、共通の `AGENTS.md` と開始時の文脈の生成、作業記憶の引き継ぎ、内省（Dreaming）の補助、忘却時の残存点検に対応しています。Rust 製のローカル CLI と汎用テンプレートで試せます。Codex・Antigravity 向けの[共通 Skill](.agents/skills/paimon/SKILL.md) と [Dreaming 用 Skill](.agents/skills/paimon-dreaming/SKILL.md) も同梱しています。

> **標準メモリとの共存・分離の前提**
>
> Paimon でプロファイルを切り替えても、クライアント製品（Codex・Antigravity・T3 Code 等）が独自に持つ標準メモリや会話履歴の分離はクライアント側の設定に依存し、Paimon CLI から強制・自動変更できません。別プロファイルや旧セッションの記憶分離が必須な用途では、**新規会話**を使うことに加え、**クライアント側の標準メモリを無効化することを既定の推奨**とします（有効のままの併用はクライアント側の入力組み立てによる漏洩リスクが残る例外扱いです）。
>
> もし標準メモリから古い手掛かりが想起されても、**本人の事実・所有状況・判断理由の根拠は世界樹（Irminsul）の現行記録と出典**、**人格・行動原則・承認条件の根拠は選択したプロファイル**を優先します。クライアント別の確認手順は[導入・分離チェックリスト](docs/runtime.md#クライアント別の導入・分離チェックリスト)を参照してください。

## 架空のプロファイルで試す

macOS または Linux で Nix Flakes と direnv を使います。リポジトリ直下で `.envrc` を確認し、fish で次を実行します。世界樹やクライアントの設定は不要です。

```fish
direnv allow .
direnv exec . cargo build --locked
set work (mktemp -d)
set agent "$work/guide"
target/debug/paimon init "$agent"
target/debug/paimon --dir "$agent" check
target/debug/paimon --dir "$agent" context
```

作成したディレクトリの `IDENTITY.md` に架空の名前と役割を、`MEMORY.md` に「撮影機材の相談では世界樹のトピック `camera-a` を確認する」と書き、もう一度 `context` を実行すると、編集した内容を Markdown で確認できます。出力にはプロファイルの私的な情報が含まれるため、共有先に注意してください。

| コマンド | 動作 |
|---|---|
| `paimon init <path>` | 既存の親の下に新規作成するか、空のディレクトリを初期化する。既存の項目があれば書き込まずに停止する |
| `paimon [--dir <path>] check [--output <file>]` | TOML、基本の Markdown 5ファイル、必須ディレクトリを検査する。`--output` 指定時は生成済み `AGENTS.md` の鮮度も検査する |
| `paimon [--dir <path>] build [--output <file>] [--check]` | 共通の起動指示を生成する。`--check` を付けると書き換えずに再生成が必要かを検査する |
| `paimon [--dir <path>] context [--working <name>]` | 基本の文脈に、指定した作業のメモだけを添える。世界樹には接続しない |
| `paimon [--dir <path>] working list` | 作業名を一行ずつ表示する |
| `paimon [--dir <path>] working show <name> [--with-revision]` | Markdown 本文を表示する。オプションで先頭に版を一行追加する |
| `paimon [--dir <path>] working save <name> [--if-match <revision>]` | 標準入力からメモを新規作成する。更新時は読んだ版を指定する |
| `paimon [--dir <path>] working remove <name> --if-match <revision>` | 確認した版と一致する場合だけ完了した作業メモを削除する |
| `paimon [--dir <path>] dreaming lock [--ttl <secs>]` / `renew <token> [--ttl <secs>]` / `unlock <token \| --force>` | エージェント側の Dreaming の任意協力ロック（60〜604800 秒、既定 1800 秒）を取得・延長・解除する |
| `paimon [--dir <path>] audit <term>... [--output <file>]` | 世界樹での忘却（物理削除）後に、プロファイル全体と生成物の残存箇所を NFKC＋小文字化で点検する（本文・検索語は出力しない） |
| `paimon skill show [paimon \| dreaming] [--with-revision]` | バイナリ同梱の公式 Skill を表示する。`--with-revision` で先頭に SHA-256 を添える |
| `paimon skill check <file> [paimon \| dreaming]` | ローカル配置した Skill ファイルがバイナリ同梱版と一致するか検証する |

`--dir` を省略するとカレントディレクトリだけを対象にします。設定例と検査範囲は[実行方式](docs/runtime.md)を参照してください。

## 共通の AGENTS.md を生成する

上で作った架空のプロファイルを使い、内容を確認してからプロファイルの外に保存します。

```fish
target/debug/paimon --dir "$agent" build
target/debug/paimon --dir "$agent" build --output "$work/AGENTS.md"
```

生成物には人格・行動原則と、毎回の最初の応答前に最新の `MEMORY.md` を読む指示が入ります。`USER.md` と `MEMORY.md` は絶対パスで参照し、本文や作業メモは含めません。索引を更新しても再生成は不要です。読み込みの実行はクライアントに依存し、[進捗報告が先に出る場合](docs/runtime.md#共通指示から最新の記憶索引を読む試験)があります。

- **導入**　生成物には私的な内容が含まれます。長く使う場合は私有のディレクトリに保存し、既存設定と差分を確認してから、Codex と Antigravity のグローバル指示先から同じ生成物を参照します。CLI はクライアント設定やリンクを変更しません。
- **更新と陳腐化検査**　プロファイル側の `IDENTITY.md`、`SOUL.md`、`AGENTS.md` や接続名を変更したら、同じ `build --output` を再実行します。`USER.md` と `MEMORY.md` はパス参照のため再生成不要です。出力先が最新かは `paimon --dir "$agent" build --output "$work/AGENTS.md" --check` または `paimon --dir "$agent" check --output "$work/AGENTS.md"` で確認できます。出力先が手書きのファイル、編集済みの生成物、別プロファイルの生成物、リンクの場合は上書き・一致扱いしません。プロファイル移動後は新しい出力先を指定してください。

## 作業を引き継ぐ

先ほどの架空の旅行担当に、済んだこと、未決のこと、次の一手を残します。作業名は拡張子なしで指定します。

```fish
printf '%s\n' '# 旅行の準備' '- 済　行程の候補を比較した。' \
    '- 未決　持参する撮影機材。' '- 次　世界樹の camera-a で所有状況を確認する。' \
    | target/debug/paimon --dir "$agent" working save trip
target/debug/paimon --dir "$agent" working list
target/debug/paimon --dir "$agent" context --working trip
```

次のセッションで同じプロファイルを指定し、最後のコマンドの出力を読み込めば、会話全文を渡さずに再開できます。`--working` を省略すると作業メモは含まれません。

メモの更新には、読んだ時の版が必要です。次の例では一度の読み込みで版と本文を取得し、本文を確認してからメモ全体を置き換えます。

```fish
set snapshot (target/debug/paimon --dir "$agent" working show trip --with-revision)
printf '%s\n' $snapshot[2..-1]
printf '%s\n' '# 旅行の準備' '- 済　行程の候補と機材の重さを比較した。' \
    '- 未決　持参する撮影機材。' '- 次　camera-a の所有状況を確認する。' \
    | target/debug/paimon --dir "$agent" working save trip --if-match "$snapshot[1]"
```

再開時に `context --working` で読んだメモを基に更新する場合は、その出力にある版を使います。競合で停止したら、変更内容を読み直してから自分の作業を反映します。

## クライアントから Skill を使う

上の例で `trip` を保存した後、このリポジトリを作業対象として開きます。次の fish コマンドは、同じ架空のプロファイルを再開するための依頼文を表示します。使用するクライアントに合わせて一行を新しい会話に入力します。

```fish
set request "CLI は「$PWD/target/debug/paimon」。プロファイル「$agent」の trip を再開し、未決事項と次の一手を教えて。今回は保存しないで。"
printf '$paimon %s\n/paimon %s\n' "$request" "$request"
```

- [Codex](https://developers.openai.com/codex/skills/) では `$paimon`、[Antigravity](https://antigravity.google/docs/skills/) では `/paimon` で呼び出します。利用中の画面で選択できない場合は、Skill の検出状況と作業ディレクトリを確認してください。
- 続いて「雨具はレインコートに決めた。撮影機材は保留のまま、次の会話のために trip に保存して」と依頼し、別の会話で同じ作業を再開します。新しい会話にも同じプロファイルへのアクセスと CLI の実行権限が必要です。
- 別のプロジェクトで使う場合は、汎用の [SKILL.md](.agents/skills/paimon/SKILL.md)（および内省用の [paimon-dreaming](.agents/skills/paimon-dreaming/SKILL.md)）をそのプロジェクトの `.agents/skills/` に配置します。既存の Skill があれば先に差分を確認します。CLI 更新後は `paimon skill check <配置先>/SKILL.md`（Dreaming 用は末尾に `dreaming` を指定）でバイナリ同梱版との版ずれを検出でき、`paimon skill show` で同梱版を確認できます。プロファイル本体はコピーせず、実行ファイルは PATH に置くか依頼文で指定します。

製品の標準メモリがなくても、選んだ作業を再開できます。標準メモリの内容は手掛かりにとどめ、[情報ごとの根拠](docs/DESIGN.md#クライアントの標準メモリとの共存)で確かめます。世界樹の照会には、別途クライアント側の MCP 接続とプロファイルの接続名が必要です。終了時に会話や作業メモを自動保存することはありません。

## 開発時の検証

```fish
direnv exec . cargo test --locked
direnv exec . cargo fmt --check
direnv exec . cargo clippy --locked --all-targets -- -D warnings
```

テストは一時ディレクトリに架空のプロファイルを作成します。

### Irminsul との結合試験

隣に **Irminsul v0.4.0（スキーマ 5・[Irminsul PR #10](https://github.com/liebe-magi/irminsul/pull/10) 以降）** のソースがある場合は、Paimon のリポジトリ直下から fish で次を実行します。通常の `cargo test` ではこの4件を除外しています（旧スキーマの Irminsul では `temporal_kind`・`topic-rename`・`forget` を用いる試験が通らないため、スキーマ 5 以降のバイナリを前提とします）。

```fish
direnv exec . cargo build --locked --manifest-path ../irminsul/Cargo.toml --target-dir "$PWD/target/irminsul-test"
and env IRMINSUL_BIN="$PWD/target/irminsul-test/debug/irminsul" direnv exec . cargo test --locked --test irminsul -- --ignored
```

ビルド済みの場合は `IRMINSUL_BIN` に実行ファイルの絶対パスを指定して2行目の `env` から実行できます。[結合試験](tests/irminsul.rs)は毎回専用の世界樹を初期化し、複数の stdio 接続での並行記録、売却・色の訂正、単発観測と継続状態の区別、トピック改名と Dreaming、物理削除（`forget`）と残存点検を検証します。個人の DB、クライアントのログイン、外部モデルは不要です。製品ごとの確認範囲は[結合試験の結果](docs/runtime.md#結合試験の結果)に記載しています。

## 引き継ぐもの

目標は、あるクライアントで旅行の準備を始め、翌日に別のクライアントで続きを相談できることです。Paimon は「次は撮影機材を決める」「持ち物の相談では世界樹の `camera-a` を確認する」と引き継ぎます。カメラを今も持っているかは、回答するときに Irminsul（世界樹）で確かめます。前日に別のエージェントが売却を記録していても、同じ参照先を使えます。

- **Paimon** はエージェントごとに、どう振る舞い、何を思い出すかを管理します。
- **Irminsul** は利用者ごとに、経験や判断を出典・時点・訂正履歴とともに保持します。

利用者は手持ちの対応クライアントにこの二つを組み合わせ、自分のエージェントを定義できます。著者の個人設定や専用のリポジトリは必要ありません。Irminsul は単独でも利用できます。

## 設計書

1. [基本設計](docs/DESIGN.md) — 人格、行動方針、個人データの配置と更新者
2. [記憶と内省](docs/memory.md) — 参照条件、想起、作業の引き継ぎ、自然な忘却
3. [導入と検証計画](docs/runtime.md) — 新規作成と既存環境からの移行、MCP 連携、合格条件

このリポジトリには設計書、コード、汎用テンプレート、架空のテストデータを置きます。実際の人格・記憶・会話・接続設定・認証情報は含めません。公開時期とライセンスは未定です。
