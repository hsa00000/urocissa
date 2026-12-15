use icu_collator::{
    Collator, CollatorBorrowed, CollatorPreferences,
    options::{CollatorOptions, Strength},
    preferences::CollationNumericOrdering,
};
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, LazyLock, Mutex, atomic::Ordering};
use std::time::{Duration, Instant};
use tokio::sync::{Semaphore, SemaphorePermit};

use crate::public::db::tree::state::{CacheRecord, SlotRef, TargetSet, TreeState};
use crate::public::db::tree::{TREE, VERSION_COUNT_TIMESTAMP};
use crate::public::db::write_behind::WRITE_BEHIND;
use crate::public::structure::abstract_data::AbstractData;
use crate::public::structure::object::next_mutation_timestamp;
use crate::router::fairing::{guard_read_only_mode::GuardReadOnlyMode, guard_share::GuardShare};
use crate::router::selection::{SelectionDescriptor, resolve_selection};
use crate::router::{AppError, AppResult, ErrorKind, GuardResult};
use rocket::serde::{Deserialize, Serialize, json::Json};

const PAGE_SIZE: usize = 50;
const MIN_TIMESTAMP: i64 = -62_135_596_800_000;
const MAX_TIMESTAMP: i64 = 253_402_300_799_999;
static OPEN: Semaphore = Semaphore::const_new(8);
static BUILDERS: Semaphore = Semaphore::const_new(2);
// Account for retained rows and transient sorting space, in KiB.
static MEMORY: Semaphore = Semaphore::const_new(768 * 1024);

fn reserve_memory(bytes: usize) -> AppResult<SemaphorePermit<'static>> {
    let kib = u32::try_from(bytes.div_ceil(1024)).unwrap_or(u32::MAX);
    MEMORY
        .try_acquire_many(kib)
        .map_err(|_| conflict("preview memory limit exceeded; select fewer items"))
}
const LIFETIME: Duration = Duration::from_mins(15);
static PREVIEWS: LazyLock<Mutex<HashMap<String, Arc<Preview>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    #[serde(skip)]
    slot: SlotRef,
    filename: String,
    timestamp: i64,
    reorder_timestamp: i64,
    automatic_timestamp: Option<i64>,
}

struct Preview {
    _slot: SemaphorePermit<'static>,
    _memory: SemaphorePermit<'static>,
    manual_count: usize,
    min_timestamp: Option<i64>,
    max_timestamp: Option<i64>,
    created: Instant,
    identity_epoch: u64,
    rows: Vec<Row>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewRequest {
    timestamp: i64,
    selection: SelectionDescriptor,
    sort_key: SortKey,
    descending: bool,
    previous_anchor: Option<PreviousAnchor>,
    locale: Option<String>,
}

#[derive(Deserialize)]
struct PreviousAnchor {
    token: String,
    index: usize,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
enum SortKey {
    Filename,
    Timestamp,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewPage {
    manual_count: usize,
    min_timestamp: Option<i64>,
    max_timestamp: Option<i64>,
    token: String,
    total: usize,
    page: usize,
    rows: Vec<Row>,
    anchor_index: Option<usize>,
}

fn conflict(message: &str) -> AppError {
    AppError::new(ErrorKind::Conflict, message)
}
fn internal(error: anyhow::Error) -> AppError {
    AppError::from_err(ErrorKind::Internal, error)
}
fn require_admin(auth: GuardResult<GuardShare>) -> AppResult<()> {
    if !auth?.claims.is_admin() {
        return Err(AppError::new(
            ErrorKind::Auth,
            "timestamp editing requires administrator access",
        ));
    }
    Ok(())
}

fn page(token: String, preview: &Preview, page: usize) -> AppResult<Json<PreviewPage>> {
    let start = page
        .checked_mul(PAGE_SIZE)
        .ok_or_else(|| conflict("invalid preview page"))?;
    if start >= preview.rows.len() && page != 0 {
        return Err(conflict("invalid preview page"));
    }
    Ok(Json(PreviewPage {
        manual_count: preview.manual_count,
        min_timestamp: preview.min_timestamp,
        max_timestamp: preview.max_timestamp,
        token,
        total: preview.rows.len(),
        anchor_index: None,
        page,
        rows: preview
            .rows
            .iter()
            .skip(start)
            .take(PAGE_SIZE)
            .cloned()
            .collect(),
    }))
}

fn preview_filename<'a>(state: &'a TreeState, record: &'a CacheRecord) -> &'a str {
    if let Some(album) = state.albums.get(&record.id) {
        return album.metadata.title.as_deref().unwrap_or("Untitled");
    }
    // get-data keeps only the last alias. A portable database can have paths
    // written by a different OS, so accept either separator.
    record
        .path_aliases
        .last()
        .and_then(|path| path.rsplit(['/', '\\']).next())
        .filter(|name| !name.is_empty())
        .unwrap_or(record.id.as_str())
}

fn resolve_anchor(anchor: &PreviousAnchor) -> AppResult<(u64, Row)> {
    let original = get_preview(&anchor.token)?;
    let row = original
        .rows
        .get(anchor.index)
        .ok_or_else(|| conflict("invalid anchor"))?;
    Ok((original.identity_epoch, row.clone()))
}

#[post("/post/timestamp-preview", data = "<request>")]
pub async fn timestamp_preview(
    auth: GuardResult<GuardShare>,
    read_only: GuardResult<GuardReadOnlyMode>,
    request: Json<PreviewRequest>,
) -> AppResult<Json<PreviewPage>> {
    require_admin(auth)?;
    read_only?;
    let request = request.into_inner();
    // A sorted index is meaningful only inside its original preview. Preserve
    // the selected identity, even if the row moves to a different page.
    let previous = request
        .previous_anchor
        .as_ref()
        .map(resolve_anchor)
        .transpose()?;
    let builder = BUILDERS
        .try_acquire()
        .map_err(|_| conflict("preview builders busy"))?;
    let permit = OPEN
        .try_acquire()
        .map_err(|_| conflict("too many open previews"))?;
    let (preview, anchor_index) = tokio::task::spawn_blocking(move || {
        let _builder = builder;
        let selected = resolve_selection(request.timestamp, request.selection)?;
        let state = TREE
            .state
            .read()
            .map_err(|_| conflict("tree unavailable"))?;
        if state.identity_epoch() != selected.identity_epoch || !selected.targets.is_current(&state)
        {
            return Err(conflict("selection expired; refresh the gallery"));
        }
        let scratch = reserve_memory(
            selected
                .len
                .saturating_mul(size_of::<(Row, arrayvec::ArrayString<64>)>() + size_of::<i64>()),
        )?;
        let bytes = selected.targets.iter().try_fold(0usize, |total, slot| {
            let record = state
                .get(slot)
                .ok_or_else(|| conflict("selection expired"))?;
            Ok::<_, AppError>(
                total
                    .saturating_add(size_of::<Row>() + 16 + preview_filename(&state, record).len()),
            )
        })?;
        let memory = reserve_memory(bytes)?;
        let mut keyed = Vec::with_capacity(selected.len);
        for slot in selected.targets.iter() {
            let record = state
                .get(slot)
                .ok_or_else(|| conflict("selection expired"))?;
            keyed.push((
                Row {
                    slot,
                    filename: preview_filename(&state, record).to_owned(),
                    timestamp: record.timestamp,
                    automatic_timestamp: state.query.automatic_timestamp(slot.index()),
                    reorder_timestamp: 0,
                },
                record.id,
            ));
        }
        let identity_epoch = state.identity_epoch();
        drop(state);
        drop(selected);
        let rows = sort_rows(
            keyed,
            request.sort_key,
            request.descending,
            request.locale.as_deref(),
        )?;
        let min_timestamp = rows.first().map(|row| row.reorder_timestamp);
        let max_timestamp = rows.last().map(|row| row.reorder_timestamp);
        drop(scratch);
        let anchor_index = previous.and_then(|(epoch, original)| {
            if epoch != identity_epoch {
                return None;
            }
            rows.iter().position(|row| {
                row.slot == original.slot
                    && row.timestamp == original.timestamp
                    && row.filename == original.filename
            })
        });
        let preview = Preview {
            _slot: permit,
            _memory: memory,
            manual_count: rows
                .iter()
                .filter(|row| row.automatic_timestamp.is_some())
                .count(),
            min_timestamp,
            max_timestamp,
            created: Instant::now(),
            identity_epoch,
            rows,
        };
        Ok((preview, anchor_index))
    })
    .await
    .map_err(|error| internal(error.into()))??;
    let token = uuid::Uuid::new_v4().to_string();
    let mut result = page(token.clone(), &preview, 0)?;
    result.anchor_index = anchor_index;
    register_preview(token, preview)?;
    Ok(result)
}

fn sort_rows(
    mut keyed: Vec<(Row, arrayvec::ArrayString<64>)>,
    key: SortKey,
    descending: bool,
    locale: Option<&str>,
) -> AppResult<Vec<Row>> {
    let collator = match key {
        SortKey::Filename => Some(filename_collator(locale.unwrap_or("en"))?),
        SortKey::Timestamp => None,
    };
    keyed.sort_unstable_by(|(a, aid), (b, bid)| {
        let ordering = match &collator {
            Some(collator) => collator.compare(&a.filename, &b.filename),
            None => a.timestamp.cmp(&b.timestamp),
        };
        let ordering = if descending {
            ordering.reverse()
        } else {
            ordering
        };
        ordering.then_with(|| aid.cmp(bid))
    });
    let mut rows = Vec::with_capacity(keyed.len());
    rows.extend(keyed.into_iter().map(|(row, _)| row));
    let mut timestamps = rows.iter().map(|row| row.timestamp).collect::<Vec<_>>();
    match key {
        SortKey::Filename => timestamps.sort_unstable(),
        SortKey::Timestamp if descending => timestamps.reverse(),
        SortKey::Timestamp => {}
    }
    for (row, timestamp) in rows.iter_mut().zip(timestamps) {
        row.reorder_timestamp = timestamp;
    }
    Ok(rows)
}

fn register_preview(token: String, preview: Preview) -> AppResult<()> {
    let mut previews = PREVIEWS
        .lock()
        .map_err(|_| conflict("preview unavailable"))?;
    previews.retain(|_, value| value.created.elapsed() < LIFETIME);
    previews.insert(token.clone(), Arc::new(preview));
    drop(previews);
    // A browser that disappears without DELETE must not pin a large selection
    // until the next preview request.
    tokio::spawn(async move {
        tokio::time::sleep(LIFETIME).await;
        if let Ok(mut previews) = PREVIEWS.lock() {
            previews.remove(&token);
        }
    });
    Ok(())
}

fn get_preview(token: &str) -> AppResult<Arc<Preview>> {
    let mut previews = PREVIEWS
        .lock()
        .map_err(|_| conflict("preview unavailable"))?;
    previews.retain(|_, value| value.created.elapsed() < LIFETIME);
    previews
        .get(token)
        .cloned()
        .ok_or_else(|| conflict("preview expired; prepare a new preview"))
}

#[get("/get/timestamp-preview?<token>&<page_number>")]
pub fn timestamp_preview_page(
    auth: GuardResult<GuardShare>,
    token: &str,
    page_number: usize,
) -> AppResult<Json<PreviewPage>> {
    require_admin(auth)?;
    page(token.to_owned(), get_preview(token)?.as_ref(), page_number)
}

#[delete("/delete/timestamp-preview?<token>")]
pub fn delete_timestamp_preview(auth: GuardResult<GuardShare>, token: &str) -> AppResult<()> {
    require_admin(auth)?;
    remove_preview(token)
}

fn remove_preview(token: &str) -> AppResult<()> {
    PREVIEWS
        .lock()
        .map_err(|_| conflict("preview unavailable"))?
        .remove(token);
    Ok(())
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    Reorder,
    Uniform,
    Incremental,
    Shift,
    Clear,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditRequest {
    token: String,
    mode: Mode,
    base_timestamp: i64,
    interval_ms: i64,
    anchor: Option<usize>,
}

fn timestamps(preview: &Preview, request: &EditRequest) -> AppResult<HashMap<SlotRef, i64>> {
    if preview.rows.is_empty() {
        return Err(AppError::new(
            ErrorKind::InvalidInput,
            "select at least one item",
        ));
    }
    let anchor = request.anchor.and_then(|index| preview.rows.get(index));
    if matches!(request.mode, Mode::Shift) && anchor.is_none() {
        return Err(AppError::new(ErrorKind::InvalidInput, "select an anchor"));
    }
    if matches!(request.mode, Mode::Incremental) && request.interval_ms <= 0 {
        return Err(AppError::new(
            ErrorKind::InvalidInput,
            "interval must be positive",
        ));
    }
    preview
        .rows
        .iter()
        .enumerate()
        .filter_map(|(index, row)| {
            let value = match request.mode {
                // Clearing must remove the override even if both dates are equal.
                Mode::Clear => return row.automatic_timestamp.map(|time| Ok((row.slot, time))),
                Mode::Reorder => Some(row.reorder_timestamp),
                Mode::Uniform => Some(request.base_timestamp),
                Mode::Incremental => i64::try_from(index)
                    .ok()
                    .and_then(|index| index.checked_mul(request.interval_ms))
                    .and_then(|offset| request.base_timestamp.checked_add(offset)),
                Mode::Shift => request
                    .base_timestamp
                    .checked_sub(anchor.unwrap().timestamp)
                    .and_then(|offset| row.timestamp.checked_add(offset)),
            }
            .filter(|value| (MIN_TIMESTAMP..=MAX_TIMESTAMP).contains(value));
            if value == Some(row.timestamp) {
                return None;
            }
            Some(
                value.map(|value| (row.slot, value)).ok_or_else(|| {
                    AppError::new(ErrorKind::InvalidInput, "timestamp out of range")
                }),
            )
        })
        .collect()
}

#[put("/put/edit_timestamps", data = "<request>")]
pub async fn edit_timestamps(
    auth: GuardResult<GuardShare>,
    read_only: GuardResult<GuardReadOnlyMode>,
    request: Json<EditRequest>,
) -> AppResult<()> {
    require_admin(auth)?;
    read_only?;
    let request = request.into_inner();
    let preview = get_preview(&request.token)?;
    tokio::task::spawn_blocking(move || -> AppResult<()> {
        let _persist = TREE
            .persistence_lock
            .lock()
            .map_err(|_| conflict("storage unavailable"))?;
        // Another request may have consumed or released the snapshot while this
        // request was queued, including an edit that kept the same time.
        get_preview(&request.token)?;
        let clear = matches!(request.mode, Mode::Clear);
        let changes = timestamps(&preview, &request)?;
        let state = TREE
            .state
            .read()
            .map_err(|_| conflict("tree unavailable"))?;
        validate_preview(&state, &preview)?;
        if changes.is_empty() {
            return remove_preview(&request.token);
        }
        let revision = WRITE_BEHIND.edit_revision();
        let epoch = state.structural_epoch();
        let changed_at = next_mutation_timestamp();
        let order = state.timestamp_order(&changes);
        let mut albums = state.albums_with_timestamp_overrides(&changes, changed_at);
        for album in &mut albums {
            if let Some(slot) = state.find(album.object.id.as_str())
                && let Some(timestamp) = changes.get(&slot)
            {
                album.object.timestamp_override_ms = (!clear).then_some(*timestamp);
            }
        }
        let targets = TargetSet::from_slot_refs(changes.keys().copied(), state.arena.capacity());
        let mut album_ids = albums
            .iter()
            .map(|album| album.object.id)
            .collect::<BTreeSet<_>>();
        // Selected albums can have pending AlbumReplace operations even when
        // none of their members were selected. Retire those persisted overlays too.
        let mut records = Vec::with_capacity(changes.len());
        for (slot, timestamp) in &changes {
            let id = state.get(*slot).unwrap().id;
            records.push((id, *slot, *timestamp));
            if state.albums.contains_key(&id) {
                album_ids.insert(id);
            }
        }
        drop(state);
        records.sort_unstable_by_key(|record| record.0);
        // Stage in one uncommitted transaction without excluding gallery readers.
        // Returning the guard keeps publication exclusive across redb commit.
        let mut state = TREE.store.write(|writer| -> AppResult<_> {
            for (id, slot, timestamp) in records {
                let durable = writer.get_stored(id.as_str())?;
                let mut data = WRITE_BEHIND
                    .logical_stored_for_slot(slot, id.as_str(), durable)
                    .ok_or_else(|| conflict("selected object disappeared"))?;
                data.timestamp_override_ms = (!clear).then_some(timestamp);
                let object = data.object_mut();
                object.update_at = object.update_at.max(changed_at);
                writer.insert_stored_at(id.as_str(), data)?;
            }
            for album in &albums {
                writer.insert(&AbstractData::Album(album.clone()))?;
            }
            let state = TREE
                .state
                .write()
                .map_err(|_| conflict("tree unavailable"))?;
            if state.identity_epoch() != preview.identity_epoch
                || state.structural_epoch() != epoch
                || WRITE_BEHIND.edit_revision() != revision
            {
                return Err(conflict("gallery changed during timestamp edit; retry"));
            }
            Ok(state)
        })?;
        WRITE_BEHIND.cancel_published_media(&targets, &album_ids);
        state.publish_timestamp_overrides(&changes, albums, changed_at, order, clear);
        VERSION_COUNT_TIMESTAMP.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut previews) = PREVIEWS.lock() {
            previews.remove(&request.token);
        }
        Ok(())
    })
    .await
    .map_err(|error| internal(error.into()))?
}

fn validate_preview(state: &TreeState, preview: &Preview) -> AppResult<()> {
    if state.identity_epoch() != preview.identity_epoch
        || preview.rows.iter().any(|row| {
            state.get(row.slot).is_none_or(|record| {
                record.timestamp != row.timestamp
                    || state.query.automatic_timestamp(row.slot.index()) != row.automatic_timestamp
                    || preview_filename(state, record) != row.filename
            })
        })
    {
        return Err(conflict(
            "items changed since preview; prepare a new preview",
        ));
    }
    Ok(())
}

fn filename_collator(locale: &str) -> AppResult<CollatorBorrowed<'static>> {
    let locale = locale
        .parse::<icu_locale_core::Locale>()
        .map_err(|_| AppError::new(ErrorKind::InvalidInput, "invalid sort locale"))?;
    let mut prefs = CollatorPreferences::from(locale);
    prefs.numeric_ordering = Some(CollationNumericOrdering::True);
    let mut options = CollatorOptions::default();
    options.strength = Some(Strength::Primary);
    Collator::try_new(prefs, options).map_err(|_| conflict("unsupported sort locale"))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn install_snapshot(timestamp: i64) {
        use crate::public::db::tree_snapshot::{PendingTreeSnapshot, TREE_SNAPSHOT};
        let state = TREE.state.read().unwrap();
        let universe = state.arena.capacity();
        let slots = state.order.iter().copied();
        let snapshot = PendingTreeSnapshot {
            structural_epoch: state.structural_epoch(),
            identity_epoch: state.identity_epoch(),
            selection_epoch: state.selection_epoch(),
            universe,
            ordinals: slots.clone().map(SlotRef::index).collect(),
            targets: TargetSet::from_slot_refs(slots, universe),
            scrollbar: Vec::new(),
        };
        drop(state);
        TREE_SNAPSHOT.in_memory.insert(timestamp, snapshot);
    }

    fn admin() -> GuardShare {
        GuardShare {
            claims: crate::router::claims::claims::Claims::new_admin(),
        }
    }

    async fn preview_all(timestamp: i64, sort_key: SortKey) -> PreviewPage {
        timestamp_preview(
            Ok(admin()),
            Ok(GuardReadOnlyMode),
            Json(PreviewRequest {
                locale: None,
                timestamp,
                selection: SelectionDescriptor::AllExcept {
                    excluded_indices: vec![],
                },
                sort_key,
                descending: false,
                previous_anchor: None,
            }),
        )
        .await
        .unwrap()
        .into_inner()
    }

    fn initialize_endpoint_fixture(root: String) -> SlotRef {
        crate::public::constant::storage::DATA_PATH
            .set(root.into())
            .unwrap();
        crate::public::structure::config::AppConfig::init();
        crate::storage::migration::prepare_storage().unwrap();
        let records = ["timestamp-first", "timestamp-second"].map(|name| {
            let id = arrayvec::ArrayString::<64>::from(name).unwrap();
            AbstractData::Image(crate::public::structure::image::ImageCombined {
                object: crate::public::structure::object::ObjectSchema::new(
                    id,
                    crate::public::structure::object::ObjectType::Image,
                ),
                metadata: crate::public::structure::image::ImageMetadata::new(
                    id,
                    10,
                    20,
                    30,
                    "jpg".into(),
                ),
            })
        });
        TREE.store
            .write(|writer| -> anyhow::Result<()> {
                for record in &records {
                    writer.insert(record)?;
                }
                Ok(())
            })
            .unwrap();
        *TREE.state.write().unwrap() = TreeState::from_records(records);
        let first = TREE.state.read().unwrap().find("timestamp-first").unwrap();
        WRITE_BEHIND.enqueue_reserved(
            crate::public::db::write_behind::DirtyOperation::Description {
                target: first,
                value: Some("pending description".into()),
            },
            0,
        );
        install_snapshot(1234);
        first
    }

    #[tokio::test]
    async fn endpoint_persists_pending_edits_and_rolls_back_missing_records() {
        const ENV: &str = "UROCISSA_TIMESTAMP_TEST_ROOT";
        let Ok(root) = std::env::var(ENV) else {
            let directory = tempfile::tempdir().unwrap();
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "router::put::edit_timestamp::tests::endpoint_persists_pending_edits_and_rolls_back_missing_records", "--nocapture"])
                .env(ENV, directory.path()).status().unwrap();
            assert!(status.success());
            return;
        };
        let first_slot = initialize_endpoint_fixture(root);
        verify_unchanged().await;
        verify_pending_and_rollback(first_slot).await;
        verify_paged_reorder().await;
        verify_paged_clear().await;
    }

    async fn verify_unchanged() {
        // The isolated process has no other previews. Saturate admission and
        // verify rejection before the (deliberately invalid) snapshot lookup.
        let permits = OPEN.try_acquire_many(8).unwrap();
        let result = timestamp_preview(
            Ok(admin()),
            Ok(GuardReadOnlyMode),
            Json(PreviewRequest {
                timestamp: -1,
                selection: SelectionDescriptor::explicit(vec![0]),
                sort_key: SortKey::Timestamp,
                descending: false,
                previous_anchor: None,
                locale: None,
            }),
        )
        .await;
        assert!(
            result
                .err()
                .unwrap()
                .to_string()
                .contains("too many open previews")
        );
        drop(permits);
        let unchanged = preview_all(1234, SortKey::Timestamp).await;
        let epoch = TREE.state.read().unwrap().structural_epoch();
        edit_timestamps(
            Ok(admin()),
            Ok(GuardReadOnlyMode),
            Json(EditRequest {
                token: unchanged.token.clone(),
                mode: Mode::Reorder,
                base_timestamp: 0,
                interval_ms: 0,
                anchor: None,
            }),
        )
        .await
        .unwrap();
        assert!(get_preview(&unchanged.token).is_err());
        assert_eq!(TREE.state.read().unwrap().structural_epoch(), epoch);
        assert_eq!(WRITE_BEHIND.status().pending_operations, 1);
        assert_eq!(
            TREE.store
                .reader()
                .unwrap()
                .get("timestamp-first")
                .unwrap()
                .unwrap()
                .into_value()
                .timestamp_override_ms(),
            None
        );
    }

    async fn verify_pending_and_rollback(first_slot: SlotRef) {
        let request = |token: &str, base| {
            Json(EditRequest {
                token: token.into(),
                mode: Mode::Uniform,
                base_timestamp: base,
                interval_ms: 0,
                anchor: None,
            })
        };
        let before = preview_all(1234, SortKey::Timestamp).await;
        let stale = preview_all(1234, SortKey::Filename).await;
        edit_timestamps(
            Ok(admin()),
            Ok(GuardReadOnlyMode),
            request(&before.token, 123),
        )
        .await
        .unwrap();
        assert!(get_preview(&before.token).is_err());
        let first = TREE
            .store
            .reader()
            .unwrap()
            .get("timestamp-first")
            .unwrap()
            .unwrap()
            .into_value();
        assert_eq!(first.timestamp_override_ms(), Some(123));
        let AbstractData::Image(first) = first else {
            panic!("expected image");
        };
        assert_eq!(
            first.object.description.as_deref(),
            Some("pending description")
        );
        assert_eq!(
            TREE.state
                .read()
                .unwrap()
                .get(first_slot)
                .unwrap()
                .timestamp,
            123
        );
        assert_eq!(WRITE_BEHIND.status().pending_operations, 0);

        // A stale preview is rejected without changing the committed value.
        assert!(
            edit_timestamps(
                Ok(admin()),
                Ok(GuardReadOnlyMode),
                request(&stale.token, 999)
            )
            .await
            .is_err()
        );
        // Force a failure inside the transaction, after identity validation:
        // regardless of hash iteration order, no partial timestamp may commit.
        TREE.store
            .write(|writer| writer.remove("timestamp-second"))
            .unwrap();
        let missing = preview_all(1234, SortKey::Timestamp).await;
        assert!(
            edit_timestamps(
                Ok(admin()),
                Ok(GuardReadOnlyMode),
                request(&missing.token, 999)
            )
            .await
            .is_err()
        );
        assert_eq!(
            TREE.store
                .reader()
                .unwrap()
                .get("timestamp-first")
                .unwrap()
                .unwrap()
                .into_value()
                .timestamp_override_ms(),
            Some(123)
        );
        assert_eq!(
            TREE.state
                .read()
                .unwrap()
                .get(first_slot)
                .unwrap()
                .timestamp,
            123
        );
    }

    fn initialize_paged_fixture() {
        use crate::public::structure::{
            common::FileModify,
            image::{ImageCombined, ImageMetadata},
            object::{ObjectSchema, ObjectType},
        };
        let records = (1..=103)
            .map(|number| {
                let id = arrayvec::ArrayString::from(&format!("photo-{number}")).unwrap();
                let mut metadata = ImageMetadata::new(id, 20, 30, 40, "jpg".into());
                metadata.alias = vec![
                    FileModify {
                        file: "old.jpg".into(),
                        ..FileModify::default()
                    },
                    FileModify {
                        file: format!("photos\\IMG_{number}.jpg"),
                        modified: 104 - number,
                        ..FileModify::default()
                    },
                ];
                AbstractData::Image(ImageCombined {
                    object: ObjectSchema::new(id, ObjectType::Image),
                    metadata,
                })
            })
            .collect::<Vec<_>>();
        TREE.store
            .write(|writer| -> anyhow::Result<()> {
                for record in &records {
                    writer.insert(record)?;
                }
                Ok(())
            })
            .unwrap();
        *TREE.state.write().unwrap() = TreeState::from_records(records);
        install_snapshot(2345);
    }

    async fn verify_paged_reorder() {
        initialize_paged_fixture();
        let preview = preview_all(2345, SortKey::Filename).await;
        assert_eq!(preview.total, 103);
        assert_eq!(preview.rows[1].filename, "IMG_2.jpg");
        assert_eq!(preview.rows[1].timestamp, 102);
        let end = timestamp_preview_page(Ok(admin()), &preview.token, 2).unwrap();
        assert_eq!(end.rows.len(), 3);
        assert_eq!(end.rows[0].filename, "IMG_101.jpg");
        assert_eq!(end.rows[0].reorder_timestamp, 101);
        let resorted = timestamp_preview(
            Ok(admin()),
            Ok(GuardReadOnlyMode),
            Json(PreviewRequest {
                locale: Some("zh-TW".into()),
                timestamp: 2345,
                selection: SelectionDescriptor::AllExcept {
                    excluded_indices: vec![],
                },
                sort_key: SortKey::Timestamp,
                descending: false,
                previous_anchor: Some(PreviousAnchor {
                    token: preview.token.clone(),
                    index: 100,
                }),
            }),
        )
        .await
        .unwrap();
        assert_eq!(resorted.anchor_index, Some(2));
        assert_eq!(resorted.rows[2].filename, end.rows[0].filename);
        let request = || {
            Json(EditRequest {
                token: preview.token.clone(),
                mode: Mode::Reorder,
                base_timestamp: 0,
                interval_ms: 0,
                anchor: None,
            })
        };
        let share = GuardShare {
            claims: crate::router::claims::claims::Claims::new_share(
                crate::public::structure::album::ResolvedShare::default(),
            ),
        };
        assert!(
            edit_timestamps(Ok(share), Ok(GuardReadOnlyMode), request())
                .await
                .is_err()
        );
        assert!(
            edit_timestamps(
                Ok(admin()),
                Err(AppError::new(ErrorKind::ReadOnlyMode, "read only")),
                request()
            )
            .await
            .is_err()
        );
        edit_timestamps(Ok(admin()), Ok(GuardReadOnlyMode), request())
            .await
            .unwrap();
        let reader = TREE.store.reader().unwrap();
        for number in 1..=103 {
            let photo = reader
                .get(&format!("photo-{number}"))
                .unwrap()
                .unwrap()
                .into_value();
            assert_eq!(
                photo.timestamp_override_ms(),
                (number != 52).then_some(number)
            );
            assert_eq!(photo.alias()[1].modified, 104 - number);
        }
    }

    async fn verify_paged_clear() {
        install_snapshot(3456);
        let preview = preview_all(3456, SortKey::Filename).await;
        assert_eq!(preview.manual_count, 102);
        assert_eq!(preview.rows[0].automatic_timestamp, Some(103));
        let middle = timestamp_preview_page(Ok(admin()), &preview.token, 1).unwrap();
        assert_eq!(middle.manual_count, 102);
        assert_eq!(middle.rows[1].automatic_timestamp, None);

        edit_timestamps(
            Ok(admin()),
            Ok(GuardReadOnlyMode),
            Json(EditRequest {
                token: preview.token,
                mode: Mode::Clear,
                base_timestamp: 0,
                interval_ms: 0,
                anchor: None,
            }),
        )
        .await
        .unwrap();

        let reader = TREE.store.reader().unwrap();
        let state = TREE.state.read().unwrap();
        for number in 1..=103 {
            let id = format!("photo-{number}");
            let photo = reader.get(&id).unwrap().unwrap().into_value();
            assert_eq!(photo.timestamp_override_ms(), None);
            let slot = state.find(&id).unwrap();
            let cached = state.get(slot).unwrap();
            assert_eq!(state.query.automatic_timestamp(slot.index()), None);
            assert_eq!(cached.timestamp, 104 - number);
            assert_eq!(
                photo.compute_timestamp(crate::public::constant::DEFAULT_PRIORITY_LIST),
                cached.timestamp
            );
        }
        assert_eq!(state.get(state.order[0]).unwrap().id.as_str(), "photo-1");
    }

    #[test]
    fn clear_skips_automatic_rows_but_removes_equal_value_overrides() {
        let mut preview = fixture();
        let request = EditRequest {
            token: String::new(),
            mode: Mode::Clear,
            base_timestamp: 0,
            interval_ms: 0,
            anchor: None,
        };
        assert!(timestamps(&preview, &request).unwrap().is_empty());
        preview.rows[0].automatic_timestamp = Some(5000);
        assert_eq!(
            timestamps(&preview, &request).unwrap(),
            HashMap::from([(preview.rows[0].slot, 5000)])
        );
    }

    #[test]
    fn preview_rejects_changed_times_deleted_slots_and_rebuilt_trees() {
        use crate::public::structure::{
            album::{AlbumCombined, metadata::AlbumMetadata},
            object::{ObjectSchema, ObjectType},
        };
        let id = arrayvec::ArrayString::<64>::from("preview-object").unwrap();
        let record = AbstractData::Album(AlbumCombined {
            object: ObjectSchema::new(id, ObjectType::Album),
            metadata: AlbumMetadata {
                id,
                ..Default::default()
            },
        });
        let mut state = TreeState::from_records([record.clone()]);
        let slot = state.find(id.as_str()).unwrap();
        let preview = Preview {
            _slot: OPEN.try_acquire().unwrap(),
            _memory: reserve_memory(128).unwrap(),
            manual_count: 0,
            min_timestamp: Some(0),
            max_timestamp: Some(0),
            created: Instant::now(),
            identity_epoch: state.identity_epoch(),
            rows: vec![Row {
                slot,
                filename: "Untitled".into(),
                automatic_timestamp: None,
                timestamp: 0,
                reorder_timestamp: 0,
            }],
        };
        assert!(validate_preview(&state, &preview).is_ok());
        assert!(validate_preview(&TreeState::from_records([record]), &preview).is_err());
        state.publish_timestamp_overrides(&HashMap::from([(slot, 123)]), vec![], 999, None, false);
        assert!(validate_preview(&state, &preview).is_err());
        state.remove(slot);
        assert!(validate_preview(&state, &preview).is_err());
    }
    fn fixture() -> Preview {
        Preview {
            _slot: OPEN.try_acquire().unwrap(),
            _memory: reserve_memory(256).unwrap(),
            manual_count: 0,
            min_timestamp: Some(1000),
            max_timestamp: Some(5000),
            created: Instant::now(),
            identity_epoch: 1,
            rows: vec![
                Row {
                    slot: SlotRef::new(1, 1),
                    filename: "b".into(),
                    automatic_timestamp: None,
                    timestamp: 5000,
                    reorder_timestamp: 1000,
                },
                Row {
                    slot: SlotRef::new(2, 1),
                    filename: "a".into(),
                    automatic_timestamp: None,
                    timestamp: 1000,
                    reorder_timestamp: 5000,
                },
            ],
        }
    }
    #[test]
    fn modes_preserve_permutation_and_relative_offsets() {
        let preview = fixture();
        let mut request = EditRequest {
            token: String::new(),
            mode: Mode::Reorder,
            base_timestamp: 100,
            interval_ms: 10,
            anchor: Some(1),
        };
        let first = preview.rows[0].slot;
        let second = preview.rows[1].slot;
        assert_eq!(timestamps(&preview, &request).unwrap()[&first], 1000);
        request.mode = Mode::Uniform;
        assert_eq!(timestamps(&preview, &request).unwrap()[&second], 100);
        request.mode = Mode::Incremental;
        assert_eq!(timestamps(&preview, &request).unwrap()[&second], 110);
        request.mode = Mode::Shift;
        let result = timestamps(&preview, &request).unwrap();
        assert_eq!(result[&first], 4100);
        assert_eq!(result[&second], 100);
    }
    #[test]
    fn validates_anchor_interval_and_overflow_before_any_writes() {
        let preview = fixture();
        let mut request = EditRequest {
            token: String::new(),
            mode: Mode::Shift,
            base_timestamp: 0,
            interval_ms: 0,
            anchor: None,
        };
        assert!(timestamps(&preview, &request).is_err());
        request.mode = Mode::Incremental;
        assert!(timestamps(&preview, &request).is_err());
        request.interval_ms = i64::MAX;
        request.base_timestamp = 1;
        assert!(timestamps(&preview, &request).is_err());
        request.mode = Mode::Uniform;
        request.base_timestamp = 0;
        assert_eq!(
            timestamps(&preview, &request).unwrap()[&preview.rows[0].slot],
            0
        );
    }
    #[test]
    fn filenames_sort_numerically_without_integer_overflow() {
        let collator = filename_collator("en-US").unwrap();
        let natural_compare = |a: &str, b: &str| collator.compare(a, b);
        assert!(natural_compare("Été2", "ete02").is_eq());
        assert!(
            filename_collator("sv-SE")
                .unwrap()
                .compare("Ä", "Z")
                .is_gt()
        );
        assert!(natural_compare("IMG_2.jpg", "img_10.jpg").is_lt());
        assert!(natural_compare("a99999999999999999999", "a100000000000000000000").is_lt());
        assert!(natural_compare("photo02", "PHOTO2").is_eq());
    }
    #[test]
    fn shift_rejects_outlying_rows_and_skips_zero_delta() {
        let preview = fixture();
        let mut request = EditRequest {
            token: String::new(),
            mode: Mode::Shift,
            anchor: Some(0),
            base_timestamp: 5000,
            interval_ms: 0,
        };
        assert!(timestamps(&preview, &request).unwrap().is_empty());
        request.base_timestamp = MIN_TIMESTAMP;
        assert!(timestamps(&preview, &request).is_err());
        request.anchor = Some(1);
        request.base_timestamp = MAX_TIMESTAMP;
        assert!(timestamps(&preview, &request).is_err());
        assert!(reserve_memory(769 * 1024 * 1024).is_err());
    }
}
