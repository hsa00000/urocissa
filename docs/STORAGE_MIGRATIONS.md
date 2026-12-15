# Durable storage and timestamp editing

## Current format

`storage/current.rs` selects the current compile-time schema, filename and raw
redb value type. V7 uses `index_v7.redb`, one `records` table, and bitcode 0.6.9.
Its frozen record is a V6 base plus `Option<i64>` timestamp override. V6's wire
declarations and their complete nested type graph remain unchanged.

Runtime `ObjectSchema.timestamp_override_ms` is separate from `update_at`.
`None` retains existing EXIF/filename/modified/scan-time inference (album creation
time for albums). `Some(0)` and negative timestamps are valid overrides. Media
reindexing and video-to-image conversion preserve the override.

## Startup migration

Acquire the OS exclusive lock on `db/migration.lock` before inspecting database
versions or touching staging files. A second startup fails fast. The lock file
stays on disk; the operating system releases ownership on exit, including crashes.

1. Reject known newer numbered database files, and validate the current table if
   it already exists.
2. Otherwise prefer V6 over V5. Unsupported unversioned/V4 files produce an error
   rather than silently starting an empty library.
3. Write bounded 16,384-record batches to `index_v7.redb.migrating`.
4. V5 converts through frozen V6 in memory; no intermediate V6 database is written.
5. Check source/processed/destination counts, commit with Immediate durability,
   and decode-scan the candidate once before publishing.
6. Close the candidate and rename it in the same directory to the current filename.
   Watchers and normal writes begin only after migration.

The previous database is retained. An unclean source may require redb's existing
in-place repair; preservation of the source does not imply byte-for-byte identity
after that repair. The retained source is an upgrade-time snapshot, not a live
backup of subsequent V7 edits.

An incomplete candidate is discarded and restarted only when a supported source
exists. A candidate without its source is reported for investigation.

## Next schema change

- Keep every historical wire type frozen, including enum order and nested fields.
- Add a new frozen record and an explicit owned conversion from its predecessor.
- Update `current.rs` and register the new source in the migration runner.
- Keep normal store/flush paths using `StoredRecord` and raw buffer reuse.
- Add historical-byte fixtures and migration tests for all three record kinds,
  full field preservation, invalid bytes, interruption and reopening.
- Verify decode/build memory and timing with representative data. Do not upgrade
  bitcode or the redb file engine as an incidental part of a schema change.

## Timestamp API

- `POST /post/timestamp-preview`: resolve explicit/all-except selection from its
  immutable gallery snapshot; return the first 50 rows and an opaque token.
  The client sends its resolved `locale`. Every page includes `minTimestamp`
  and `maxTimestamp` over the entire snapshot (null for an empty selection).
  When sorting in Shift mode, `previousAnchor: {token, index}` identifies the
  original row. The response returns its new global `anchorIndex` only if the
  same slot generation, tree identity, filename and timestamp still match.
- `GET /get/timestamp-preview?token=...&page_number=...`: zero-based pages.
- `DELETE /delete/timestamp-preview?token=...`: release a closed/replaced preview.
- `PUT /put/edit_timestamps`: submit token, mode, baseTimestamp, intervalMs, anchor.

All endpoints require administrator authentication; writes also honor read-only
mode. Previews expire after 15 minutes. At most eight are live, including up to
two builders. Reserve a shared 768 MiB estimated row, filename and sort-buffer
budget before copying rows. This is not an RSS limit. Sorting runs outside the
tree lock with ICU4X numeric, primary-strength collation and object-ID ties.
Browser and server ICU data versions may differ. Reorder redistributes the existing ascending timestamp multiset.
Incremental uses the global (not page-local) position. Shift takes a global anchor
index. UTC results must fall within years 1–9999. Unchanged rows retain their
inference/override state. An entirely unchanged batch consumes its token without
writing records, touching album aggregates or invalidating the order.

Submission revalidates preview lifetime, tree identity, slot generations,
displayed filenames (last alias) and original timestamps.
It uses the existing persistence-lock order, incorporates pending write-behind
overlays, commits records and affected album aggregates in one durable transaction,
then retires persisted overlays and publishes one in-memory order change.
Existing covers are retained where valid. Staging reads and writes frozen records
outside the tree lock. The transaction acquires the tree write lock before commit
and aborts if the tree identity, structure or write-behind edit revision changed.
The lock spans commit and publication. Up to four changes use binary search and
in-place moves (copy-on-write for a shared order). Larger edits prepare a merged
order under a shared lock. Durable writers remain serialized by the persistence lock.

The timezone picker displays a fixed GMT offset. City names are search hints,
not historical named-zone/DST conversion. The editor refreshes collection
snapshots after success instead of applying a temporary uniform timestamp.

## Validation of the initial implementation

- Backend storage tests cover direct V5/V6 migration, old-source preservation,
  frozen V7 bytes, full-record conversion and reopening an edited timestamp.
- Timestamp tests cover all four modes, overflow, natural numeric filename sorting,
  stale previews, rebuilt tree identities, album aggregates and stable slots.
- An isolated child-process endpoint test writes only to a temporary database:
  it verifies pending description preservation, stale rejection and rollback when
  a record is missing inside the write transaction. A 103-record selection checks
  natural ordering, cross-page anchor identity, access checks and the persisted
  permutation across all three pages.
- Frontend type checking, ESLint, unit tests and production build passed. The
  build still reports existing Vite configuration, global `:deep` CSS, chunk-size
  and PWA deprecation warnings.
- Rust Clippy with `performance-test` compiles, with existing warnings in
  read_tags, bitmap iteration, config and duration expressions. Strict
  `-D warnings` is therefore not clean.
- A mocked-API browser fixture verified desktop light/dark, live overlay theme
  switching, 390px desktop and mobile layouts, sorting, pagination, anchor
  selection, submission, loading, empty and error states. The batch dialog uses
  95vw up to 1200px with a 7:5 desktop split; the single-item form caps at 400px.
  Scoped styles match the reference's system font, fixed table layout and
  two-line timestamp cells. Vuetify MCP was unavailable; installed 4.1.5
  component source/types were used.
- No real user library was migrated. Million-record timing and the opt-in
  hybrid-scroll gate were not run; the latter was not requested.
