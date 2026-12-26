# fleet-dedup

![License](https://img.shields.io/badge/license-MIT-blue)
![Language](https://img.shields.io/badge/language-Rust-orange)
![Part of SuperInstance](https://img.shields.io/badge/part%20of-SuperInstance-blue)

Detect duplicate and near-duplicate repos across a directory tree — BLAKE3 content hashing, shared-file similarity, and a JSON dedup plan of what to review and archive. It only reads; it never changes a repo.

## Overview

When you're managing hundreds of repos (the SuperInstance fleet sits at 562 crates), duplicates accumulate. Copy-paste forks, versioned backups (`-v2`, `-old`, `-bak`), abandoned experiments that share most of their files. `fleet-dedup` scans a directory for git repos, computes content fingerprints using BLAKE3, groups them by exact match / near-duplicate / fork, and outputs a structured JSON plan: keep this, archive that, here's why.

The conservation law **γ + η = C** applies here too — attention spent managing duplicate repos is attention not spent building. This tool compresses fleet hygiene into a single command.

## Installation

```bash
cargo install --path .
```

## Usage

```bash
# Scan a directory for duplicate repos
fleet-dedup /home/user/repos

# Same as above: the tool never acts on the plan
fleet-dedup /home/user/repos --dry-run

# Share of files two repos need in common (0.5-1, default 0.9)
fleet-dedup /home/user/repos --min-similarity 0.8

# Write plan to file instead of stdout
fleet-dedup /home/user/repos --output dedup-plan.json
```

Output:

```
🔍 Scanning /home/user/repos for git repos...
   Found 47 git repos
🔑 Computing fingerprints...
📊 Comparing fingerprints...
📋 Generating dedup plan...
📊 Summary: 3 exact dupes, 2 near-dupes, 1 forks across 47 repos
```

The JSON plan:

```json
{
  "summary": {
    "total_repos": 47,
    "exact_duplicates": 3,
    "near_duplicates": 2,
    "forks": 1,
    "repos_to_keep": 40,
    "repos_to_archive": 7,
    "potential_savings": "14.9% of repos (7/47 repos could be archived)"
  },
  "actions": [
    { "repo": "my-tool", "action": "keep", "reason": "Primary of an exact_duplicate group: best commits, tests and readme score" },
    { "repo": "my-tool-copy", "action": "archive", "reason": "Same files as the primary; check branches and history before archiving" }
  ],
  "duplicateGroups": [...]
}
```

## Architecture

```
fleet-dedup/
├── src/main.rs          CLI entry, orchestrates scan → fingerprint → group → plan
├── src/scanner.rs       scan_repos(): walks directory, finds git repos
├── src/fingerprint.rs   per-file BLAKE3 hashes
├── src/group.rs         Three-pass grouping: exact → near-duplicate → fork
└── src/plan.rs          generate_plan(): builds the JSON dedup plan with actions
```

```
         ┌──────────────────┐
         │  Directory tree   │
         └────────┬─────────┘
                  │ scan_repos()
                  ▼
         ┌──────────────────┐
         │  Vec<Repo>        │  47 git repos found
         └────────┬─────────┘
                  │ compute_all() (parallel, rayon)
                  ▼
    ┌─────────────────────────────────┐
    │       Vec<Fingerprint>          │  one hash per file (path + content),
    └──────────────┬──────────────────┘  tests, commits, readme
                   │ group_repos()
                   ▼
    ┌──────────────────────────────┐
    │  Three passes                │
    │  1. Exact  → same files      │
    │  2. Near   → shared ≥ min    │
    │  3. Forks  → same base name  │
    │     and shared ≥ 0.5         │
    └──────────────┬───────────────┘
                   │ generate_plan()
                   ▼
           ┌──────────────┐
           │  DedupPlan    │  JSON: summary + actions + group details
           └──────────────┘
```

## How repos are compared

All files count, except `.git`, `target` and `node_modules`. Two files are the
same only if their relative path and bytes are the same. Similarity is shared
files divided by all files. Git history and branches are not compared. Empty
repos and repos with unreadable files are never grouped. Links to directories
are not followed.

The primary repo of a group has the best score: has_readme (+100), commit count
(up to 1000), tests × 10, source files. Every other member is compared with it
directly.

## Related Crates

- **dep-audit** — vulnerability and health scoring per crate
- **cross-compile-checker** — cross-platform compat analysis
- **ternary-pack** — data packing in the ternary fleet
- **open-parallel** — distributed fleet coordination

## License

MIT
