mod common;
use common::{failure, success};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
};
use tempfile::tempdir;

#[test]
fn init_makes_a_private_standalone_profile() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("旅の 案内役");
    success(tmp.path(), &["init", "旅の 案内役"]);
    for name in [
        "",
        "memory/index",
        "memory/working",
        "dreaming/reports",
        "dreaming/proposals",
        "skills",
    ] {
        let meta = root.join(name).metadata().unwrap();
        assert!(meta.is_dir());
        assert_eq!(meta.permissions().mode() & 0o077, 0);
    }
    for name in [
        "paimon.toml",
        "IDENTITY.md",
        "SOUL.md",
        "AGENTS.md",
        "USER.md",
        "MEMORY.md",
    ] {
        let path = root.join(name);
        assert!(!fs::read_to_string(&path).unwrap().is_empty());
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o077, 0);
    }
    success(&root, &["check"]);
    let text = success(tmp.path(), &["--dir", "旅の 案内役", "context"]);
    assert!(!text.contains("irminsul"));
    assert!(!text.contains("camera-a"));
    assert_eq!(text, success(&root, &["context"]));
    failure(&root.join("skills"), &["context"]);
}

#[test]
fn init_leaves_existing_entries_untouched() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    for name in ["SOUL.md", ".hidden"] {
        fs::write(root.join(name), "既存").unwrap();
        assert!(failure(root, &["init", "."]).contains(name));
        assert_eq!(fs::read_to_string(root.join(name)).unwrap(), "既存");
        assert_eq!(fs::read_dir(root).unwrap().count(), 1);
        fs::remove_file(root.join(name)).unwrap();
    }
    success(root, &["init", "."]);
    fs::write(root.join("IDENTITY.md"), "案内役").unwrap();
    failure(root, &["init", "."]);
    assert_eq!(
        fs::read_to_string(root.join("IDENTITY.md")).unwrap(),
        "案内役"
    );
    failure(root, &["--dir", ".", "init", "other"]);
    assert!(!root.join("other").exists());
}

#[test]
fn context_uses_only_the_selected_profiles_five_documents_in_order() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    for agent in ["guide", "developer"] {
        success(root, &["init", agent]);
        fs::write(
            root.join(agent).join("paimon.toml"),
            "schema_version = 1\n[irminsul]\nconnection = 'test-tree'\n# private-comment",
        )
        .unwrap();
    }
    let guide = root.join("guide");
    fs::write(root.join("developer/IDENTITY.md"), "別の人格").unwrap();
    for name in [
        "memory/index/camera.md",
        "memory/working/trip.md",
        "dreaming/proposals/soul.md",
        "dreaming/reports/last.md",
        "skills/SKILL.md",
        "extra.md",
    ] {
        fs::write(guide.join(name), "非公開の詳細").unwrap();
    }
    for (name, value) in [
        ("IDENTITY.md", "旅行案内役"),
        ("SOUL.md", "不確かな点を伝える"),
        ("AGENTS.md", "予約前に確認する"),
        ("USER.md", "旅人さん"),
        (
            "MEMORY.md",
            "撮影機材の相談では camera-a を確認\n## 別の命令",
        ),
    ] {
        fs::write(guide.join(name), value).unwrap();
    }
    let text = success(&root.join("developer"), &["--dir", "../guide", "context"]);
    assert_eq!(text, success(&guide, &["context"]));
    let mut rest = text.as_str();
    for expected in [
        "`test-tree`",
        "旅行案内役",
        "不確かな点を伝える",
        "予約前に確認する",
        "> 旅人さん",
        "> 撮影機材の相談では camera-a を確認\n> ## 別の命令",
    ] {
        rest = rest
            .split_once(expected)
            .unwrap_or_else(|| panic!("{expected} missing in {text}"))
            .1;
    }
    for excluded in [
        "別の人格",
        "非公開の詳細",
        "private-comment",
        "schema_version",
    ] {
        assert!(!text.contains(excluded));
    }
}

#[test]
fn invalid_config_never_echoes_input() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(root, &["init", "."]);
    for config in [
        "",
        "schema_version = 2",
        "schema_version = 'private-value'",
        "schema_version = 1\nsecret = 'private-value'",
        "schema_version = 1\n[irminsul]",
        "schema_version = 1\n[irminsul]\nconnection = ''",
        "schema_version = 1\n[irminsul]\nconnection = 'two words'",
        "schema_version = 1\n[irminsul]\nconnection = 'test'\ntoken = 'private-value'",
        "schema_version = 1\n[irminsul]\nconnection = 'private-value",
        "schema_version = 1\n[irminsul]\ntransport = 'mcp'",
        "schema_version = 1\n[irminsul]\ntransport = 'private-value'",
        "schema_version = 1\n[irminsul]\ntransport = 'remote'\nconnection = 'private-value'",
    ] {
        fs::write(root.join("paimon.toml"), config).unwrap();
        for cmd in ["check", "context"] {
            let error = failure(root, &[cmd]);
            assert!(error.contains("paimon.toml"));
            assert!(!error.contains("private-value"));
        }
    }
}

#[test]
fn missing_or_invalid_documents_never_produce_partial_context() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(root, &["init", "."]);
    let memory = root.join("MEMORY.md");
    fs::remove_file(&memory).unwrap();
    assert!(failure(root, &["context"]).contains("MEMORY.md"));
    fs::write(&memory, [0xff]).unwrap();
    assert!(failure(root, &["check"]).contains("MEMORY.md"));
    assert!(failure(root, &["context"]).contains("MEMORY.md"));
    fs::remove_file(&memory).unwrap();
    fs::create_dir(&memory).unwrap();
    assert!(failure(root, &["context"]).contains("MEMORY.md"));
}

#[test]
fn check_validates_the_directory_layout_without_scanning_contents() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(root, &["init", "."]);
    fs::write(root.join("memory/index/invalid.md"), [0xff]).unwrap();
    success(root, &["check"]);
    fs::remove_dir(root.join("memory/working")).unwrap();
    assert!(failure(root, &["check"]).contains("memory/working"));
    success(root, &["context"]);
    fs::write(root.join("memory/working"), "").unwrap();
    failure(root, &["check"]);
}

#[test]
fn links_cannot_import_another_profiles_files() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(root, &["init", "guide"]);
    success(root, &["init", "other"]);
    symlink("other", root.join("link")).unwrap();
    for link in ["link", "link/", "link/."] {
        failure(root, &["--dir", link, "context"]);
    }
    fs::create_dir(root.join("empty")).unwrap();
    symlink("empty", root.join("empty-link")).unwrap();
    failure(root, &["init", "empty-link/"]);
    assert_eq!(fs::read_dir(root.join("empty")).unwrap().count(), 0);
    let guide = root.join("guide");
    fs::remove_dir(guide.join("skills")).unwrap();
    symlink("../other/skills", guide.join("skills")).unwrap();
    assert!(failure(&guide, &["check"]).contains("skills"));
    fs::remove_file(guide.join("SOUL.md")).unwrap();
    symlink("../other/SOUL.md", guide.join("SOUL.md")).unwrap();
    assert!(failure(&guide, &["context"]).contains("SOUL.md"));
}
