use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, LazyLock, Mutex, atomic::Ordering};
use std::time::{Duration, Instant};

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
}

struct Preview {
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
    let previous = if let Some(anchor) = request.previous_anchor {
        let original = get_preview(&anchor.token)?;
        let row = original
            .rows
            .get(anchor.index)
            .ok_or_else(|| conflict("invalid anchor"))?;
        Some((original.identity_epoch, row.clone()))
    } else {
        None
    };
    let (preview, anchor_index) = tokio::task::spawn_blocking(move || {
        let selected = resolve_selection(request.timestamp, request.selection)?;
        let state = TREE
            .state
            .read()
            .map_err(|_| conflict("tree unavailable"))?;
        if state.identity_epoch() != selected.identity_epoch || !selected.targets.is_current(&state)
        {
            return Err(conflict("selection expired; refresh the gallery"));
        }
        let mut rows = Vec::with_capacity(selected.len);
        for slot in selected.targets.iter() {
            let record = state
                .get(slot)
                .ok_or_else(|| conflict("selection expired"))?;
            rows.push(Row {
                slot,
                filename: preview_filename(&state, record).to_owned(),
                timestamp: record.timestamp,
                reorder_timestamp: 0,
            });
        }
        rows.sort_unstable_by(|a, b| {
            let ordering = match request.sort_key {
                SortKey::Filename => natural_compare(&a.filename, &b.filename),
                SortKey::Timestamp => a.timestamp.cmp(&b.timestamp),
            };
            let ordering = if request.descending {
                ordering.reverse()
            } else {
                ordering
            };
            ordering.then_with(|| {
                state
                    .get(a.slot)
                    .unwrap()
                    .id
                    .cmp(&state.get(b.slot).unwrap().id)
            })
        });
        let identity_epoch = state.identity_epoch();
        drop(state);
        let mut timestamps = rows.iter().map(|row| row.timestamp).collect::<Vec<_>>();
        match request.sort_key {
            SortKey::Filename => timestamps.sort_unstable(),
            SortKey::Timestamp if request.descending => timestamps.reverse(),
            SortKey::Timestamp => {}
        }
        for (row, timestamp) in rows.iter_mut().zip(timestamps) {
            row.reorder_timestamp = timestamp;
        }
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

fn register_preview(token: String, preview: Preview) -> AppResult<()> {
    let mut previews = PREVIEWS
        .lock()
        .map_err(|_| conflict("preview unavailable"))?;
    previews.retain(|_, value| value.created.elapsed() < LIFETIME);
    if previews.len() >= 8 {
        return Err(conflict("too many open previews; close and retry later"));
    }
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
        .map(|(index, row)| {
            let value = match request.mode {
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
            .filter(|value| {
                chrono::DateTime::from_timestamp_millis(*value).is_some()
                    && value.unsigned_abs() <= 8_640_000_000_000_000
            });
            value
                .map(|value| (row.slot, value))
                .ok_or_else(|| AppError::new(ErrorKind::InvalidInput, "timestamp out of range"))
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
        let changes = timestamps(&preview, &request)?;
        let _persist = TREE
            .persistence_lock
            .lock()
            .map_err(|_| conflict("storage unavailable"))?;
        // Another request may have consumed or released the snapshot while this
        // request was queued, including an edit that kept the same time.
        get_preview(&request.token)?;
        let mut state = TREE
            .state
            .write()
            .map_err(|_| conflict("tree unavailable"))?;
        validate_preview(&state, &preview)?;
        let changed_at = next_mutation_timestamp();
        let mut albums = state.albums_with_timestamp_overrides(&changes, changed_at);
        for album in &mut albums {
            if let Some(slot) = state.find(album.object.id.as_str())
                && let Some(timestamp) = changes.get(&slot)
            {
                album.object.timestamp_override_ms = Some(*timestamp);
            }
        }
        TREE.store
            .write(|writer| -> anyhow::Result<()> {
                for (slot, timestamp) in &changes {
                    let id = state.get(*slot).unwrap().id;
                    let durable = writer
                        .get(id.as_str())?
                        .map(crate::storage::store::RecordValue::into_value);
                    let mut data = WRITE_BEHIND
                        .logical_record_for_slot(Some(*slot), id.as_str(), durable)
                        .ok_or_else(|| anyhow::anyhow!("object disappeared: {id}"))?;
                    data.set_timestamp_override_ms(Some(*timestamp));
                    data.touch_update_at(changed_at);
                    writer.insert_at_owned(id.as_str(), data)?;
                }
                for album in &albums {
                    writer.insert(&AbstractData::Album(album.clone()))?;
                }
                Ok(())
            })
            .map_err(internal)?;
        let targets = TargetSet::from_slot_refs(changes.keys().copied(), state.arena.capacity());
        let mut album_ids = albums
            .iter()
            .map(|album| album.object.id)
            .collect::<BTreeSet<_>>();
        // Selected albums can have pending AlbumReplace operations even when
        // none of their members were selected. Retire those persisted overlays too.
        for slot in changes.keys() {
            let id = state.get(*slot).unwrap().id;
            if state.albums.contains_key(&id) {
                album_ids.insert(id);
            }
        }
        WRITE_BEHIND.cancel_published_media(&targets, &album_ids);
        state.publish_timestamp_overrides(&changes, albums, changed_at);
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
                record.timestamp != row.timestamp || preview_filename(state, record) != row.filename
            })
        })
    {
        return Err(conflict(
            "items changed since preview; prepare a new preview",
        ));
    }
    Ok(())
}

/// Stable natural ordering without a locale-dependent frontend/backend disagreement.
fn natural_compare(left: &str, right: &str) -> std::cmp::Ordering {
    let (mut a, mut b) = (left.as_bytes(), right.as_bytes());
    while !a.is_empty() && !b.is_empty() {
        if a[0].is_ascii_digit() && b[0].is_ascii_digit() {
            let al = a.iter().take_while(|byte| byte.is_ascii_digit()).count();
            let bl = b.iter().take_while(|byte| byte.is_ascii_digit()).count();
            let an = &a[..al];
            let bn = &b[..bl];
            let an = &an[an.iter().take_while(|byte| **byte == b'0').count()..];
            let bn = &bn[bn.iter().take_while(|byte| **byte == b'0').count()..];
            let order = an.len().cmp(&bn.len()).then_with(|| an.cmp(bn));
            if !order.is_eq() {
                return order;
            }
            a = &a[al..];
            b = &b[bl..];
        } else {
            let order = a[0].to_ascii_lowercase().cmp(&b[0].to_ascii_lowercase());
            if !order.is_eq() {
                return order;
            }
            a = &a[1..];
            b = &b[1..];
        }
    }
    a.len().cmp(&b.len())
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
        verify_paged_reorder().await;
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
            assert_eq!(photo.timestamp_override_ms(), Some(number));
            assert_eq!(photo.alias()[1].modified, 104 - number);
        }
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
            created: Instant::now(),
            identity_epoch: state.identity_epoch(),
            rows: vec![Row {
                slot,
                filename: "Untitled".into(),
                timestamp: 0,
                reorder_timestamp: 0,
            }],
        };
        assert!(validate_preview(&state, &preview).is_ok());
        assert!(validate_preview(&TreeState::from_records([record]), &preview).is_err());
        state.publish_timestamp_overrides(&HashMap::from([(slot, 123)]), vec![], 999);
        assert!(validate_preview(&state, &preview).is_err());
        state.remove(slot);
        assert!(validate_preview(&state, &preview).is_err());
    }
    fn fixture() -> Preview {
        Preview {
            created: Instant::now(),
            identity_epoch: 1,
            rows: vec![
                Row {
                    slot: SlotRef::new(1, 1),
                    filename: "b".into(),
                    timestamp: 5000,
                    reorder_timestamp: 1000,
                },
                Row {
                    slot: SlotRef::new(2, 1),
                    filename: "a".into(),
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
        assert!(natural_compare("IMG_2.jpg", "img_10.jpg").is_lt());
        assert!(natural_compare("a99999999999999999999", "a100000000000000000000").is_lt());
        assert!(natural_compare("photo02", "PHOTO2").is_eq());
    }
}
