mod common;
use common::{failure, success};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::Path,
};
use tempfile::tempdir;

#[test]
fn skill_show_and_check_match_repository_skills_and_detect_drift() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"));

    for (arg, rel) in [
        ("paimon", ".agents/skills/paimon/SKILL.md"),
        ("dreaming", ".agents/skills/paimon-dreaming/SKILL.md"),
        ("paimon-dreaming", ".agents/skills/paimon-dreaming/SKILL.md"),
    ] {
        let expected = fs::read_to_string(repo.join(rel)).unwrap();
        assert_eq!(success(root, &["skill", "show", arg]), expected);

        let with_rev = success(root, &["skill", "show", arg, "--with-revision"]);
        let (rev, body) = with_rev.split_once('\n').unwrap();
        assert_eq!(rev.len(), 64);
        assert!(rev.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(body, expected);

        let copied = root.join(format!("{arg}.md"));
        fs::write(&copied, &expected).unwrap();
        let ok = success(root, &["skill", "check", copied.to_str().unwrap(), arg]);
        assert!(ok.contains(rev));

        fs::write(&copied, format!("{expected}\n変更")).unwrap();
        let err = failure(root, &["skill", "check", copied.to_str().unwrap(), arg]);
        assert!(err.contains("一致しません") && err.contains(rev));
    }

    // 引数省略時は paimon を対象にする。
    let default_show = success(root, &["skill", "show"]);
    assert_eq!(
        default_show,
        fs::read_to_string(repo.join(".agents/skills/paimon/SKILL.md")).unwrap()
    );
    let copied = root.join("default.md");
    fs::write(&copied, &default_show).unwrap();
    success(root, &["skill", "check", copied.to_str().unwrap()]);

    // シンボリックリンク、未知の Skill 名、--dir 併用は拒否する。
    symlink(&copied, root.join("link.md")).unwrap();
    failure(root, &["skill", "check", "link.md"]);
    failure(root, &["skill", "show", "unknown"]);
    failure(root, &["--dir", ".", "skill", "show"]);
}

#[test]
fn dreaming_lock_prevents_concurrent_runs_and_checks_token() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(root, &["init", "guide"]);
    let guide = root.join("guide");

    let token = success(&guide, &["dreaming", "lock"]);
    let token = token.trim().to_owned();
    assert_eq!(token.len(), 64);
    let lock_file = guide.join("dreaming/.lock");
    assert_eq!(
        lock_file.metadata().unwrap().permissions().mode() & 0o077,
        0
    );

    // 2重ロックは拒否し、トークン自体はエラーに漏らさない。
    let err = failure(&guide, &["dreaming", "lock"]);
    assert!(err.contains("別の Dreaming が実行中"));
    assert!(!err.contains(&token));

    // 不一致トークンでは解除できない。
    failure(&guide, &["dreaming", "unlock", "wrong-token"]);
    assert!(lock_file.exists());

    // 正しいトークンで解除でき、再取得できる。
    assert!(success(&guide, &["dreaming", "unlock", &token]).contains("解除しました"));
    assert!(!lock_file.exists());
    assert!(success(&guide, &["dreaming", "unlock", "--force"]).contains("設定されていません"));

    let second = success(&guide, &["dreaming", "lock"]);
    assert_ne!(second.trim(), token);
    assert!(success(&guide, &["dreaming", "unlock", "--force"]).contains("解除しました"));

    // dreaming ディレクトリがシンボリックリンクなら拒否する。
    success(root, &["init", "other"]);
    fs::remove_dir_all(guide.join("dreaming")).unwrap();
    symlink("../other/dreaming", guide.join("dreaming")).unwrap();
    failure(&guide, &["dreaming", "lock"]);
}

#[test]
fn audit_detects_mentions_across_profile_and_output_without_leaking_body() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(root, &["init", "guide"]);
    let guide = root.join("guide");
    let secret_body = "極秘メモ本文-SECRET-BODY-999";

    fs::write(
        guide.join("AGENTS.md"),
        format!("規約: camera-a に注意 ({secret_body})\n"),
    )
    .unwrap();
    fs::write(guide.join("MEMORY.md"), "撮影機材は CAMERA-A を参照する\n").unwrap();
    fs::write(
        guide.join("memory/index/gear.md"),
        "記録 ID 11111111-2222-3333-4444-555555555555 を確認\n",
    )
    .unwrap();
    fs::write(
        guide.join("memory/working/trip.md"),
        format!("未決: camera-a の扱い ({secret_body})\n"),
    )
    .unwrap();
    fs::write(
        guide.join("dreaming/reports/2026-12-20.md"),
        "camera-a を棚卸しした\n",
    )
    .unwrap();
    fs::write(
        guide.join("dreaming/proposals/note.md"),
        "提案: 11111111-2222-3333-4444-555555555555 関連\n",
    )
    .unwrap();
    success(root, &["--dir", "guide", "build", "--output", "AGENTS.md"]);

    let err = failure(
        root,
        &[
            "--dir",
            "guide",
            "audit",
            "camera-a",
            "11111111-2222-3333-4444-555555555555",
            "--output",
            "AGENTS.md",
        ],
    );
    for expected_path in [
        "AGENTS.md:1",
        "MEMORY.md:1",
        "memory/index/gear.md:1",
        "memory/working/trip.md:1",
        "dreaming/reports/2026-12-20.md:1",
        "dreaming/proposals/note.md:1",
    ] {
        assert!(
            err.contains(expected_path),
            "{expected_path} missing in {err}"
        );
    }
    assert!(!err.contains(secret_body), "body leaked: {err}");

    // 残存をすべて整理して再生成すれば 0 件で成功する。
    fs::write(guide.join("AGENTS.md"), "規約: 変更後\n").unwrap();
    fs::write(guide.join("MEMORY.md"), "索引は空\n").unwrap();
    fs::remove_file(guide.join("memory/index/gear.md")).unwrap();
    fs::remove_file(guide.join("memory/working/trip.md")).unwrap();
    fs::remove_file(guide.join("dreaming/reports/2026-12-20.md")).unwrap();
    fs::remove_file(guide.join("dreaming/proposals/note.md")).unwrap();
    success(root, &["--dir", "guide", "build", "--output", "AGENTS.md"]);

    assert!(
        success(
            root,
            &[
                "--dir",
                "guide",
                "audit",
                "camera-a",
                "11111111-2222-3333-4444-555555555555",
                "--output",
                "AGENTS.md",
            ]
        )
        .contains("残存は見つかりませんでした")
    );

    // 空白だけの語やシンボリックリンクは拒否する。
    failure(root, &["--dir", "guide", "audit", "   "]);
    symlink("../../SOUL.md", guide.join("memory/index/link.md")).unwrap();
    failure(root, &["--dir", "guide", "audit", "camera-a"]);
}
