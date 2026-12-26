# Changelog

## 0.2.0

### Changed

- Repos are compared by their files, not by counts. `--max-distance` is replaced
  by `--min-similarity`.
- Repos are named by their path below the scanned folder.
- Links to directories are not followed.
- Licence: MIT.

### Fixed

- Repos with unrelated names could be grouped as forks.
- Repos without source files were reported as exact duplicates.
- Different repos with the same file counts were near-duplicates.
- Two folders with the same name were mixed up.
