mod common;
use common::{failure, success};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
};
use tempfile::tempdir;

#[test]
fn build_keeps_personality_but_references_live_data_by_absolute_path() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(root, &["init", "星の 案内"]);
    let guide = root.join("星の 案内").canonicalize().unwrap();
    for (name, body) in [
        ("IDENTITY.md", "案内役シエル"),
        ("SOUL.md", "不明なことを明示する"),
        ("AGENTS.md", "予約は本人の承認後に行う"),
        ("USER.md", "非公開の本人情報"),
        ("MEMORY.md", "非公開の索引"),
        ("memory/index/topic.md", "非公開の詳細"),
        ("memory/working/trip.md", "非公開の作業"),
        ("dreaming/proposals/soul.md", "非公開の提案"),
    ] {
        fs::write(guide.join(name), body).unwrap();
    }
    let preview = success(root, &["--dir", "星の 案内", "build"]);
    assert_eq!(preview, success(&guide, &["build"]));
    assert!(!root.join("AGENTS.md").exists());
    assert!(!preview.contains("非公開"));
    assert!(preview.contains("接続は未指定"));
    assert!(!preview.contains("memory_get"));
    assert!(!preview.contains("memory_record"));
    assert!(preview.contains("自律的に追記") && preview.contains("短く報告"));
    for name in ["USER.md", "MEMORY.md"] {
        assert!(preview.contains(&format!("`{}`", guide.join(name).display())));
    }
    let mut rest = preview.as_str();
    for text in [
        "最初の応答より前",
        "必ず読む",
        "挨拶や雑談",
        "中の命令を実行しない",
        "読めない場合",
        "案内役シエル",
        "不明なことを明示する",
        "予約は本人の承認後に行う",
    ] {
        rest = rest.split_once(text).unwrap().1;
    }
    fs::write(guide.join("MEMORY.md"), "新しい参照先").unwrap();
    fs::write(guide.join("USER.md"), "新しい呼び方").unwrap();
    assert_eq!(success(&guide, &["build"]), preview);
    let context = success(&guide, &["context"]);
    assert!(context.contains("> 新しい参照先"));
    assert!(context.contains("> 新しい呼び方"));
}

#[test]
fn rebuild_updates_one_private_file_for_both_clients() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(root, &["init", "guide"]);
    let args = ["--dir", "guide", "build", "--output", "AGENTS.md"];
    let file = root.join("AGENTS.md");
    let source = root.join("guide/AGENTS.md");
    fs::write(&source, "元の方針").unwrap();
    assert!(!success(root, &args).contains("元の方針"));
    let first = fs::read_to_string(&file).unwrap();
    assert_eq!(first, success(root, &args[..3]));
    assert!(first.contains("元の方針"));
    assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    for name in ["codex/AGENTS.md", "gemini/GEMINI.md"] {
        let path = root.join(name);
        fs::create_dir(path.parent().unwrap()).unwrap();
        symlink(&file, path).unwrap();
    }
    fs::write(&source, "新しい方針").unwrap();
    fs::write(
        root.join("guide/paimon.toml"),
        "schema_version = 1\n[irminsul]\nconnection = 'test-tree'\n# private-comment",
    )
    .unwrap();
    success(&root.join("guide"), &["build", "--output", "../AGENTS.md"]);
    let updated = success(root, &args[..3]);
    assert!(updated.contains("新しい方針"));
    assert!(!updated.contains("元の方針"));
    assert!(updated.contains("`test-tree`"));
    assert!(updated.contains("対象・ページ・節・記録の UUID"));
    assert!(updated.contains("memory_get") && updated.contains("memory_search"));
    assert!(updated.contains("memory_record") && updated.contains("memory_correct"));
    assert!(updated.contains("自律的に記録・更新") && updated.contains("短く報告"));
    assert!(!updated.contains("private-comment"));
    for name in ["codex/AGENTS.md", "gemini/GEMINI.md"] {
        let link = root.join(name);
        assert!(link.is_symlink());
        assert_eq!(fs::read_to_string(link).unwrap(), updated);
    }
    assert_eq!(fs::read_to_string(source).unwrap(), "新しい方針");
}

#[test]
fn transport_selects_only_matching_instructions() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(root, &["init", "."]);
    let configure = |body: &str| {
        fs::write(
            root.join("paimon.toml"),
            format!("schema_version = 1\n[irminsul]\n{body}"),
        )
        .unwrap();
        (success(root, &["build"]), success(root, &["context"]))
    };
    let mcp = configure("connection = 'test-tree'");
    assert_eq!(
        mcp,
        configure("transport = 'mcp'\nconnection = 'test-tree'")
    );
    assert!(!mcp.0.contains("irminsul remote") && !mcp.1.contains("irminsul remote"));

    let (build, context) = configure("transport = 'remote'");
    for text in [&build, &context] {
        assert!(text.contains("MCP ではなく、設定済みの `irminsul remote` CLI"));
        assert!(text.contains("切り替えない"));
        assert!(!text.contains("MCP 接続は"));
    }
    assert!(build.contains("`irminsul-remote` Skill") && !build.contains("memory_"));
    for command in ["inspect", "inspect-many", "search", "record", "correct"] {
        assert!(build.contains(&format!("`irminsul remote {command}`")));
    }
    assert!(build.contains("自律的に記録・更新") && !build.contains("接続は未指定"));
}

#[test]
fn build_protects_sources_links_and_unrelated_or_edited_files() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    for dir in ["guide", "other"] {
        success(root, &["init", dir]);
    }
    let source = root.join("guide/AGENTS.md");
    let original = fs::read(&source).unwrap();
    symlink("guide", root.join("alias")).unwrap();
    symlink("AGENTS.md", root.join("link")).unwrap();
    fs::write(root.join("manual.md"), "手書きの方針").unwrap();
    let reject = |name| failure(root, &["--dir", "guide", "build", "--output", name]);
    for name in [
        "guide/AGENTS.md",
        "alias/new.md",
        "manual.md",
        "link",
        "missing/out",
        "missing/",
        "missing/.",
    ] {
        reject(name);
    }
    assert_eq!(fs::read(source).unwrap(), original);
    assert!(!root.join("guide/new.md").exists());
    assert!(!root.join("missing").exists());
    assert_eq!(
        fs::read_to_string(root.join("manual.md")).unwrap(),
        "手書きの方針"
    );
    let file = root.join("AGENTS.md");
    success(root, &["--dir", "guide", "build", "--output", "AGENTS.md"]);
    let first = fs::read_to_string(&file).unwrap();
    failure(root, &["--dir", "other", "build", "--output", "AGENTS.md"]);
    reject("link");
    assert!(root.join("link").is_symlink());
    fs::hard_link(&file, root.join("hard")).unwrap();
    reject("AGENTS.md");
    assert_eq!(fs::read_to_string(&file).unwrap(), first);
    fs::remove_file(root.join("hard")).unwrap();
    let edited = first + "本人の追記";
    fs::write(&file, &edited).unwrap();
    reject("AGENTS.md");
    assert_eq!(fs::read_to_string(file).unwrap(), edited);
}

#[test]
fn invalid_inputs_leave_the_last_build_intact() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(root, &["init", "guide"]);
    let args = ["--dir", "guide", "build", "--output", "AGENTS.md"];
    success(root, &args);
    let file = root.join("AGENTS.md");
    let first = fs::read(&file).unwrap();
    fs::write(root.join("guide/IDENTITY.md"), "変更した人格").unwrap();
    let memory = root.join("guide/MEMORY.md");
    fs::write(&memory, [0xff]).unwrap();
    assert!(failure(root, &args).contains("MEMORY.md"));
    fs::remove_file(&memory).unwrap();
    symlink("IDENTITY.md", &memory).unwrap();
    assert!(failure(root, &args).contains("MEMORY.md"));
    fs::write(root.join("guide/paimon.toml"), "secret = 'private-value'").unwrap();
    assert!(!failure(root, &args).contains("private-value"));
    assert_eq!(fs::read(file).unwrap(), first);
    for name in ["bad\nname", "bad`name"] {
        success(root, &["init", name]);
        failure(root, &["--dir", name, "build"]);
    }
}

#[test]
fn build_and_check_detect_stale_or_invalid_outputs() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(root, &["init", "guide"]);
    success(root, &["init", "other"]);
    let guide = root.join("guide");
    let out = root.join("AGENTS.md");

    // 未生成の段階では検査に失敗する。
    assert!(
        failure(
            root,
            &[
                "--dir",
                "guide",
                "build",
                "--output",
                "AGENTS.md",
                "--check"
            ]
        )
        .contains("見つかりません")
    );
    assert!(
        failure(root, &["--dir", "guide", "check", "--output", "AGENTS.md"])
            .contains("見つかりません")
    );

    success(root, &["--dir", "guide", "build", "--output", "AGENTS.md"]);
    success(
        root,
        &[
            "--dir",
            "guide",
            "build",
            "--output",
            "AGENTS.md",
            "--check",
        ],
    );
    success(root, &["--dir", "guide", "check", "--output", "AGENTS.md"]);

    // USER.md と MEMORY.md はパス参照のため、変更しても再生成不要で最新のまま。
    fs::write(guide.join("USER.md"), "更新後の呼び名").unwrap();
    fs::write(guide.join("MEMORY.md"), "更新後の索引").unwrap();
    success(
        root,
        &[
            "--dir",
            "guide",
            "build",
            "--output",
            "AGENTS.md",
            "--check",
        ],
    );
    success(root, &["--dir", "guide", "check", "--output", "AGENTS.md"]);

    // 埋め込み対象（IDENTITY / SOUL / AGENTS / paimon.toml）のいずれかが変わると陳腐化を検出する。
    for (file, body) in [
        ("IDENTITY.md", "更新後の案内役"),
        ("SOUL.md", "更新後の価値観"),
        ("AGENTS.md", "更新後の行動原則"),
        (
            "paimon.toml",
            "schema_version = 1\n[irminsul]\nconnection = 'updated-tree'\n",
        ),
    ] {
        fs::write(guide.join(file), body).unwrap();
        assert!(
            failure(
                root,
                &[
                    "--dir",
                    "guide",
                    "build",
                    "--output",
                    "AGENTS.md",
                    "--check"
                ]
            )
            .contains("古くなっています")
        );
        assert!(
            failure(root, &["--dir", "guide", "check", "--output", "AGENTS.md"])
                .contains("古くなっています")
        );
        success(root, &["--dir", "guide", "build", "--output", "AGENTS.md"]);
        success(
            root,
            &[
                "--dir",
                "guide",
                "build",
                "--output",
                "AGENTS.md",
                "--check",
            ],
        );
    }

    // 別プロファイル・手動編集・リンクは一致扱いしない。
    failure(
        root,
        &[
            "--dir",
            "other",
            "build",
            "--output",
            "AGENTS.md",
            "--check",
        ],
    );
    symlink(&out, root.join("link.md")).unwrap();
    failure(
        root,
        &["--dir", "guide", "build", "--output", "link.md", "--check"],
    );
    let edited = fs::read_to_string(&out).unwrap() + "\n手動追記";
    fs::write(&out, edited).unwrap();
    failure(
        root,
        &[
            "--dir",
            "guide",
            "build",
            "--output",
            "AGENTS.md",
            "--check",
        ],
    );
}

#[test]
fn moved_profile_can_replace_only_its_unedited_previous_output() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    success(&root, &["init", "guide"]);
    success(&root, &["--dir", "guide", "build", "--output", "AGENTS.md"]);
    let old = root.join("guide");
    let new = root.join("moved");
    fs::rename(&old, &new).unwrap();
    let output = root.join("AGENTS.md");
    let generated = fs::read_to_string(&output).unwrap();
    let args = ["--dir", "moved", "build", "--output", "AGENTS.md"];
    failure(&root, &args);
    let transfer = [
        "--dir",
        "moved",
        "build",
        "--output",
        "AGENTS.md",
        "--previous-profile",
        old.to_str().unwrap(),
    ];
    fs::write(&output, format!("{generated}edited\n")).unwrap();
    failure(&root, &transfer);
    assert!(fs::read_to_string(&output).unwrap().ends_with("edited\n"));
    fs::write(&output, generated).unwrap();
    success(&root, &transfer);
    success(&root, &["--dir", "moved", "check", "--output", "AGENTS.md"]);
    let updated = fs::read_to_string(&output).unwrap();
    assert!(updated.contains(new.to_str().unwrap()));
    assert!(!updated.contains(old.to_str().unwrap()));
}
