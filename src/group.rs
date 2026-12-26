use crate::fingerprint::Fingerprint;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub enum GroupKind {
    ExactDuplicate,
    NearDuplicate,
    Fork,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepoGroup {
    pub kind: GroupKind,
    /// Positions in the fingerprint list.
    pub members: Vec<usize>,
    /// The member to keep.
    pub primary: usize,
    /// Lowest similarity of any member to the primary.
    pub similarity: f64,
}

/// Forks share a base name and at least this part of their files.
const FORK_SIMILARITY: f64 = 0.5;

/// Shared files divided by all files (Jaccard index). Files are the same only
/// if path and content are the same. 0 if either side is empty or unreadable.
pub fn similarity(a: &Fingerprint, b: &Fingerprint) -> f64 {
    match (&a.files, &b.files) {
        (Some(a), Some(b)) if !a.is_empty() && !b.is_empty() => {
            let shared = a.intersection(b).count();
            shared as f64 / (a.len() + b.len() - shared) as f64
        }
        _ => 0.0,
    }
}

/// The repo's folder name without copy suffixes such as `-v2`, `-old` or `-3`.
fn base_name(name: &str) -> &str {
    let mut base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    loop {
        let Some((head, tail)) = base.rsplit_once('-') else {
            return base;
        };
        let number = tail.strip_prefix('v').unwrap_or(tail);
        let is_number = !number.is_empty() && number.bytes().all(|c| c.is_ascii_digit());
        if !is_number && !["copy", "backup", "old", "bak"].contains(&tail) {
            return base;
        }
        base = head;
    }
}

fn score(fp: &Fingerprint) -> u64 {
    u64::from(fp.has_readme) * 100
        + u64::from(fp.commit_count.min(1000))
        + u64::from(fp.test_count) * 10
        + u64::from(fp.source_file_count)
}

/// Group repos around the best-scored ones. Every member is compared directly
/// with the primary of its group, and no repo is both kept and archived.
pub fn group_repos(fps: &[Fingerprint], min_similarity: f64) -> Vec<RepoGroup> {
    let mut order: Vec<usize> = (0..fps.len()).collect();
    order.sort_by_key(|&i| (Reverse(score(&fps[i])), &fps[i].repo_path));

    let mut groups = Vec::new();
    // Repos already listed to be archived.
    let mut gone = BTreeSet::new();
    // Primaries: they stay, so they never join another group.
    let mut kept = BTreeSet::new();
    for kind in [
        GroupKind::ExactDuplicate,
        GroupKind::NearDuplicate,
        GroupKind::Fork,
    ] {
        for &primary in &order {
            if gone.contains(&primary) {
                continue;
            }
            let matches = |i: usize| {
                let s = similarity(&fps[primary], &fps[i]);
                match kind {
                    GroupKind::ExactDuplicate => s == 1.0,
                    GroupKind::NearDuplicate => s >= min_similarity,
                    GroupKind::Fork => {
                        let base = base_name(&fps[primary].repo_name);
                        base.len() >= 3
                            && base == base_name(&fps[i].repo_name)
                            && s >= FORK_SIMILARITY
                    }
                }
            };
            let others: Vec<usize> = order
                .iter()
                .copied()
                .filter(|&i| i != primary && !gone.contains(&i) && !kept.contains(&i) && matches(i))
                .collect();
            if others.is_empty() {
                continue;
            }
            kept.insert(primary);
            gone.extend(others.iter().copied());
            let lowest = others
                .iter()
                .map(|&i| similarity(&fps[primary], &fps[i]))
                .fold(1.0, f64::min);
            let mut members = vec![primary];
            members.extend(others);
            groups.push(RepoGroup {
                kind,
                members,
                primary,
                similarity: lowest,
            });
        }
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fp(name: &str, files: &[u8], commits: u32) -> Fingerprint {
        Fingerprint {
            repo_name: name.to_string(),
            repo_path: format!("/repos/{name}"),
            files: Some(files.iter().map(|&f| [f; 32]).collect()),
            test_count: 0,
            source_file_count: 0,
            has_readme: false,
            commit_count: commits,
        }
    }

    #[test]
    fn base_names() {
        assert_eq!(base_name("x/agent-riff-v2"), "agent-riff");
        assert_eq!(base_name("tool-old-3"), "tool");
        assert_eq!(base_name("well-behaved"), "well-behaved");
        assert_eq!(base_name("parser"), "parser");
    }

    #[test]
    fn exact_near_and_fork() {
        let fps = [
            fp("app", &[1, 2, 3, 4], 9),
            fp("app-copy", &[1, 2, 3, 4], 1),
            fp("app-old", &[1, 2, 3], 1),
            fp("other", &[7, 8], 1),
        ];
        let groups = group_repos(&fps, 0.9);
        let found: Vec<_> = groups.iter().map(|g| (g.kind, g.members.clone())).collect();
        assert_eq!(
            found,
            [
                (GroupKind::ExactDuplicate, vec![0, 1]),
                (GroupKind::Fork, vec![0, 2]),
            ]
        );
    }

    #[test]
    fn random_fleets_keep_the_promises() {
        let mut seed = 7u64;
        let mut next = move |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            (seed >> 33) % n
        };
        for _ in 0..3000 {
            let fps: Vec<Fingerprint> = (0..1 + next(7))
                .map(|i| {
                    let mask = next(32);
                    let files: Vec<u8> = (0..5).filter(|b| mask >> b & 1 == 1).collect();
                    let suffix = ["", "-old", "-v2"][next(3) as usize];
                    let mut f = fp(&format!("d{i}/tool{suffix}"), &files, next(5) as u32);
                    if next(9) == 0 {
                        f.files = None;
                    }
                    f
                })
                .collect();
            let min = [0.6, 0.75, 1.0][next(3) as usize];
            let groups = group_repos(&fps, min);
            let primaries: BTreeSet<usize> = groups.iter().map(|g| g.primary).collect();
            let mut archived = BTreeSet::new();
            for g in &groups {
                for &m in g.members.iter().filter(|&&m| m != g.primary) {
                    assert!(archived.insert(m), "archived twice");
                    assert!(!primaries.contains(&m), "kept and archived");
                    // Similarity counted the slow way.
                    let a = fps[g.primary].files.as_ref().unwrap();
                    let b = fps[m].files.as_ref().unwrap();
                    let all: BTreeSet<_> = a.iter().chain(b).collect();
                    let shared = all.iter().filter(|x| a.contains(**x) && b.contains(**x));
                    let s = shared.count() as f64 / all.len() as f64;
                    match g.kind {
                        GroupKind::ExactDuplicate => assert_eq!(a, b),
                        GroupKind::NearDuplicate => assert!(s >= min),
                        GroupKind::Fork => assert!(s >= FORK_SIMILARITY),
                    }
                }
            }
            // No identical pair is left over.
            for i in 0..fps.len() {
                for j in 0..i {
                    let same = fps[i].files.as_ref().is_some_and(|f| !f.is_empty())
                        && fps[i].files == fps[j].files;
                    assert!(!same || archived.contains(&i) || archived.contains(&j));
                }
            }
        }
    }
}
