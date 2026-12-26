use crate::fingerprint::Fingerprint;
use crate::group::{GroupKind, RepoGroup};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub struct DedupPlan {
    pub summary: Summary,
    pub actions: Vec<Action>,
    #[serde(rename = "duplicateGroups")]
    pub duplicate_groups: Vec<DuplicateGroupDetail>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Summary {
    pub total_repos: usize,
    pub exact_duplicates: usize,
    pub near_duplicates: usize,
    pub forks: usize,
    pub repos_to_keep: usize,
    pub repos_to_archive: usize,
    pub potential_savings: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Action {
    pub repo: String,
    pub action: String,
    pub reason: String,
    pub group_id: Option<usize>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DuplicateGroupDetail {
    pub id: usize,
    pub kind: String,
    pub repos: Vec<RepoDetail>,
    pub primary: String,
    pub similarity: f64,
    pub suggestion: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct RepoDetail {
    pub name: String,
    pub path: String,
    pub source_files: u32,
    pub tests: u32,
    pub commits: u32,
    pub has_readme: bool,
}

pub fn generate_plan(groups: &[RepoGroup], fps: &[Fingerprint]) -> DedupPlan {
    let mut actions = Vec::new();
    let mut duplicate_groups = Vec::new();
    let mut archived = 0;
    let count = |kind| groups.iter().filter(|g| g.kind == kind).count();
    // A repo can head more than one group; say "keep" once.
    let mut kept = std::collections::BTreeSet::new();

    for (id, group) in groups.iter().enumerate() {
        let (kind, reason) = match group.kind {
            GroupKind::ExactDuplicate => (
                "exact_duplicate",
                "Same files as the primary; check branches and history before archiving",
            ),
            GroupKind::NearDuplicate => (
                "near_duplicate",
                "Most files are the same as the primary; review the rest before archiving",
            ),
            GroupKind::Fork => (
                "fork",
                "Same base name and half or more of the files; merge unique work first",
            ),
        };
        let primary = &fps[group.primary];
        if kept.insert(group.primary) {
            actions.push(Action {
                repo: primary.repo_name.clone(),
                action: "keep".to_string(),
                reason: format!("Primary of a {kind} group: best commits, tests and readme score"),
                group_id: Some(id),
            });
        }
        for &m in group.members.iter().filter(|&&m| m != group.primary) {
            archived += 1;
            actions.push(Action {
                repo: fps[m].repo_name.clone(),
                action: "archive".to_string(),
                reason: reason.to_string(),
                group_id: Some(id),
            });
        }
        duplicate_groups.push(DuplicateGroupDetail {
            id,
            kind: kind.to_string(),
            repos: group
                .members
                .iter()
                .map(|&m| {
                    let fp = &fps[m];
                    RepoDetail {
                        name: fp.repo_name.clone(),
                        path: fp.repo_path.clone(),
                        source_files: fp.source_file_count,
                        tests: fp.test_count,
                        commits: fp.commit_count,
                        has_readme: fp.has_readme,
                    }
                })
                .collect(),
            primary: primary.repo_name.clone(),
            similarity: group.similarity,
            suggestion: format!("{reason} (primary: {})", primary.repo_name),
        });
    }

    let percent = if fps.is_empty() {
        0.0
    } else {
        archived as f64 / fps.len() as f64 * 100.0
    };
    DedupPlan {
        summary: Summary {
            total_repos: fps.len(),
            exact_duplicates: count(GroupKind::ExactDuplicate),
            near_duplicates: count(GroupKind::NearDuplicate),
            forks: count(GroupKind::Fork),
            repos_to_keep: fps.len() - archived,
            repos_to_archive: archived,
            potential_savings: format!(
                "{percent:.1}% of repos ({archived}/{} could be archived)",
                fps.len()
            ),
        },
        actions,
        duplicate_groups,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::group::GroupKind;

    fn make_fp(name: &str) -> Fingerprint {
        Fingerprint {
            repo_name: name.to_string(),
            repo_path: format!("/repos/{}", name),
            files: None,
            test_count: 5,
            source_file_count: 10,
            has_readme: true,
            commit_count: 42,
        }
    }

    #[test]
    fn test_empty_plan() {
        let plan = generate_plan(&[], &[]);
        assert_eq!(plan.summary.total_repos, 0);
        assert_eq!(plan.actions.len(), 0);
    }

    #[test]
    fn test_single_exact_duplicate_group() {
        let groups = vec![RepoGroup {
            kind: GroupKind::ExactDuplicate,
            members: vec![0, 1],
            primary: 0,
            similarity: 1.0,
        }];
        let fps = vec![make_fp("repo-a"), make_fp("repo-b")];
        let plan = generate_plan(&groups, &fps);
        assert_eq!(plan.summary.exact_duplicates, 1);
        assert_eq!(plan.summary.repos_to_archive, 1);
        assert_eq!(plan.summary.repos_to_keep, 1);
    }

    #[test]
    fn test_keep_action_has_reason() {
        let groups = vec![RepoGroup {
            kind: GroupKind::NearDuplicate,
            members: vec![0, 1],
            primary: 0,
            similarity: 0.95,
        }];
        let fps = vec![make_fp("x"), make_fp("y")];
        let plan = generate_plan(&groups, &fps);
        let keep = plan.actions.iter().find(|a| a.action == "keep").unwrap();
        assert!(!keep.reason.is_empty());
    }

    #[test]
    fn test_archive_action_for_non_primary() {
        let groups = vec![RepoGroup {
            kind: GroupKind::Fork,
            members: vec![0, 1],
            primary: 0,
            similarity: 0.8,
        }];
        let fps = vec![make_fp("main"), make_fp("fork1")];
        let plan = generate_plan(&groups, &fps);
        let archive_actions: Vec<_> = plan
            .actions
            .iter()
            .filter(|a| a.action == "archive")
            .collect();
        assert_eq!(archive_actions.len(), 1);
        assert_eq!(archive_actions[0].repo, "fork1");
    }

    #[test]
    fn test_savings_percentage() {
        // 4 repos, 1 pair of exact duplicates → 1 archive
        let groups = vec![RepoGroup {
            kind: GroupKind::ExactDuplicate,
            members: vec![0, 1],
            primary: 0,
            similarity: 1.0,
        }];
        let fps = vec![make_fp("a"), make_fp("b"), make_fp("c"), make_fp("d")];
        let plan = generate_plan(&groups, &fps);
        assert!(plan.summary.potential_savings.contains("25.0%"));
    }
}
