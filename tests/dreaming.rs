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
fn dreaming_lock_prevents_concurrent_runs_and_reclaims_expired_locks() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(root, &["init", "guide"]);
    let guide = root.join("guide");

    // 範囲外の --ttl は拒否する。
    for bad_ttl in ["0", "59", "604801", "18446744073709551615"] {
        assert!(failure(&guide, &["dreaming", "lock", "--ttl", bad_ttl]).contains("60〜604800"));
    }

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
    assert!(err.contains("expires_at_unix="));
    assert!(!err.contains(&token));

    // 正しいトークンで延長でき、誤トークン・範囲外 TTL は拒否する。
    let renewed = success(&guide, &["dreaming", "renew", &token, "--ttl", "3600"]);
    assert!(renewed.contains("延長しました") && !renewed.contains(&token));
    failure(&guide, &["dreaming", "renew", "wrong-token"]);
    failure(&guide, &["dreaming", "renew", &token, "--ttl", "10"]);

    // 不一致トークンでは解除できない。
    failure(&guide, &["dreaming", "unlock", "wrong-token"]);
    assert!(lock_file.exists());

    // 正しいトークンで解除でき、未ロック時の renew は競合エラーになる。
    assert!(success(&guide, &["dreaming", "unlock", &token]).contains("解除しました"));
    assert!(!lock_file.exists());
    failure(&guide, &["dreaming", "renew", &token]);
    assert!(success(&guide, &["dreaming", "unlock", "--force"]).contains("設定されていません"));

    // 失効済みのロック（expires_at_unix 過去値）は renew できず、次回 lock 時に自動回収される。
    fs::write(
        &lock_file,
        "token=expired-token\npid=1\nacquired_at_unix=1\nexpires_at_unix=1\n",
    )
    .unwrap();
    failure(&guide, &["dreaming", "renew", "expired-token"]);
    let reclaimed = success(&guide, &["dreaming", "lock"]);
    let reclaimed = reclaimed.trim().to_owned();
    assert_ne!(reclaimed, "expired-token");

    // --force は保持者情報を示しつつトークンを漏らさず解除する。
    let forced = success(&guide, &["dreaming", "unlock", "--force"]);
    assert!(forced.contains("強制解除しました") && forced.contains("pid="));
    assert!(!forced.contains(&reclaimed));

    // 旧形式ロック（expires_at_unix なし）も acquired_at_unix + DEFAULT_TTL で失効回収される。
    fs::write(
        &lock_file,
        "token=legacy-token\npid=1\nacquired_at_unix=1\n",
    )
    .unwrap();
    let from_legacy = success(&guide, &["dreaming", "lock"]);
    let from_legacy = from_legacy.trim().to_owned();
    assert_ne!(from_legacy, "legacy-token");
    success(&guide, &["dreaming", "unlock", &from_legacy]);

    // dreaming ディレクトリがシンボリックリンクなら拒否する。
    success(root, &["init", "other"]);
    fs::remove_dir_all(guide.join("dreaming")).unwrap();
    symlink("../other/dreaming", guide.join("dreaming")).unwrap();
    failure(&guide, &["dreaming", "lock"]);
}

#[test]
fn audit_continues_past_unreadable_entries_applies_nfkc_and_hides_terms() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(root, &["init", "guide"]);
    let guide = root.join("guide");
    let secret_body = "極秘メモ本文-SECRET-BODY-999";
    let secret_id = "11111111-2222-3333-4444-555555555555";

    fs::write(
        guide.join("AGENTS.md"),
        format!("規約: camera-a に注意 ({secret_body})\n"),
    )
    .unwrap();
    // 全角英数・半角カナ・NFD 分離濁点も NFKC 正規化で検出する。
    fs::write(
        guide.join("MEMORY.md"),
        "撮影機材は ＣＡＭＥＲＡ-a と ｶﾒﾗ と ハ\u{3099}ンド を参照する\n",
    )
    .unwrap();
    fs::write(
        guide.join("memory/index/gear.md"),
        format!("記録 ID {secret_id} を確認\n"),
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
        format!("提案: {secret_id} 関連\n"),
    )
    .unwrap();
    // ルート直下の追加ファイルも走査対象。
    fs::write(guide.join("extra.md"), "追加メモ: カメラ\n").unwrap();
    // .git・dreaming/.lock・一時ロックファイルは対象外。
    fs::create_dir(guide.join(".git")).unwrap();
    fs::write(guide.join(".git/COMMIT_EDITMSG"), "camera-a\n").unwrap();
    fs::write(
        guide.join("dreaming/.lock-99999-deadbeef.tmp"),
        "camera-a\n",
    )
    .unwrap();
    let lock_token = success(&guide, &["dreaming", "lock"]);

    // 非 UTF-8 バイナリとリンクがあっても走査を止めず、既検出ヒットと未点検一覧を両方返す。
    fs::write(guide.join("skills/icon.bin"), [0xff, 0xfe, 0x00]).unwrap();
    symlink("../../SOUL.md", guide.join("memory/index/link.md")).unwrap();

    success(root, &["--dir", "guide", "build", "--output", "AGENTS.md"]);

    let err = failure(
        root,
        &[
            "--dir",
            "guide",
            "audit",
            "camera-a",
            secret_id,
            "カメラ",
            "バンド",
            "--output",
            "AGENTS.md",
        ],
    );
    for expected in [
        "残存が見つかりました",
        "点検できなかった項目があります",
        "AGENTS.md:1",
        "MEMORY.md:1",
        "extra.md:1",
        "memory/index/gear.md:1",
        "memory/working/trip.md:1",
        "dreaming/reports/2026-12-20.md:1",
        "dreaming/proposals/note.md:1",
        "output:AGENTS.md:",
        "skills/icon.bin:",
        "memory/index/link.md:",
    ] {
        assert!(err.contains(expected), "{expected} missing in:\n{err}");
    }
    // 秘密本文・検索語・.git・一時ロックファイルは出力に出ない。
    for forbidden in [
        secret_body,
        "camera-a",
        secret_id,
        "カメラ",
        "バンド",
        ".git",
        ".lock-99999-deadbeef.tmp",
    ] {
        assert!(!err.contains(forbidden), "{forbidden} leaked in:\n{err}");
    }

    // --output がプロファイル内の同一ファイルを指す場合は二重計上しない。
    let inside_err = failure(
        root,
        &[
            "--dir",
            "guide",
            "audit",
            "camera-a",
            "--output",
            "guide/AGENTS.md",
        ],
    );
    assert!(inside_err.contains("AGENTS.md:1"));
    assert!(!inside_err.contains("output:guide/AGENTS.md"));

    // 残存と未点検項目をすべて整理して再生成すれば 0 件で成功する。
    fs::write(guide.join("AGENTS.md"), "規約: 変更後\n").unwrap();
    fs::write(guide.join("MEMORY.md"), "索引は空\n").unwrap();
    fs::remove_file(guide.join("extra.md")).unwrap();
    fs::remove_file(guide.join("memory/index/gear.md")).unwrap();
    fs::remove_file(guide.join("memory/index/link.md")).unwrap();
    fs::remove_file(guide.join("memory/working/trip.md")).unwrap();
    fs::remove_file(guide.join("dreaming/reports/2026-12-20.md")).unwrap();
    fs::remove_file(guide.join("dreaming/proposals/note.md")).unwrap();
    fs::remove_file(guide.join("skills/icon.bin")).unwrap();
    success(root, &["--dir", "guide", "build", "--output", "AGENTS.md"]);

    assert!(
        success(
            root,
            &[
                "--dir",
                "guide",
                "audit",
                "camera-a",
                secret_id,
                "カメラ",
                "バンド",
                "--output",
                "AGENTS.md",
            ]
        )
        .contains("指定された語は点検した本文と名前で見つかりませんでした")
    );
    success(&guide, &["dreaming", "unlock", lock_token.trim()]);

    // 空白のみ・改行を含む検索語は拒否する。
    for invalid in ["   ", "camera\na", "camera\ra"] {
        failure(root, &["--dir", "guide", "audit", invalid]);
    }
}

#[test]
fn audit_reads_terms_from_the_forgetting_preview_without_echoing_them() {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    success(root, &["init", "guide"]);
    std::fs::write(root.join("guide/MEMORY.md"), "別名：架空の呼び名\n").unwrap();

    let audit = |body: &str| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_paimon"))
            .current_dir(root)
            .args(["--dir", "guide", "audit", "--forget-preview"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(body.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    };
    let found = audit(r#"{"dry_run":true,"audit_terms":["架空の呼び名"]}"#);
    assert!(!found.status.success());
    let err = String::from_utf8(found.stderr).unwrap();
    assert!(err.contains("MEMORY.md:1"));
    assert!(!err.contains("架空の呼び名"));
    assert!(!audit(r#"{"dry_run":true}"#).status.success());
    assert!(
        !audit(r#"{"dry_run":false,"audit_terms":["架空"]}"#)
            .status
            .success()
    );
    assert!(
        audit(r#"{"dry_run":true,"audit_terms":["未使用の別名"]}"#)
            .status
            .success()
    );
}

#[test]
fn audit_matches_uuid_forms_and_redacts_sensitive_path_components() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(root, &["init", "guide"]);
    let guide = root.join("guide");
    let canonical = "aaaaaaaa-0123-4567-89ab-cccccccccccc";
    let simple = "aaaaaaaa0123456789abcccccccccccc";
    let name = "fictional-name";
    let display_name = "ＦＩＣＴＩＯＮＡＬ-ＮＡＭＥ";
    let directory = guide.join("memory/index").join(display_name);
    fs::create_dir(&directory).unwrap();
    fs::write(directory.join("note.md"), format!("{simple}\n")).unwrap();
    let file_name = guide.join("memory/index").join(format!("{simple}.md"));
    fs::write(&file_name, "別の本文\n").unwrap();
    // プロファイル内の同一ファイルを --output にも指定した場合、名前の一致を二重計上しない。
    let same_file = failure(
        &guide,
        &["audit", canonical, "--output", file_name.to_str().unwrap()],
    );
    assert!(same_file.contains("残存が見つかりました（2 件）:"));
    assert!(same_file.contains("memory/index/[伏字]（名前）"));
    assert!(!same_file.contains("output:"));
    let out = format!("old-{canonical}.md");
    fs::write(root.join(&out), "別の本文\n").unwrap();

    let err = failure(
        &guide,
        &[
            "audit",
            canonical,
            name,
            "--output",
            root.join(&out).to_str().unwrap(),
        ],
    );
    assert!(err.contains("memory/index/[伏字]（名前）"));
    assert!(err.contains("memory/index/[伏字]/note.md:1"));
    assert!(err.contains("[伏字]（名前）"));
    for term in [canonical, simple, name, display_name] {
        assert!(!err.contains(term), "{term} leaked in {err}");
    }
    let output_only = failure(
        &guide,
        &[
            "audit",
            simple,
            "--output",
            root.join(&out).to_str().unwrap(),
        ],
    );
    assert!(output_only.contains("output:"));
    assert!(output_only.contains("[伏字]（名前）"));
    assert!(!output_only.contains(canonical));

    // 同じ名前を持つリンクを本文として開かず、未点検欄でもパスを伏せる。
    symlink(
        "missing.md",
        guide.join("memory/index/output:fictional-name.md"),
    )
    .unwrap();
    let err = failure(&guide, &["audit", "output:fictional-name"]);
    assert!(!err.contains("output:fictional-name"));
    assert!(err.contains("memory/index/[伏字]（名前）"));
    assert!(err.contains("memory/index/[伏字]:"));
}
