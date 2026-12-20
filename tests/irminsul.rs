//! 実際の Irminsul を別プロセスで起動し、クライアントの立場で引き継ぎを検証する。
mod common;

use common::{failure, success};
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{BufRead, BufReader, Write},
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
#[ignore = "Irminsul v0.4.0 の実行ファイルが必要（README.md 参照）"]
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
#[ignore = "Irminsul v0.4.0 の実行ファイルが必要（README.md 参照）"]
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
