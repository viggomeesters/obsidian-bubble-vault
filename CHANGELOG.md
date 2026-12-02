# Changelog

All notable changes are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- Design document (`docs/design.md`): concepts, profile, actions, the two launcher routes, rules, architecture and roadmap.
- Rust core: profile with versioned defaults, dates and localized day headers (`en`, `nl`), slugs, event package naming, Activity bubble rendering and insertion, the `empty-folder` rule, and the `WriteSet` change model.
- `bvault` CLI: `version`, `profile check`, `check`, `event path` and `bubble` with an atomic, drift-checked write.
- README with hero image, example profile, contributing and security guides.
