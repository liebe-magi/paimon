use std::{
    path::Path,
    process::{Command, Output},
};

fn run(cwd: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_paimon"))
        .current_dir(cwd)
        .args(args)
        .output()
        .unwrap()
}

pub fn success(cwd: &Path, args: &[&str]) -> String {
    let result = run(cwd, args);
    assert!(result.status.success(), "{args:?}: {result:?}");
    assert!(result.stderr.is_empty(), "{result:?}");
    String::from_utf8(result.stdout).unwrap()
}

pub fn failure(cwd: &Path, args: &[&str]) -> String {
    let result = run(cwd, args);
    assert!(!result.status.success(), "{args:?}: {result:?}");
    assert!(result.stdout.is_empty(), "{result:?}");
    assert!(!result.stderr.is_empty());
    String::from_utf8(result.stderr).unwrap()
}
