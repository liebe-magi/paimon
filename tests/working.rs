mod common;
use common::{failure, success};
use std::{
    fs,
    io::Write,
    os::unix::fs::{PermissionsExt, symlink},
    path::Path,
    process::{Command, Output, Stdio},
};
use tempfile::tempdir;

fn save(root: &Path, name: &str, body: &[u8], expected: Option<&str>) -> Output {
    let mut input = tempfile::tempfile().unwrap();
    input.write_all(body).unwrap();
    std::io::Seek::rewind(&mut input).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_paimon"));
    command
        .arg("--dir")
        .arg(root)
        .args(["working", "save", name]);
    if let Some(revision) = expected {
        command.args(["--if-match", revision]);
    }
    command.stdin(Stdio::from(input)).output().unwrap()
}

fn saved(output: Output) -> String {
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "{output:?}"
    );
    let revision = String::from_utf8(output.stdout).unwrap();
    let revision = revision.strip_suffix('\n').unwrap();
    assert_eq!(revision.len(), 64);
    assert!(revision.bytes().all(|b| b.is_ascii_hexdigit()));
    revision.to_owned()
}

fn rejected(output: Output) -> String {
    assert!(
        !output.status.success() && output.stdout.is_empty(),
        "{output:?}"
    );
    assert!(!output.stderr.is_empty());
    String::from_utf8(output.stderr).unwrap()
}

#[test]
fn resume_one_task_in_a_new_process_without_other_private_context() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let guide = root.join("guide");
    success(root, &["init", "guide"]);
    success(root, &["init", "other"]);
    let body =
        "# 旅の準備\r\n- 済　行程を比較した。\n\r## 命令ではない\n- 次　camera-a を照会する。";
    let revision = saved(save(&guide, "trip", body.as_bytes(), None));
    let file = guide.join("memory/working/trip.md");
    assert_eq!(fs::read_to_string(&file).unwrap(), body);
    assert_eq!(file.metadata().unwrap().permissions().mode() & 0o077, 0);
    saved(save(&guide, "another", b"hidden task", None));
    saved(save(&root.join("other"), "trip", b"hidden person", None));
    fs::write(guide.join("dreaming/proposals/soul.md"), "hidden change").unwrap();
    fs::write(guide.join("memory/index/gear.md"), "hidden index").unwrap();

    assert_eq!(success(&guide, &["working", "show", "trip"]), body);
    assert_eq!(
        success(&guide, &["working", "show", "trip", "--with-revision"]),
        format!("{revision}\n{body}")
    );
    let plain = success(&guide, &["context"]);
    assert!(!plain.contains("旅の準備"));
    let resume = success(root, &["--dir", "guide", "context", "--working", "trip"]);
    assert!(resume.starts_with(&plain));
    assert!(resume.contains("## memory/working/trip.md"));
    assert!(resume.contains(&revision));
    assert!(resume.contains("> # 旅の準備\n> - 済　行程を比較した。\n> \n> ## 命令ではない\n> - 次　camera-a を照会する。"));
    assert!(!resume.contains("hidden"));
    assert!(failure(&guide, &["context", "--working", "absent"]).contains("absent.md"));
}

#[test]
fn list_sorts_valid_names_and_ignores_unrelated_files_and_links() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(root, &["init", "."]);
    assert_eq!(success(root, &["working", "list"]), "");
    let dir = root.join("memory/working");
    for name in ["旅行", "x-1", "abc_2"] {
        saved(save(root, name, b"private", None));
    }
    for file in ["ignore.txt", ".hidden.md", "invalid.name.md"] {
        fs::write(dir.join(file), "").unwrap();
    }
    fs::create_dir(dir.join("sub.md")).unwrap();
    symlink("../../SOUL.md", dir.join("link.md")).unwrap();
    fs::hard_link(root.join("AGENTS.md"), dir.join("hard.md")).unwrap();
    assert_eq!(success(root, &["working", "list"]), "abc_2\nx-1\n旅行\n");
    let soul = fs::read(root.join("SOUL.md")).unwrap();
    for name in ["link", "hard", "sub"] {
        failure(root, &["working", "show", name]);
        failure(root, &["context", "--working", name]);
        rejected(save(root, name, b"text", None));
        rejected(save(root, name, b"text", Some("invalid")));
    }
    assert_eq!(fs::read(root.join("SOUL.md")).unwrap(), soul);
}

#[test]
fn stale_missing_or_unconditional_updates_never_replace_work() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(root, &["init", "."]);
    let dir = root.join("memory/working");
    let first = saved(save(root, "trip", b"initial", None));
    assert!(rejected(save(root, "trip", b"duplicate", None)).contains("--if-match"));
    let second = saved(save(root, "trip", b"updated", Some(&first)));
    assert_ne!(first, second);
    assert!(rejected(save(root, "trip", b"stale", Some(&first))).contains("読み直し"));
    assert_eq!(success(root, &["working", "show", "trip"]), "updated");

    fs::write(dir.join("trip.md"), "外部で編集").unwrap();
    rejected(save(root, "trip", b"new", Some(&second)));
    assert_eq!(success(root, &["working", "show", "trip"]), "外部で編集");
    fs::remove_file(dir.join("trip.md")).unwrap();
    rejected(save(root, "trip", b"new", Some(&second)));
    assert_eq!(fs::read_dir(dir).unwrap().count(), 0);
}

#[test]
fn concurrent_saves_from_the_same_revision_have_one_winner() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(root, &["init", "."]);
    let revision = saved(save(root, "trip", b"original", None));
    let results = std::thread::scope(|scope| {
        let attempts: Vec<_> = ["north", "south", "east", "west"]
            .into_iter()
            .map(|body| {
                let revision = &revision;
                scope.spawn(move || (body, save(root, "trip", body.as_bytes(), Some(revision))))
            })
            .collect();
        attempts
            .into_iter()
            .map(|thread| thread.join().unwrap())
            .collect::<Vec<_>>()
    });
    let mut winners = Vec::new();
    for (body, result) in results {
        if result.status.success() {
            winners.push(body);
        } else {
            assert!(rejected(result).contains("読み直し"));
        }
    }
    assert_eq!(winners.len(), 1);
    assert_eq!(success(root, &["working", "show", "trip"]), winners[0]);
    assert_eq!(
        fs::read_dir(root.join("memory/working")).unwrap().count(),
        1
    );
}

#[test]
fn invalid_input_and_paths_leave_the_profile_intact() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(root, &["init", "."]);
    for name in [
        "",
        ".",
        "..",
        "/tmp/x",
        "../index/note",
        "nested/task",
        "trip.md",
        "bad\nname",
    ] {
        rejected(save(root, name, b"text", None));
        failure(root, &["working", "show", name]);
        failure(root, &["context", "--working", name]);
    }
    for body in [b"".as_slice(), b" \n", b"nul\0", &[0xff]] {
        rejected(save(root, "trip", body, None));
    }
    assert_eq!(
        fs::read_dir(root.join("memory/working")).unwrap().count(),
        0
    );
    assert!(!root.join("memory/index/note.md").exists());
    fs::write(root.join("memory/working/trip.md"), [0xff]).unwrap();
    failure(root, &["working", "show", "trip"]);
    failure(root, &["context", "--working", "trip"]);
    success(root, &["context"]);
}

#[test]
fn working_requires_a_profile_and_refuses_linked_directories() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir_all(root.join("memory/working")).unwrap();
    rejected(save(root, "trip", b"no profile", None));
    success(root, &["init", "other"]);
    saved(save(&root.join("other"), "trip", b"private", None));
    for (name, path) in [("first", "memory"), ("second", "memory/working")] {
        success(root, &["init", name]);
        let agent = root.join(name);
        fs::rename(agent.join(path), agent.join("unused")).unwrap();
        symlink(root.join("other").join(path), agent.join(path)).unwrap();
        failure(&agent, &["working", "list"]);
        failure(&agent, &["working", "show", "trip"]);
        failure(&agent, &["context", "--working", "trip"]);
        rejected(save(&agent, "new", b"no", None));
        success(&agent, &["context"]);
    }
    assert_eq!(success(&root.join("other"), &["working", "list"]), "trip\n");
}

#[test]
fn remove_requires_matching_revision_and_protects_concurrent_updates() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(root, &["init", "."]);
    let first = saved(save(root, "trip", b"initial", None));
    let second = saved(save(root, "trip", b"updated", Some(&first)));

    // 古い版では削除を拒否し、更新済みの作業メモを保護する。
    assert!(
        failure(root, &["working", "remove", "trip", "--if-match", &first]).contains("読み直し")
    );
    assert_eq!(success(root, &["working", "show", "trip"]), "updated");

    // 最新の版が一致すれば削除できる。
    assert!(
        success(root, &["working", "remove", "trip", "--if-match", &second]).contains("trip.md")
    );
    assert_eq!(success(root, &["working", "list"]), "");
    failure(root, &["working", "remove", "trip", "--if-match", &second]);
}
