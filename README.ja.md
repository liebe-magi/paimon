# P.A.I.M.O.N

[English](README.md) | **日本語**

![P.A.I.M.O.N — ポータブルなエージェントプロファイル ＆ 作業記憶管理 CLI](docs/assets/banner.jpg)

**Personal Agent Interface for Memory Organization and Navigation**

P.A.I.M.O.N（Paimon）は、使うモデルやクライアント（Codex・Claude Code・Antigravity・T3 Code 等）が変わっても、**同じエージェントとして作業を引き継ぐためのプロファイル ＆ 作業記憶管理 CLI** です。エージェントの人格・行動方針・進行中の作業・記憶の索引を、利用者が選んだ 1 つのディレクトリで管理します。

> **現在のステータス**：v0.1.0。Rust 製のローカル CLI、汎用テンプレート、共通 Skill・Dreaming 用 Skill を提供しています。ライセンスは `MIT OR Apache-2.0` です。

---

## 解決したい課題

AI クライアントやモデルを切り替えるたびに、次のような問題が起きます。

- クライアントごとに設定ファイル（`CLAUDE.md` / `AGENTS.md` / `GEMINI.md` 等）が分散し、人格やルールの変更が同期されない
- 会話をまたぐと、進行中だった作業の到達点や未決事項を毎回説明し直す必要がある
- 長期記憶（事実）とエージェント固有の振る舞い・作業状態が混ざり、別エージェント間で整理しにくい

Paimon はエージェント固有の文脈を 1 つのプロファイルディレクトリにまとめ、**どのクライアントにも同じ起動指示と作業の続きを渡せるようにします**。

---

## P.A.I.M.O.N と Irminsul の関係

Paimon は、姉妹プロジェクトの [**Irminsul（世界樹）**](https://github.com/liebe-magi/irminsul) と組み合わせて使うことを想定して設計されています。

```text
クライアント A ─┐
                ├─ 選択したプロファイル ── 人格・行動方針・作業の続き・想起索引
クライアント B ─┘      (P.A.I.M.O.N)
        │
        └─ MCP / リモート CLI ── 個人の世界樹 ── 出典・時点・訂正履歴付きの長期記憶 ＆ Wiki
                           (Irminsul)
```

| プロジェクト | 管理単位 | 担う役割 | 単独利用 |
|---|---|---|---|
| **P.A.I.M.O.N**（本リポジトリ） | エージェントごと | 人格・行動方針、進行中の作業メモ、セッション開始時の記憶索引（第 4 層） | 可能（プロファイル管理・作業引き継ぎ） |
| [**Irminsul**](https://github.com/liebe-magi/irminsul) | 利用者ごと | 事実・出来事・判断理由の長期記憶、訂正履歴、根拠付き Wiki（第 1〜3 層） | **可能** |

たとえば「旅行の準備」を進める場合、**Paimon** が「次は撮影機材を決める」「持ち物の相談では世界樹の `camera-a` を確認する」という**作業の続きと参照条件**を引き継ぎ、カメラを今も持っているかといった**事実の最新状態**は回答時に **Irminsul** で確認します。前日に別のエージェントが売却を記録していても、同じ参照先から最新の結果を得られます。

---

## 主な特徴

- **1 ディレクトリ ＝ 1 プロファイル**：特定の親ディレクトリや Git の有無に依存せず、利用者自身の私有ディレクトリで完結します。
- **共通 `AGENTS.md` の生成と鮮度検査**：`paimon build` で複数クライアント共用の起動指示を生成し、`USER.md` と `MEMORY.md` は絶対パス参照にするため、索引を更新しても再生成が不要です。`--check` で陳腐化も検出できます。
- **楽観ロック付き作業メモ（`working`）**：会話全文を持ち回らず、作業ごとの到達点・未決事項・次の一手だけを版番号付きで安全に引き継ぎます。
- **Dreaming 補助と忘却後の残存点検（`audit`）**：エージェント内省用の排他ロック（TTL・延長付き）と、Irminsul での物理削除（`forget`）後にプロファイル・生成物へ残存がないかを NFKC 正規化で点検する `audit` を備えます。
- **公式 Skill 同梱 ＆ 版ずれ検証**：[共通 Skill](.agents/skills/paimon/SKILL.md) と [Dreaming 用 Skill](.agents/skills/paimon-dreaming/SKILL.md) をバイナリに同梱し、`paimon skill check` でローカル配置との版ずれを検出できます。

---

## プロファイルの構成

`paimon init <path>` で作成されるディレクトリ構成です。

| 相対パス | 役割 | 主な更新者 |
|---|---|---|
| `paimon.toml` | 世界樹の接続方式や MCP 接続名など、プロファイル設定（認証情報は置かない） | 本人 |
| `IDENTITY.md` | エージェントの名前・役割・名乗り方 | 本人 |
| `SOUL.md` | 価値観・対話の姿勢・本人との関わり方 | 本人（内省案は合意後） |
| `AGENTS.md` | 作業手順・確認が必要な操作・記録の扱い | 本人 |
| `USER.md` | 本人の呼び方・関係の前提 | 本人 |
| `MEMORY.md` | 毎回のセッション開始時に読む短い記憶索引（参照条件と行き先） | エージェントが自律更新 |
| `memory/index/` | 必要なときに対象・手順・根拠へ戻るための詳しい参照条件 | エージェント |
| `memory/working/` | 進行中の作業ごとの到達点・未決事項・次の一手 | エージェント |
| `dreaming/reports/`・`proposals/` | 内省結果の記録と、本人へ相談する変更案 | Dreaming 担当 |
| `skills/` | このプロファイル固有の Skill | 本人 |

---

## クイックスタート

macOS / Linux で Nix Flakes と `direnv`（または Rust / `cargo`）を使います。世界樹やクライアント設定なしで架空のプロファイルを試せます（コマンド例は `fish` で検証しています）。

```fish
direnv allow .
direnv exec . cargo build --locked

set work (mktemp -d)
set agent "$work/guide"
target/debug/paimon init "$agent"
target/debug/paimon --dir "$agent" check
target/debug/paimon --dir "$agent" context
```

現状の追跡には対象 UUID、手順にはページ UUID、特定の説明には節 UUID、当時の根拠には記録 UUID を使います。[索引の書き方](docs/memory.md)も参照してください。

作成された `$agent/IDENTITY.md` に架空の名前と役割を、`$agent/MEMORY.md` に「撮影機材の相談では世界樹のトピック `camera-a` を確認する」と書いてから `context` を再実行すると、組み立てられた開始文脈を Markdown で確認できます（出力には私的な内容が含まれるため共有先に注意してください）。

---

## 詳しい使い方

### 主な CLI コマンド

`--dir` を省略するとカレントディレクトリを対象にします。

| コマンド | 動作 |
|---|---|
| `paimon init <path>` | 新規ディレクトリまたは空ディレクトリにプロファイルを初期化する（既存項目があれば停止） |
| `paimon [--dir <path>] check [--output <file>]` | TOML・基本 Markdown 5 ファイル・必須ディレクトリを検査する。`--output` 指定時は生成済み `AGENTS.md` の鮮度も検査 |
| `paimon [--dir <path>] build [--output <file>] [--check]` | 共通の起動指示（`AGENTS.md`）を生成する。`--check` で書き換えずに再生成要否を検査 |
| `paimon [--dir <path>] context [--working <name>]` | 基本文脈に指定した作業メモだけを添えて出力する（世界樹には接続しない） |
| `paimon [--dir <path>] working list` | 作業メモ名を 1 行ずつ表示する |
| `paimon [--dir <path>] working show <name> [--with-revision]` | 作業メモ本文を表示する（`--with-revision` で先頭に版を付与） |
| `paimon [--dir <path>] working save <name> [--if-match <rev>]` | 標準入力から作業メモを新規作成・更新する（更新時は読んだ版が必須） |
| `paimon [--dir <path>] working remove <name> --if-match <rev>` | 版が一致する場合のみ完了済み作業メモを削除する |
| `paimon [--dir <path>] dreaming lock [--ttl <s>]` / `renew <token>` / `unlock <token \| --force>` | エージェント側の Dreaming 用任意協力ロック（60〜604800 秒、既定 1800 秒）を取得・延長・解放する |
| `paimon [--dir <path>] audit [--forget-preview] [<term>...] [--output <file>]` | 世界樹での忘却（物理削除）後に、プロファイル全体と生成物の残存箇所を NFKC＋小文字化で点検する（本文・検索語は出力しない） |
| `paimon skill show [paimon \| dreaming] [--with-revision]` | バイナリ同梱の公式 Skill を表示する（`--with-revision` で先頭に SHA-256 を付与） |
| `paimon skill check <file> [paimon \| dreaming]` | ローカル配置した Skill がバイナリ同梱版と一致するか検証する |

### 共通の `AGENTS.md` を生成・更新する

```fish
target/debug/paimon --dir "$agent" build
target/debug/paimon --dir "$agent" build --output "$work/AGENTS.md"
```

- **生成物の特徴**：`IDENTITY.md`・`SOUL.md`・`AGENTS.md` と「毎回の最初の応答前に最新の `MEMORY.md` を読む」指示を含みます。`USER.md` と `MEMORY.md` は絶対パス参照のため、索引を更新しても再生成は不要です。
- **導入**：生成物はプロファイル外の私有ディレクトリに置き、Codex（`~/.codex/AGENTS.md`）・Claude Code（`~/.claude/CLAUDE.md`）・Antigravity（`~/.gemini/GEMINI.md`）等のグローバル指示先からシンボリックリンク等で参照します（CLI はクライアント設定を直接変更しません）。
- **更新と陳腐化検査**：`IDENTITY.md` / `SOUL.md` / `AGENTS.md` / `paimon.toml` の接続名を変更したら同じ `build --output` を再実行します。最新かどうかは `build --output <file> --check` または `check --output <file>` で確認できます。手書きファイル・編集済み生成物・別プロファイルの生成物・リンクは上書きせず保護します。

### 作業を引き継ぐ（`working`）

作業名は拡張子なしで指定します。

```fish
printf '%s\n' '# 旅行の準備' '- 済　行程の候補を比較した。' \
    '- 未決　持参する撮影機材。' '- 次　世界樹の camera-a で所有状況を確認する。' \
    | target/debug/paimon --dir "$agent" working save trip
target/debug/paimon --dir "$agent" working list
target/debug/paimon --dir "$agent" context --working trip
```

更新時は読んだ版を `--if-match` に渡して競合を防ぎます。

```fish
set snapshot (target/debug/paimon --dir "$agent" working show trip --with-revision)
printf '%s\n' $snapshot[2..-1]
printf '%s\n' '# 旅行の準備' '- 済　行程の候補と機材の重さを比較した。' \
    '- 未決　持参する撮影機材。' '- 次　camera-a の所有状況を確認する。' \
    | target/debug/paimon --dir "$agent" working save trip --if-match "$snapshot[1]"
```

### クライアントから Skill を使う

このリポジトリを作業対象として開いた状態で、次の例のように Skill を呼び出してプロファイルの作業を再開できます。

```fish
set request "CLI は「$PWD/target/debug/paimon」。プロファイル「$agent」の trip を再開し、未決事項と次の一手を教えて。今回は保存しないで。"
printf '$paimon %s\n/paimon %s\n' "$request" "$request"
```

- [Codex](https://developers.openai.com/codex/skills/) では `$paimon`、[Antigravity](https://antigravity.google/docs/skills/) では `/paimon` で呼び出します。
- MCP を使えない環境では、`paimon.toml` の `[irminsul]` に `transport = "remote"` を指定し、`irminsul remote` CLI で接続します（[準備と設定](docs/runtime.md#mcp-を使えない環境)）。
- 別プロジェクトで使う場合は、汎用の [SKILL.md](.agents/skills/paimon/SKILL.md)（および内省用の [paimon-dreaming](.agents/skills/paimon-dreaming/SKILL.md)）をそのプロジェクトの `.agents/skills/` に配置します。CLI 更新後は `paimon skill check <配置先>/SKILL.md`（Dreaming 用は末尾に `dreaming`）で版ずれを確認できます。

### クライアント標準メモリとの共存・分離

> **重要**：Paimon でプロファイルを切り替えても、クライアント製品（Codex・Antigravity・T3 Code 等）が独自に持つ標準メモリや会話履歴の分離はクライアント設定に依存し、Paimon CLI からは強制変更できません。
>
> - 別プロファイルや旧セッションの記憶分離が必須な用途では、**新規会話**を使うことに加え、**クライアント側の標準メモリを無効化することを既定の推奨**とします（有効のままの併用はクライアント側の入力組み立てによる漏洩リスクが残る例外扱いです）。
> - 標準メモリから古い手掛かりが出た場合でも、**事実・所有状況・判断理由の根拠は世界樹（Irminsul）の現行記録と出典**、**人格・行動原則・承認条件の根拠は選択したプロファイル**を優先します。
> - クライアント別の確認手順は[導入・分離チェックリスト](docs/runtime.md#クライアント別の導入・分離チェックリスト)を参照してください。

---

## 設計書

1. [基本設計（docs/DESIGN.md）](docs/DESIGN.md) — 人格、行動方針、個人データの配置と更新者
2. [記憶と内省（docs/memory.md）](docs/memory.md) — 参照条件、想起、作業の引き継ぎ、Dreaming、忘却時の残存点検
3. [導入と検証計画（docs/runtime.md）](docs/runtime.md) — 新規作成・既存環境からの移行、クライアント分離チェックリスト、結合試験の結果

---

## 開発とテスト

開発中の変更は `develop` に push し、まとめて `main` へのプルリクエストでレビューとテストを行います。

テストは一時ディレクトリに架空のプロファイルを作成して実行します。

```fish
direnv allow .
direnv exec . cargo test --locked
direnv exec . cargo fmt --check
direnv exec . cargo clippy --locked --all-targets -- -D warnings
```

プロファイルを移動した場合は `build --output <file> --previous-profile <移動前の絶対パス>` で既存の生成先を引き継げます。忘却前のプレビューを残存点検に使う手順は[実行方式](docs/runtime.md)を参照してください。

### Irminsul との結合試験

GitHub Actions ではワークフローに固定した Irminsul のコミットを使い、結合試験を含む全件を実行します。

隣に **Irminsul（Phase 5 の参照先解決に対応したスキーマ 9 以降）** のソースがある場合は、Paimon のリポジトリ直下から実行できます（通常の `cargo test` では外部バイナリが不要なテストだけを実行します）。

```fish
direnv exec . cargo build --locked --manifest-path ../irminsul/Cargo.toml --target-dir "$PWD/target/irminsul-test"
and env IRMINSUL_BIN="$PWD/target/irminsul-test/debug/irminsul" direnv exec . cargo test --locked --test irminsul -- --ignored
```

ビルド済みの場合は `IRMINSUL_BIN` に実行ファイルの絶対パスを指定して 2 行目から実行できます。[結合試験](tests/irminsul.rs)は毎回専用の世界樹を初期化し、複数 stdio 接続の並行記録、売却・色の訂正、単発観測と継続状態の区別、トピック・対象の改名、ページ分割・節の移動と Dreaming、物理削除（`forget`）と残存点検を検証します（[結合試験の結果](docs/runtime.md#結合試験の結果)）。

---

## リポジトリの範囲

このリポジトリには設計書、コード、汎用テンプレート、架空のテストデータを置きます。実際の人格・記憶・会話・接続設定・認証情報は含めません。

## ライセンス

次のいずれかのライセンスを選択して利用できます。

- [MIT License](LICENSE-MIT)
- [Apache License, Version 2.0](LICENSE-APACHE)

明示的な別段の定めがない限り、本リポジトリへのコントリビューションも上記のデュアルライセンス（`MIT OR Apache-2.0`）の下で提供されるものとします。
