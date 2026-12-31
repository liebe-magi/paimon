//! 実際の Irminsul を別プロセスで起動し、クライアントの立場で引き継ぎを検証する。
mod common;

use common::{failure, success};
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{BufRead, BufReader, Write},
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Child, ChildStdout, Command, Stdio},
};

fn irminsul() -> Command {
    Command::new(
        env::var_os("IRMINSUL_BIN").expect("IRMINSUL_BIN に実行ファイルを指定してください"),
    )
}

fn with_input(command: &mut Command, input: &str) -> String {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success(), "{command:?}: {result:?}");
    String::from_utf8(result.stdout).unwrap()
}

struct Client {
    child: Child,
    output: BufReader<ChildStdout>,
    id: u32,
}

impl Client {
    fn connect(tree: &Path) -> Self {
        let mut child = irminsul()
            .arg("--stdio")
            .arg(tree)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let mut client = Self {
            child,
            output,
            id: 0,
        };
        let init = client.request(
            "initialize",
            json!({
                "protocolVersion":"2025-06-18", "capabilities":{},
                "clientInfo":{"name":"paimon-test","version":"1"}
            }),
        );
        assert!(init["capabilities"]["tools"].is_object());
        client.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
        client
    }

    fn send(&mut self, msg: Value) {
        writeln!(self.child.stdin.as_mut().unwrap(), "{msg}").unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        self.send(json!({"jsonrpc":"2.0","id":self.id,"method":method,"params":params}));
        for line in (&mut self.output).lines() {
            let mut response: Value = serde_json::from_str(&line.unwrap()).unwrap();
            if response.get("id").is_none() && response.get("method").is_some() {
                continue;
            }
            assert_eq!(response["id"], self.id);
            assert!(response.get("error").is_none(), "{method}: {response}");
            return response["result"].take();
        }
        panic!("{method}: MCP connection closed");
    }

    fn call(&mut self, name: &str, arguments: Value) -> Value {
        let mut result = self.request("tools/call", json!({"name": name, "arguments": arguments}));
        assert_eq!(result["isError"], false, "{name}: {result}");
        assert!(result["structuredContent"].is_object(), "{result}");
        result["structuredContent"].take()
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.wait();
    }
}

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn init_tree(tree: &Path) -> String {
    let host = Command::new("hostname").output().unwrap();
    assert!(host.status.success());
    let host = String::from_utf8(host.stdout).unwrap();
    let init = irminsul()
        .arg("init")
        .arg(tree)
        .arg(host.trim())
        .output()
        .unwrap();
    assert!(init.status.success(), "{init:?}");
    host.trim().to_owned()
}

fn init_profile(root: &Path, name: &str, role: &str) {
    success(root, &["init", name]);
    let profile = root.join(name);
    fs::write(
        profile.join("paimon.toml"),
        "schema_version = 1\n[irminsul]\nconnection = 'paimon-test'\n",
    )
    .unwrap();
    fs::write(profile.join("IDENTITY.md"), role).unwrap();
}

#[test]
#[ignore = "IRMINSUL_BIN に Irminsul の実行ファイルが必要（README.md 参照）"]
fn resume_after_sale_on_another_connection() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let tree = root.join("tree");
    let host = init_tree(&tree);
    let guide = root.join("guide");
    let other = root.join("other");
    let topic = "camera-a";
    init_profile(root, "guide", "旅行担当");
    init_profile(root, "other", "機材担当");
    let index = guide.join("MEMORY.md");
    fs::write(
        &index,
        format!("撮影機材を選ぶときは世界樹の {topic} を確認する。"),
    )
    .unwrap();
    let mut a = Client::connect(&tree);
    let created = a.call("memory_record", json!({
        "request_id":"279ad6c9-dc7f-4287-ab80-eccf31d4d033", "topic":topic,
        "valid_from":"2025-04-01T00:00:00Z",
        "fact":{"text":"カメラを所有中","source":{"kind":"statement","reference":"架空の購入申告"}}
    }));
    // 古い所有情報を引用した Wiki を試験用に用意する。日常の照会・更新は MCP のみ。
    with_input(
        irminsul().arg("--dir").arg(&tree).arg("wiki-publish"),
        &json!({
            "topic":topic,"markdown":"# 旅行機材\nカメラを所有中",
            "sources":[{"id":created["id"],"version":created["version"]}]
        })
        .to_string(),
    );
    assert_eq!(
        a.call("memory_get", json!({"key":topic}))["wiki"][0]["state"],
        "current"
    );

    let revision = with_input(
        Command::new(env!("CARGO_BIN_EXE_paimon"))
            .current_dir(&guide)
            .args(["working", "save", "trip"]),
        "済　行程の比較\n未決　持参する撮影機材\n次　所有状況を確認する\n",
    );
    let resume = || success(&guide, &["context", "--working", "trip"]);
    let before = resume();
    assert!(before.contains("旅行担当") && before.contains("未決　持参する撮影機材"));
    assert!(before.contains(topic) && before.contains("`paimon-test`"));
    assert!(before.contains(revision.trim()) && !before.contains("所有中"));
    drop(a);

    let context = success(&other, &["context"]);
    assert!(context.contains("機材担当") && context.contains("`paimon-test`"));
    assert!(!context.contains("旅行担当") && !context.contains(topic));
    failure(&other, &["context", "--working", "trip"]);
    let mut b = Client::connect(&tree);
    let found = b.call("memory_search", json!({"query":"カメラ"}));
    let old = &found["records"][0];
    assert_eq!(old["id"], created["id"]);
    let sale = b.call(
        "memory_correct",
        json!({
            "request_id":"ddc91485-9ef7-4c28-91ee-94d1170422a9",
            "id":old["id"],"version":old["version"],"reason":"本人の申告に基づく所有期間の終了",
            "revision":{"change":{"at":"2025-06-01T00:00:00Z","replacement":{
                "text":"カメラを売却済み","source":{"kind":"statement","reference":"架空の売却申告"}
            }}}
        }),
    );
    assert_eq!(sale["old"]["status"], "ended");
    drop(b);

    // 接続不能でもローカルの作業は再開できる。照会成功時の該当なしとは区別する。
    let unavailable = root.join("unconfigured");
    fs::create_dir(&unavailable).unwrap();
    let failed = irminsul()
        .arg("--stdio")
        .arg(&unavailable)
        .output()
        .unwrap();
    assert!(!failed.status.success());
    assert_eq!(resume(), before);
    let mut resumed = Client::connect(&tree);
    let empty = resumed.call("memory_search", json!({"query":"双眼鏡"}));
    assert_eq!(empty["records"], json!([]));
    assert_eq!(empty["wiki"], json!([]));

    let now = resumed.call("memory_get", json!({"key":topic}));
    assert_eq!(now["records"].as_array().unwrap().len(), 1);
    let current = &now["records"][0];
    assert_eq!(current["id"], sale["new"]["id"]);
    assert_eq!(current["fact"]["text"], "カメラを売却済み");
    assert_eq!(current["fact"]["source"]["reference"], "架空の売却申告");
    assert_eq!(current["recorded_by"], host);
    let page = &now["wiki"][0];
    assert_eq!(page["state"], "stale");
    assert!(page.get("markdown").is_none());
    assert_eq!(page["unreflected"][0]["id"], current["id"]);

    let past = resumed.call(
        "memory_get",
        json!({"key":topic,"at":"2025-05-01T00:00:00Z"}),
    );
    assert_eq!(past["records"][0]["id"], created["id"]);
    assert_eq!(past["records"][0]["time_match"], "interval");
    let history = resumed.call("memory_get", json!({"key":topic,"history":true}));
    assert_eq!(history["records"][0]["revisions"][0]["kind"], "change");
    assert_eq!(history["records"][1]["previous_id"], created["id"]);

    // 自然な忘却で索引から外しても、世界樹では再発見できる。
    fs::write(index, "").unwrap();
    assert!(!resume().contains(topic));
    let rediscovered = resumed.call("memory_search", json!({"query":"カメラ"}));
    assert_eq!(rediscovered["records"][0]["id"], current["id"]);
}

#[test]
#[ignore = "IRMINSUL_BIN に Irminsul の実行ファイルが必要（README.md 参照）"]
fn correction_keeps_the_original_reference_for_history_only() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let tree = root.join("tree");
    init_tree(&tree);
    init_profile(root, "guide", "旅行担当");
    let guide = root.join("guide");
    let mut a = Client::connect(&tree);
    let original = a.call(
        "memory_record",
        json!({
            "request_id":"577974d4-41cc-4fa6-886b-c63469c75fb3","topic":"camera-a",
            "valid_from":"2025-04-01T00:00:00Z",
            "fact":{"text":"白色","source":{"kind":"statement","reference":"架空の初回申告"}}
        }),
    );
    let id = original["id"].as_str().unwrap();
    fs::write(
        guide.join("MEMORY.md"),
        format!("色は camera-a、申告の経緯は記録 {id} で確認する。"),
    )
    .unwrap();
    let before = success(&guide, &["context"]);
    assert!(before.contains(id) && before.contains("camera-a"));

    let mut b = Client::connect(&tree);
    let correction = b.call(
        "memory_correct",
        json!({
            "request_id":"3cda1f60-9306-442a-bc93-74b73945c2e0",
            "id":id,"version":original["version"],"reason":"色の言い間違い",
            "revision":{"correct":{"replacement":{
                "text":"銀色","source":{"kind":"statement","reference":"架空の訂正申告"}
            }}}
        }),
    );
    assert_eq!(correction["old"]["status"], "withdrawn");
    assert_eq!(success(&guide, &["context"]), before);
    let old = a.call("memory_get", json!({"key":id}));
    assert_eq!(old["records"], json!([]));
    for query in [
        json!({"key":"camera-a"}),
        json!({"key":"camera-a","at":"2025-05-01T00:00:00Z"}),
    ] {
        let result = a.call("memory_get", query);
        let records = result["records"].as_array().unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0]["id"], correction["new"]["id"]);
        assert_eq!(records[0]["fact"]["text"], "銀色");
    }
    let history = a.call("memory_get", json!({"key":id,"history":true}));
    assert_eq!(history["records"][0]["fact"]["text"], "白色");
    assert_eq!(history["records"][0]["revisions"][0]["kind"], "correct");
    assert_eq!(history["records"][1]["id"], correction["new"]["id"]);
}

#[test]
#[ignore = "IRMINSUL_BIN に Irminsul の実行ファイルが必要（README.md 参照）"]
fn concurrent_access_occurrences_and_topic_rename_with_dreaming() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let tree = root.join("tree");
    init_tree(&tree);
    init_profile(root, "guide", "旅行担当");
    let guide = root.join("guide");

    // 1. 複数の stdio プロセスから同時に記録しても WAL + busy_timeout で失敗しない。
    std::thread::scope(|scope| {
        let workers: Vec<_> = [
            (
                "9f9982c0-1f8e-456d-a086-c55a0e9a4801",
                "trip-log-1",
                "並列記録1",
            ),
            (
                "9f9982c0-1f8e-456d-a086-c55a0e9a4802",
                "trip-log-2",
                "並列記録2",
            ),
            (
                "9f9982c0-1f8e-456d-a086-c55a0e9a4803",
                "trip-log-3",
                "並列記録3",
            ),
        ]
        .into_iter()
        .map(|(req_id, topic, text)| {
            let tree = &tree;
            scope.spawn(move || {
                let mut client = Client::connect(tree);
                client.call(
                    "memory_record",
                    json!({
                        "request_id": req_id,
                        "topic": topic,
                        "valid_from": "2025-04-01T00:00:00Z",
                        "fact": {"text": text, "source": {"kind": "statement", "reference": "並列試験"}}
                    }),
                )
            })
        })
        .collect();
        for worker in workers {
            let saved = worker.join().unwrap();
            assert_eq!(saved["status"], "current");
        }
    });

    // 2. 継続状態と単発観測を同じトピックに記録し、通常照会・時点照会の両方で区別できる。
    let mut client = Client::connect(&tree);
    let state_rec = client.call(
        "memory_record",
        json!({
            "request_id": "2c8d17f0-5a57-46c2-a4f1-1c0ef7360101",
            "topic": "camera-a",
            "valid_from": "2025-04-12T14:00:00+09:00",
            "fact": {"text": "カメラAを所有中", "source": {"kind": "statement", "reference": "架空の所有申告"}}
        }),
    );
    assert_eq!(state_rec["status"], "current");
    assert_eq!(state_rec["temporal_kind"], "interval");

    let obs_rec = client.call(
        "memory_record",
        json!({
            "request_id": "2c8d17f0-5a57-46c2-a4f1-1c0ef7360102",
            "topic": "camera-a",
            "fact": {
                "text": "カメラAを北棟の棚で確認",
                "occurred_at": "2025-05-03T12:00:00+09:00",
                "source": {"kind": "observation", "reference": "架空の目視記録"}
            }
        }),
    );
    assert_eq!(obs_rec["status"], "occurred");
    assert_eq!(obs_rec["temporal_kind"], "occurrence");

    let usual = client.call("memory_get", json!({"key": "camera-a"}));
    let recs = usual["records"].as_array().unwrap();
    assert_eq!(recs.len(), 2);
    let found_state = recs.iter().find(|r| r["id"] == state_rec["id"]).unwrap();
    let found_obs = recs.iter().find(|r| r["id"] == obs_rec["id"]).unwrap();
    assert_eq!(found_state["status"], "current");
    assert_eq!(found_state["temporal_kind"], "interval");
    assert_eq!(found_obs["status"], "occurred");
    assert_eq!(found_obs["temporal_kind"], "occurrence");

    let exact_at = client.call(
        "memory_get",
        json!({"key": "camera-a", "at": "2025-05-03T12:00:00+09:00"}),
    );
    assert_eq!(exact_at["records"].as_array().unwrap().len(), 2);
    let after_at = client.call(
        "memory_get",
        json!({"key": "camera-a", "at": "2025-05-03T12:00:01+09:00"}),
    );
    assert_eq!(after_at["records"].as_array().unwrap().len(), 1);
    assert_eq!(after_at["records"][0]["id"], state_rec["id"]);

    // 3. トピック改名後も旧スラッグの索引から照会でき、Dreaming で索引更新・作業メモ整理・未承認提案分離ができる。
    with_input(
        irminsul().arg("--dir").arg(&tree).arg("wiki-publish"),
        &json!({
            "topic": "camera-a",
            "markdown": "# カメラA\n所有中。5月3日正午に北棟で確認。",
            "sources": [
                {"id": state_rec["id"], "version": 1},
                {"id": obs_rec["id"], "version": 1}
            ]
        })
        .to_string(),
    );
    fs::write(guide.join("MEMORY.md"), "機材は camera-a を確認する。\n").unwrap();
    let trip_rev = with_input(
        Command::new(env!("CARGO_BIN_EXE_paimon"))
            .current_dir(&guide)
            .args(["working", "save", "trip"]),
        "# 旅行の準備\n- 済　camera-a の確認完了\n",
    );
    let trip_rev = trip_rev.trim().to_owned();

    let renamed = irminsul()
        .arg("--dir")
        .arg(&tree)
        .args(["topic-rename", "camera-a", "mirrorless-a"])
        .output()
        .unwrap();
    assert!(renamed.status.success(), "{renamed:?}");

    // 旧スラッグ（別名維持）で再開・照会すると新トピックの記録と移動済み Wiki を取得できる。
    let via_old = client.call("memory_get", json!({"key": "camera-a"}));
    assert_eq!(via_old["records"][0]["topic"], "mirrorless-a");
    assert_eq!(via_old["wiki"][0]["topic"], "mirrorless-a");
    assert_eq!(via_old["wiki"][0]["state"], "current");

    // Paimon 側の Dreaming で排他ロック・索引更新・完了メモ削除・未承認提案の作成を行う。
    let lock_token = success(&guide, &["dreaming", "lock"]);
    let lock_token = lock_token.trim().to_owned();
    failure(&guide, &["dreaming", "lock"]);

    fs::write(
        guide.join("MEMORY.md"),
        "機材は mirrorless-a を確認する。\n",
    )
    .unwrap();
    success(
        &guide,
        &["working", "remove", "trip", "--if-match", &trip_rev],
    );
    fs::write(
        guide.join("dreaming/proposals/soul.md"),
        "未承認の人格変更提案",
    )
    .unwrap();
    fs::write(
        guide.join("dreaming/reports/2026-12-20.md"),
        "camera-a を mirrorless-a に更新し、完了した trip を削除した。\n",
    )
    .unwrap();
    success(&guide, &["dreaming", "unlock", &lock_token]);

    let resumed = success(&guide, &["context"]);
    assert!(resumed.contains("mirrorless-a"));
    assert!(!resumed.contains("未承認の人格変更提案"));
    assert_eq!(success(&guide, &["working", "list"]), "");
}

#[test]
#[ignore = "IRMINSUL_BIN に Irminsul の実行ファイルが必要（README.md 参照）"]
fn forget_and_profile_audit_prevent_restoring_deleted_memories() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let tree = root.join("tree");
    init_tree(&tree);
    init_profile(root, "guide", "旅行担当");
    let guide = root.join("guide");

    let mut client = Client::connect(&tree);
    let saved = client.call(
        "memory_record",
        json!({
            "request_id": "4e69a120-25a1-4b23-8d91-7aa480000101",
            "topic": "secret-item",
            "valid_from": "2025-04-01T00:00:00Z",
            "fact": {"text": "合言葉は夜明けの星", "source": {"kind": "statement", "reference": "架空の秘密申告"}}
        }),
    );
    let mem_id = saved["id"].as_str().unwrap().to_owned();
    with_input(
        irminsul().arg("--dir").arg(&tree).arg("wiki-publish"),
        &json!({
            "topic": "secret-item",
            "markdown": "# 秘密項目\n合言葉は夜明けの星",
            "sources": [{"id": mem_id, "version": 1}]
        })
        .to_string(),
    );

    fs::write(
        guide.join("MEMORY.md"),
        format!("秘密の確認は secret-item（{mem_id}）を見る。\n"),
    )
    .unwrap();
    fs::write(
        guide.join("memory/index/secret.md"),
        "詳細参照: secret-item\n",
    )
    .unwrap();
    let rev = with_input(
        Command::new(env!("CARGO_BIN_EXE_paimon"))
            .current_dir(&guide)
            .args(["working", "save", "trip"]),
        "# 確認メモ\n- 未決　secret-item（夜明けの星）をどうするか\n",
    );
    let rev = rev.trim().to_owned();
    success(root, &["--dir", "guide", "build", "--output", "AGENTS.md"]);

    // 世界樹側で物理削除（明示的な忘却）を実行する。
    let forgot = irminsul()
        .arg("--dir")
        .arg(&tree)
        .args([
            "forget",
            &mem_id,
            "--chain",
            "--reason",
            "本人の明示的な忘却依頼",
            "--yes",
        ])
        .output()
        .unwrap();
    assert!(forgot.status.success(), "{forgot:?}");
    let forgot_json: Value = serde_json::from_slice(&forgot.stdout).unwrap();
    assert_eq!(forgot_json["forgotten_ids"], json!([mem_id]));

    // 世界樹の通常照会・履歴照会とも空になり、同内容の再登録は forgotten_claim で拒否される。
    for query in [
        json!({"key": "secret-item"}),
        json!({"key": "secret-item", "history": true}),
        json!({"key": mem_id, "history": true}),
    ] {
        let got = client.call("memory_get", query);
        assert_eq!(got["records"], json!([]));
    }
    let searched = client.call(
        "memory_search",
        json!({"query": "夜明けの星", "history": true}),
    );
    assert_eq!(searched["records"], json!([]));

    let reimport = client.request(
        "tools/call",
        json!({
            "name": "memory_record",
            "arguments": {
                "request_id": "4e69a120-25a1-4b23-8d91-7aa480000102",
                "topic": "secret-item",
                "valid_from": "2025-04-01T00:00:00Z",
                "fact": {"text": "合言葉は夜明けの星", "source": {"kind": "statement", "reference": "再取込試験"}}
            }
        }),
    );
    assert_eq!(reimport["isError"], true);
    assert_eq!(reimport["structuredContent"]["error"], "forgotten_claim");

    // プロファイル側の残存点検で索引・詳細索引・作業メモに残った参照を検出し、本文は漏らさない。
    let audit_err = failure(
        root,
        &[
            "--dir",
            "guide",
            "audit",
            "secret-item",
            &mem_id,
            "--output",
            "AGENTS.md",
        ],
    );
    assert!(audit_err.contains("MEMORY.md:1"));
    assert!(audit_err.contains("memory/index/secret.md:1"));
    assert!(audit_err.contains("memory/working/trip.md:2"));
    assert!(!audit_err.contains("夜明けの星"));
    assert!(!audit_err.contains("secret-item"));
    assert!(!audit_err.contains(&mem_id));

    // 残存を整理すれば audit・check とも通り、再開時の文脈にも削除済み情報は出ない。
    fs::write(guide.join("MEMORY.md"), "特記事項なし\n").unwrap();
    fs::remove_file(guide.join("memory/index/secret.md")).unwrap();
    success(&guide, &["working", "remove", "trip", "--if-match", &rev]);
    success(
        root,
        &[
            "--dir",
            "guide",
            "audit",
            "secret-item",
            &mem_id,
            "--output",
            "AGENTS.md",
        ],
    );
    success(root, &["--dir", "guide", "check", "--output", "AGENTS.md"]);

    let resumed = success(&guide, &["context"]);
    assert!(!resumed.contains("secret-item"));
    assert!(!resumed.contains(&mem_id));
    assert!(!resumed.contains("夜明けの星"));
}

#[test]
#[ignore = "Phase 5 の IRMINSUL_BIN で対象・ページ・節を照合する"]
fn saved_references_survive_rename_split_and_correction() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let tree = root.join("tree");
    init_tree(&tree);
    init_profile(root, "guide", "巡回担当");
    let local = |op: &str, v: Value| -> Value {
        serde_json::from_str(&with_input(
            irminsul().arg("--dir").arg(&tree).arg(op),
            &v.to_string(),
        ))
        .unwrap()
    };
    let entity = local("entity-edit", json!({"op":"create","name":"巡回機"}))["id"].clone();
    let mut writer = Client::connect(&tree);
    let record = writer.call(
        "memory_record",
        json!({"request_id":"bc1991a0-c064-48c2-a257-d389ebea26b3",
        "entity_ids":[entity],"valid_from":"2025-02-01T00:00:00Z",
        "fact":{"text":"試験機は白色","source":{"kind":"statement","reference":"架空台帳A"}}}),
    );
    let page = "00000000-0000-4000-8000-000000000011";
    let section = "00000000-0000-4000-8000-000000000012";
    let other = "00000000-0000-4000-8000-000000000013";
    let detail = "00000000-0000-4000-8000-000000000014";
    let summary = "00000000-0000-4000-8000-000000000015";
    let mut color = json!({"id":section,"version":0,"markdown":"白色","entities":[entity],
        "sources":[{"id":record["id"],"version":1}]});
    let mut check = json!({"id":other,"version":0,"markdown":"色の確認","questions":["塗装日はいつか"],
        "requires":[{"id":section,"version":1}]});
    local(
        "wiki-edit",
        json!({"pages":[{"id":page,"version":0,"title":"機材","sections":[color,check]}]}),
    );
    let guide = root.join("guide");
    fs::write(
        guide.join("MEMORY.md"),
        format!("巡回機の現状は対象 {entity}、比較はページ {page}、色は節 {section}。"),
    )
    .unwrap();
    let before = success(&guide, &["context"]);
    assert!(
        before.contains(section)
            && before.contains(page)
            && before.contains(entity.as_str().unwrap())
    );
    local(
        "entity-edit",
        json!({"op":"rename","id":entity,"version":1,"name":"調査機"}),
    );
    color["version"] = json!(1);
    check["version"] = json!(1);
    local(
        "wiki-edit",
        json!({"pages":[{"id":page,"version":1,"title":"機材","redirects":[detail,summary]},
        {"id":detail,"version":0,"title":"外装","sections":[color]},
        {"id":summary,"version":0,"title":"確認事項","sections":[check]}]}),
    );
    let mut reader = Client::connect(&tree);
    let redirect = reader.call("memory_get", json!({"key":page}));
    assert_eq!(redirect["reference"]["state"], "redirect");
    assert_eq!(redirect["wiki"][0]["redirect_targets"][0]["title"], "外装");
    let moved = reader.call("memory_get", json!({"key":section}));
    assert_eq!(moved["reference"]["page_id"], detail);
    assert_eq!(
        moved["evidence"][0]["fact"]["source"]["reference"],
        "架空台帳A"
    );
    let answer = reader.call("memory_get", json!({"key":summary}));
    assert_eq!(answer["wiki"][0]["questions"][0], "塗装日はいつか");
    let correction=writer.call("memory_correct",json!({"request_id":"61d52f4c-4c8f-4d80-924e-c00c3634ece7","reason":"転記誤り",
        "entity_ids":[entity],"id":record["id"],"version":1,
        "revision":{"correct":{"replacement":{"text":"試験機は銀色","source":{"kind":"statement","reference":"架空台帳B"}}}}}));
    assert_eq!(before, success(&guide, &["context"]));
    let now = reader.call("memory_get", json!({"key":entity}));
    assert_eq!(now["entities"][0]["name"], "調査機");
    assert_eq!(now["records"][0]["id"], correction["new"]["id"]);
    assert_eq!(
        now["records"][0]["fact"]["source"]["reference"],
        "架空台帳B"
    );
    let stale = reader.call("memory_get", json!({"key":section}));
    assert_eq!(stale["reference"]["state"], "stale");
    assert_eq!(stale["evidence"], json!([]));
    assert!(!stale.to_string().contains("白色"));
    let batch = reader.call(
        "memory_get_many",
        json!({"keys":[entity, page, section, record["id"]]}),
    );
    let items = &batch["results"];
    assert_eq!(items[0]["relations_at"], batch["as_of"]);
    assert_eq!(items[1]["reference"]["state"], "redirect");
    assert!(items[1].get("next_key").is_none());
    assert_eq!(items[2]["reference"]["state"], "stale");
    assert_eq!(items[2]["evidence_ids"], json!([]));
    assert_eq!(items[3]["next_key"], correction["new"]["id"]);
    assert_eq!(items[4]["record_ids"], items[0]["record_ids"]);
    assert_eq!(batch["records"].as_object().unwrap().len(), 1);
    assert_eq!(
        batch["wiki"][detail]["unreflected_ids"],
        items[0]["record_ids"]
    );
    assert!(!batch.to_string().contains("白色"));
    let old = reader.call("memory_get", json!({"key":record["id"]}));
    assert_eq!(
        old["reference"]["current_ids"],
        json!([correction["new"]["id"]])
    );
}

#[test]
#[ignore = "IRMINSUL_BIN に Irminsul の実行ファイルが必要（README.md 参照）"]
fn remote_cli_uses_the_same_references_without_mcp() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    success(root, &["init", "guide"]);
    fs::write(
        root.join("guide/paimon.toml"),
        "schema_version = 1\n[irminsul]\ntransport = 'remote'\n",
    )
    .unwrap();
    let instructions = success(root, &["--dir", "guide", "build"]);

    let tree = root.join("tree");
    init_tree(&tree);
    fs::remove_file(tree.join("stdio.json")).unwrap();
    let token = "test-only-token-0123456789abcdef0123456789";
    let token_file = root.join("remote.token");
    for (path, body) in [
        (
            tree.join("agents.json"),
            json!([{"name":"remote-test","token":token}]).to_string(),
        ),
        (token_file.clone(), token.to_owned()),
    ] {
        fs::write(&path, body).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
    }
    let mut server = Server(
        irminsul()
            .args(["--http", "--api", "--listen", "127.0.0.1:0"])
            .arg(&tree)
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut log = BufReader::new(server.0.stderr.take().unwrap()).lines();
    let url = log
        .find_map(|line| {
            line.unwrap()
                .strip_prefix("Irminsul JSON API ")
                .map(|url| url.strip_suffix("/api/v1/memory").unwrap().to_owned())
        })
        .unwrap();
    // 起動指示に載るコマンドだけを使い、案内した操作が実在することも確かめる。
    let remote = |args: &[&str], input: Value| -> Value {
        assert!(instructions.contains(&format!("`irminsul remote {}`", args[0])));
        let mut command = irminsul();
        command
            .arg("remote")
            .args(args)
            .env("IRMINSUL_REMOTE_URL", &url)
            .env("IRMINSUL_REMOTE_TOKEN_FILE", &token_file)
            .env_remove("IRMINSUL_REMOTE_CA_FILE");
        serde_json::from_str(&with_input(&mut command, &input.to_string())).unwrap()
    };
    let source = json!({"kind":"statement","reference":"架空の会話"});
    let saved = remote(
        &["record"],
        json!({"request_id":"0c7b9f43-93b0-4e7d-8a0e-54d6f1a3f001","topic":"camera-a",
            "fact":{"text":"カメラは白色","source":source}}),
    );
    fs::write(
        root.join("guide/MEMORY.md"),
        "撮影機材の相談では camera-a を確認",
    )
    .unwrap();
    assert!(success(root, &["--dir", "guide", "context"]).contains("camera-a"));
    let found = remote(&["search", "カメラ"], Value::Null);
    assert_eq!(found["records"][0]["id"], saved["id"]);
    remote(
        &["correct"],
        json!({"request_id":"0c7b9f43-93b0-4e7d-8a0e-54d6f1a3f002","id":saved["id"],
            "version":saved["version"],"reason":"転記誤り",
            "revision":{"correct":{"replacement":{"text":"カメラは銀色","source":source}}}}),
    );
    let now = remote(&["inspect", "camera-a"], Value::Null);
    assert_eq!(now["records"][0]["fact"]["text"], "カメラは銀色");
    let many = remote(&["inspect-many", "camera-a", "missing"], Value::Null);
    assert_eq!(many["results"][0]["reference"]["state"], "resolved");
    assert_eq!(many["results"][1]["reference"]["state"], "not_found");
}
