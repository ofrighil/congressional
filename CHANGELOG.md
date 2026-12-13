# Changelog

All notable changes to this project are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html). The Rust crates and the Python package share one version.

## [Unreleased]

## [0.1.0] - 2026-12-13

### Added

- `congressional-core`: sans-IO core for the Congress.gov API v3: typed endpoints for congresses, members, and sponsored legislation; canonical URLs; pagination; retry and pacing policies; name, party, and state parsers.
- `congressional`: blocking HTTP client (ureq), domain model, and network service.
- `congressional-cache`: SQLite cache with freshness rules and an offline mode.
- `congressional-report`: per-member PDF report rendered with Typst.
- `congressional-cli`: the `congressional` command: `refresh`, `members`, `search`, `member`, `report`, with `--offline`, `--no-cache`, and `--json`.
- Python package `congressional` (CPython 3.14+): `Client` with typed, frozen dataclasses.

[Unreleased]: https://github.com/ofrighil/congressional/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/ofrighil/congressional/releases/tag/v0.1.0
