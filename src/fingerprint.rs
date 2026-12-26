use crate::scanner::Repo;
use rayon::prelude::*;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// What is known about one repo.
#[derive(Debug, Clone)]
pub struct Fingerprint {
    pub repo_name: String,
    pub repo_path: String,
    /// One BLAKE3 hash per file, over its relative path and its content.
    /// `None` if any file could not be read: the content is then not known.
    pub files: Option<BTreeSet<[u8; 32]>>,
    pub test_count: u32,
    pub source_file_count: u32,
    pub has_readme: bool,
    pub commit_count: u32,
}

/// Compute the fingerprints of all repos in parallel.
pub fn compute_all(repos: &[Repo]) -> Vec<Fingerprint> {
    repos.par_iter().map(compute_fingerprint).collect()
}

pub fn compute_fingerprint(repo: &Repo) -> Fingerprint {
    let mut fp = Fingerprint {
        repo_name: repo.name.clone(),
        repo_path: repo.path.to_string_lossy().into_owned(),
        files: None,
        test_count: 0,
        source_file_count: 0,
        has_readme: ["README.md", "README", "readme.md"]
            .iter()
            .any(|n| repo.path.join(n).exists()),
        commit_count: count_commits(&repo.path),
    };
    match read_files(&repo.path, &mut fp) {
        Ok(files) => fp.files = Some(files),
        Err(e) => eprintln!("warning: {}: not compared: {e}", repo.name),
    }
    fp
}

/// Every file and link, except git data and the `target` and `node_modules`
/// build folders.
fn read_files(root: &Path, fp: &mut Fingerprint) -> std::io::Result<BTreeSet<[u8; 32]>> {
    let mut files = BTreeSet::new();
    let walk = walkdir::WalkDir::new(root).into_iter().filter_entry(|e| {
        let name = e.file_name();
        e.depth() == 0 || (name != ".git" && name != "target" && name != "node_modules")
    });
    for entry in walk {
        let entry = entry?;
        let path = entry.path();
        let relative = path.strip_prefix(root).unwrap_or(path).as_os_str();
        let mut content = blake3::Hasher::new();
        let kind = if entry.file_type().is_symlink() {
            content.update(fs::read_link(path)?.as_os_str().as_encoded_bytes());
            1
        } else if entry.file_type().is_file() {
            content.update_reader(fs::File::open(path)?)?;
            count_source(path, fp)?;
            0
        } else {
            continue;
        };
        let mut hasher = blake3::Hasher::new();
        hasher.update(&[kind]);
        hasher.update(&(relative.len() as u64).to_le_bytes());
        hasher.update(relative.as_encoded_bytes());
        hasher.update(content.finalize().as_bytes());
        files.insert(*hasher.finalize().as_bytes());
    }
    Ok(files)
}

/// Count source files and test functions, used to choose which copy to keep.
fn count_source(path: &Path, fp: &mut Fingerprint) -> std::io::Result<()> {
    const SOURCE: [&str; 12] = [
        "rs", "ts", "js", "py", "go", "java", "c", "cpp", "h", "hpp", "rb", "sh",
    ];
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if !SOURCE.contains(&ext) {
        return Ok(());
    }
    fp.source_file_count = fp.source_file_count.saturating_add(1);
    // Very large files are generated code; do not read them into memory.
    if fs::metadata(path)?.len() > 2 * 1024 * 1024 {
        return Ok(());
    }
    let bytes = fs::read(path)?;
    let tests = String::from_utf8_lossy(&bytes)
        .lines()
        .map(str::trim)
        .filter(|l| {
            [
                "#[test]",
                "#[tokio::test]",
                "test(",
                "it(",
                "def test_",
                "func Test",
            ]
            .iter()
            .any(|p| l.starts_with(p))
        })
        .count();
    fp.test_count = fp.test_count.saturating_add(tests as u32);
    Ok(())
}

fn count_commits(path: &Path) -> u32 {
    let output = std::process::Command::new("git")
        .arg("--git-dir")
        .arg(path.join(".git"))
        .args(["rev-list", "--count", "HEAD"])
        .output();
    match output {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout)
            .trim()
            .parse()
            .unwrap_or(0),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fingerprint(files: &[(&str, &str)]) -> Fingerprint {
        let dir = tempfile::tempdir().unwrap();
        for (name, text) in files {
            let path = dir.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        compute_fingerprint(&Repo {
            path: dir.path().to_path_buf(),
            name: "r".into(),
        })
    }

    #[test]
    fn hashes_depend_on_path_and_content_only() {
        let a = fingerprint(&[("src/a.rs", "1"), ("notes.md", "2")]);
        let same = fingerprint(&[("notes.md", "2"), ("src/a.rs", "1"), ("target/x", "3")]);
        let moved = fingerprint(&[("src/b.rs", "1"), ("notes.md", "2")]);
        assert_eq!(a.files, same.files);
        assert_ne!(a.files, moved.files);
    }

    #[test]
    fn deep_files_are_compared_and_tests_counted() {
        let fp = fingerprint(&[("a/b/c/d/e/f/g.rs", "#[test]\nfn t() {}\n")]);
        assert_eq!(fp.files.map(|f| f.len()), Some(1));
        assert_eq!((fp.source_file_count, fp.test_count), (1, 1));
    }
}
