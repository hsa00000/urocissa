# Dependency baseline — 2026-12-15

This inventory precedes the V7 timestamp work. No dependencies were installed
or upgraded. Keep bitcode 0.6.9 and redb 4.1.0 locked while validating migration.

## Registry inventory

`npm outdated --json` was run sequentially for gallery-frontend, gallery-site,
and performance. Notable installed / registry-latest pairs:

| Package | Installed | Latest reported |
| --- | --- | --- |
| frontend Vue | 3.5.44 | 3.5.47 |
| frontend Vuetify | 4.1.5 | 4.4.0 |
| frontend Pinia | 4.0.2 | 4.1.0 |
| frontend TypeScript | 6.0.3 | 7.0.2 |
| frontend Vitest | 4.1.12 | 5.1.2 |
| frontend vite-plugin-pwa | 1.3.0 | 2.0.0 |
| site Nuxt | 4.5.1 | 4.5.2 |
| performance Playwright | 1.61.1 | 1.66.0 |
| bitcode | 0.6.9 | 0.6.9 |
| redb | 4.1.0 | 5.0.1 |
| Rocket | 0.5.1 | 0.5.4 |
| Tokio | 1.53.0 | 1.54.2 |
| image | 0.25.10 | 0.25.10 |
| reqwest | 0.13.4 | 0.13.5 |
| jsonwebtoken | 10.4.0 | 12.0.0 |

These are registry observations, not recommendations to install every latest version.

## Advisory baseline and follow-up

`npm audit --json` reported:

| Project | Critical | High | Moderate | Low |
| --- | ---: | ---: | ---: | ---: |
| gallery-frontend | 1 | 2 | 13 | 1 |
| gallery-site | 1 | 3 | 18 | 1 |
| performance | 0 | 0 | 0 | 0 |

Examples needing separate dependency remediation: Windows cross-spawn argument
handling, Zod oversized collection validation, follow-redirects credential
handling; site node-forge, tar and ws. Audit counts include transitive packages
and are not a reachability assessment.

`cargo audit --json --no-fetch` used the existing local advisory database (1409
advisories, freshness not established) and reported 19 vulnerability matches,
plus informational warnings. Follow-up must refresh that database and inspect
enabled features/targets and actual call paths. Examples include h2, Rustls,
rustls-webpki, crypto-bigint, ctutils, webbrowser, and zstd dependencies. Some
reports concern optional features, Unix or wasm; do not treat every lockfile
match as a reachable vulnerability. No audit suppression was added.

The registry Nuxt `latest` tag and audit's suggested fixed Nuxt version disagree
(4.5.2 versus 4.7.1). Resolve this against published release/version metadata
before changing Nuxt; do not blindly run `audit fix --force`.

## Validation baseline

Before storage edits, `cargo test --locked --offline storage:: --
--test-threads=1` passed all 20 selected tests.

During subsequent verification, the performance feature required downloading
the already-locked `ntapi 0.4.3` and `sysinfo 0.38.4` into Cargo's cache.
Manifests and lockfiles remained unchanged.
