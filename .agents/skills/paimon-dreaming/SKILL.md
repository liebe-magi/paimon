---
name: paimon-dreaming
description: P.A.I.M.O.N プロファイルの Dreaming（内省・索引の棚卸し・完了した作業メモの整理・人格や行動原則の変更提案作成）を行うときに使う。世界樹の正本・Wiki の整理（irminsul-dreaming）や通常の作業再開だけでは起動しない。
---

# Paimon の Dreaming（内省と索引の棚卸し）

Paimon の Dreaming は、選択したプロファイル自身の記憶索引・作業メモ・振る舞いを振り返って整理する作業。世界樹（Irminsul）の知識統合・Wiki 公開は世界樹側の Dreaming（`irminsul-dreaming`）に任せ、ここでは世界樹の撤回・物理削除を呼び出さない。

## 1. 開始前の確認と排他

1. 対象プロファイルを `paimon --dir "$profile" check` で検査する。出力済みの共通 `AGENTS.md` がある場合は `paimon --dir "$profile" build --output "$agents_out" --check` で陳腐化がないかも確認する。
2. `paimon --dir "$profile" dreaming lock` を実行し、返されたトークンを保持する（有効期間は 60〜604800 秒、既定 1800 秒。長時間になる場合は開始時に `--ttl` を指定するか、途中で `paimon --dir "$profile" dreaming renew "$token"` で延長する）。このロックは同一端末内の Dreaming 同士の任意協力ロックであり、通常セッションの直接編集は防がない。別の有効な Dreaming が実行中なら上書きせず停止する。`renew` や `unlock` で競合エラーが出た場合はロックを失っているため、再取得せず状態を確認する。
3. 棚卸しの対象を把握する：`MEMORY.md`、`memory/index/` 配下、`paimon --dir "$profile" working list`、`dreaming/reports/`、`dreaming/proposals/`。作業メモを読むときは `paimon --dir "$profile" working show "$name" --with-revision` で版を一緒に取得する。

## 2. 索引と参照先の棚卸し

プロファイルの `paimon.toml` で指定された世界樹の接続方式を使って参照先を照合する。MCP（`transport` の省略時）なら `connection` の接続と公式 `irminsul` Skill、`transport = "remote"` なら `irminsul remote` CLI と公式 `irminsul-remote` Skill に従う。以下のツール名は MCP のもの。リモート CLI では `memory_get` を `inspect`、`memory_get_many` を `inspect-many`、`memory_search` を `search` に読み替え、一括取得は配備先が対応する場合に使う。別の接続方式には切り替えない。世界樹の接続が未指定または利用不能な場合は、ローカルで可能な作業メモ整理・報告作成だけを行い、確認不能な参照先を推測で書き換えない。

- **現行・改名の確認**　索引（`MEMORY.md`・`memory/index/`）や作業メモに記載された対象・ページ・節・記録の UUID やトピック名を `memory_get`（複数のキーがありツール一覧にあれば `memory_get_many`、必要なら `memory_search`）で確認する。世界樹側でトピックが改名され旧スラッグが別名として残っている場合は、一意に確認した新しいスラッグへ索引を更新する。対象の統合や節の移動では元の UUID を維持する。分割時は `redirect_targets` を比較し、参照条件と対応が確認できるまで書き換えない。一括取得済みの `next_key` は結果一覧で引き、`reference.current_ids` の未取得候補だけを照会し、当時の根拠への参照は保持する。
- **単発観測と継続状態の区別**　`temporal_kind` が `occurrence`（`status` が `occurred`）の記録は一時点の出来事・観測であり、現在の継続状態として索引や作業メモに固定しない。
- **自然な忘却と再配置**　通常セッションで自律追加された項目も含め、毎回必要な参照だけを `MEMORY.md` に残し、特定話題のときだけ使う参照は `memory/index/` へ移す。不要になった参照や撤回済み・期間終了で現行の参照意義がなくなった項目は、根拠を確認したうえで索引から外す（世界樹の記録自体は消さない）。
- **参照先が空の場合**　索引のトピックや ID が空を返した場合、誤記・改名・撤回・物理削除のどれかを検索や履歴で確認できる範囲で確かめ、判断できなければ保留として報告に残す。

## 3. 作業メモの整理（通常セッションとの競合防止）

- 完了した作業メモや更新が必要なメモは、必ず手順1で取得した版を使って `paimon --dir "$profile" working save "$name" --if-match "$revision"` または `paimon --dir "$profile" working remove "$name" --if-match "$revision"` で更新・削除する。
- 競合エラー（通常セッションがその間に更新した）が出た場合は、版を差し替えて再送せず、`working show "$name" --with-revision` で最新内容を読み直して判断する。
- 完了した作業メモから他エージェントとも共有すべき根拠明確な本人の事実・決定が見つかった場合は、世界樹に未反映かを `memory_get` / `memory_search` で確認し、機密・非公開指定に該当しない範囲であれば接続方式に対応する公式 Skill に従って記録して報告に残す（判断が分かれる内容や共有範囲が不明なものは提案に残して本人へ確認する）。

## 4. 内省と変更提案（未承認提案の分離）

- 作業の教訓から参照条件を改善できる場合は `MEMORY.md` や `memory/index/` に反映する。「本人の好み」などの推測は確定記録にしない。
- **人格・行動原則（`IDENTITY.md`・`SOUL.md`・`AGENTS.md`）の変更は直接書き換えない。** 根拠・変更前後の差分・理由を `dreaming/proposals/` 配下に独立した Markdown ファイルとして保存し、本人の明示的な合意を待つ。未承認の提案は `context` や `build` の文脈に含まれない。

## 5. 忘却（物理削除）と連動した残存点検

世界樹側で本人の承認に基づく物理削除（事前に `irminsul backup` と `--dry-run` を確認したうえでの `irminsul forget --reason <理由> --yes`）に伴う点検では、事前に受け取った `forget --dry-run --audit-terms` の JSON があれば `paimon audit --forget-preview` へ標準入力で渡す。JSON の関連語は私有情報として扱う。次の手順で指定語の点検と整理を行う。

1. `paimon --dir "$profile" audit <トピック名> <記録ID> ... [--output "$agents_out"]` で、プロファイル全体と生成物に残存する参照先・関連記述を特定する。**トピック改名済みの場合は、新スラッグに加えて旧スラッグや別名、関連語も併せて渡す。語句が改行で分断されている可能性がある場合は、構成する単語を別々の検索語として渡す。** UUID はハイフンあり・なしの両方を点検する。名前が一致したパスは伏字で出るため、該当する保存先をローカルで確認する。
2. 該当する索引・作業メモ・内省記録から関連記述を除去する（作業メモは `--if-match` を使用。基本ファイルに変更があれば `paimon build --output` で再生成する）。非 UTF-8 ファイルやリンク等の未点検項目が出た場合は、削除対象が含まれないか確認する。
3. 再度 `paimon audit` を実行し、指定語の一致の有無と、未点検項目を確認する。別表現の点検には必要な語を補う。
4. 完了報告では、プロファイルの私有 Git 履歴、クライアントの標準メモリ・会話履歴、世界樹側の既存バックアップ・原本までは自動削除されない旨を必ず明記する。

## 6. 報告とロック解除

1. 確認した範囲、更新・削除した索引や作業メモ、作成した提案ファイル、保留事項を `dreaming/reports/` に記録する（削除済み情報の本文を報告に転記しない）。
2. `paimon --dir "$profile" check`（必要なら `--output` 付き）でプロファイルに不備がないことを再確認する。
3. 最後に `paimon --dir "$profile" dreaming unlock "$token"` を実行してロックを解放する。
