use std::path::Path;
use std::process::Command;

fn repo(root: &Path, name: &str, files: &[(&str, &str)]) {
    let dir = root.join(name);
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    for (path, text) in files {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

/// Names of the repos the plan says to archive.
fn archived(root: &Path) -> Vec<String> {
    let out = Command::new(env!("CARGO_BIN_EXE_fleet-dedup"))
        .arg(root)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let plan: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    plan["actions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["action"] == "archive")
        .map(|a| a["repo"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn unrelated_names_are_not_forks() {
    let t = tempfile::tempdir().unwrap();
    repo(t.path(), "parser", &[("a.rs", "fn parse() {}")]);
    repo(t.path(), "website", &[("b.rs", "fn page() {}")]);
    assert_eq!(archived(t.path()), Vec::<String>::new());
}

#[test]
fn repos_without_source_files_are_compared_by_their_files() {
    let t = tempfile::tempdir().unwrap();
    repo(t.path(), "recipes", &[("bread.md", "flour")]);
    repo(t.path(), "minutes", &[("monday.txt", "we met")]);
    repo(t.path(), "empty-one", &[]);
    repo(t.path(), "empty-two", &[]);
    assert_eq!(archived(t.path()), Vec::<String>::new());
}

#[test]
fn repos_with_different_content_are_not_near_duplicates() {
    let t = tempfile::tempdir().unwrap();
    repo(
        t.path(),
        "alpha",
        &[("a.rs", "fn alpha() {}"), ("b.rs", "1")],
    );
    repo(
        t.path(),
        "omega",
        &[("x.rs", "fn omega() {}"), ("y.rs", "2")],
    );
    assert_eq!(archived(t.path()), Vec::<String>::new());
}

#[test]
fn same_directory_name_in_two_places() {
    let t = tempfile::tempdir().unwrap();
    repo(t.path(), "one/foo", &[("a.rs", "same")]);
    repo(t.path(), "two/foo", &[("a.rs", "same")]);
    let gone = archived(t.path());
    assert_eq!(gone.len(), 1);
    assert!(gone[0] == "one/foo" || gone[0] == "two/foo", "{gone:?}");
}

#[cfg(unix)]
#[test]
fn a_link_to_a_directory_is_not_a_second_repo() {
    let t = tempfile::tempdir().unwrap();
    repo(t.path(), "real", &[("a.rs", "x")]);
    std::os::unix::fs::symlink(t.path().join("real"), t.path().join("link")).unwrap();
    assert_eq!(archived(t.path()), Vec::<String>::new());
}
