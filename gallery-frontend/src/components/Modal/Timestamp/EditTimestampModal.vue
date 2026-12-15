<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, shallowRef } from 'vue'
import { useDisplay } from 'vuetify'
import axios from 'axios'
import {
  editTimestamps,
  fetchTimestampPage,
  formatTimestamp,
  inTimestampRange,
  shiftInRange,
  previewTimestamps,
  releaseTimestampPreview,
  type TimestampMode,
  type TimestampPage,
  type TimestampRow,
  type TimestampSettings,
  type TimestampSort
} from '@/api/editTimestamps'
import { useAlbumStore } from '@/store/albumStore'
import { useCollectionReloadStore } from '@/store/collectionReloadStore'
import { useCollectionStore } from '@/store/collectionStore'
import { useMessageStore } from '@/store/messageStore'
import { useModalStore } from '@/store/modalStore'
import { useRouteResourceStore } from '@/store/routeResourceStore'
import { tryWithMessageStore } from '@/script/utils/try_catch'
import { localFields, offsetLabel, timestampFromFields } from './dateFields'
import TimestampPreviewTable from './TimestampPreviewTable.vue'
import TimestampSettingsPanel from './TimestampSettingsPanel.vue'

const modal = useModalStore('mainId')
const context = modal.timestampContext
const single = context?.kind === 'single'
const { smAndDown } = useDisplay()
const mode = shallowRef<TimestampMode>(single ? 'uniform' : 'reorder')
const sort = shallowRef<TimestampSort>({ key: 'timestamp', order: 'asc' })
const offset = shallowRef(-new Date().getTimezoneOffset())
const local = shallowRef(localFields(Date.now(), offset.value))
const interval = shallowRef('1')
const unit = shallowRef(1000)
const anchor = shallowRef<{ index: number; row: TimestampRow } | null>(null)
const data = shallowRef<TimestampPage | null>(null)
const loading = shallowRef(false)
const saving = shallowRef(false)
const error = shallowRef('')
const clearing = shallowRef(false)
const manualCount = computed(() => data.value?.manualCount ?? 0)
const firstRow = computed(() => data.value?.rows[0])
const busy = computed(() => loading.value || saving.value)
let disposed = false
let originalTimestamp: number | undefined

const settings = computed<TimestampSettings>(() => clearing.value ? {
  mode: 'clear', baseTimestamp: 0, intervalMs: 0, anchor: null
} : {
  mode: mode.value,
  baseTimestamp: mode.value === 'reorder' ? 0 : timestampFromFields(local.value, offset.value),
  intervalMs: mode.value === 'incremental' ? Number(interval.value) * unit.value : 0,
  anchor: mode.value === 'shift' ? anchor.value?.index ?? null : null
})
const invalidDate = computed(() => {
  const base = settings.value.baseTimestamp
  if (!inTimestampRange(base)) return true
  return mode.value === 'shift' && data.value !== null && anchor.value !== null &&
    !shiftInRange(data.value, base - anchor.value.row.timestamp)
})
const invalidInterval = computed(() => {
  if (mode.value !== 'incremental') return false
  const { intervalMs, baseTimestamp } = settings.value
  const last = baseTimestamp + Math.max(0, (data.value?.total ?? 0) - 1) * intervalMs
  return !Number.isSafeInteger(intervalMs) || intervalMs <= 0 || !inTimestampRange(last)
})
const valid = computed(() => {
  if (busy.value || error.value !== '' || (data.value?.total ?? 0) === 0) return false
  if (clearing.value) return manualCount.value > 0
  return !invalidDate.value && !invalidInterval.value && (mode.value !== 'shift' || anchor.value !== null)
})

async function release(token: string) {
  try {
    await releaseTimestampPreview(token)
  } catch {
    // Abandoned previews also expire on the server.
  }
}

async function prepare(order?: TimestampSort) {
  if (context === null || busy.value) return
  loading.value = true
  error.value = ''
  if (order) sort.value = order
  const old = data.value
  const previous = order && mode.value === 'shift' ? anchor.value : null
  data.value = null
  anchor.value = null
  try {
    if (old !== null && previous === null) await release(old.token)
    const result = await previewTimestamps(context, sort.value,
      previous && old ? { token: old.token, index: previous.index } : null
    )
    if (disposed) {
      await release(result.token)
      return
    }
    data.value = result
    if (result.manualCount === 0) clearing.value = false
    if (previous && typeof result.anchorIndex === 'number') {
      anchor.value = { index: result.anchorIndex, row: previous.row }
    }
    const first = result.rows[0]
    if (first) {
      if (originalTimestamp === undefined) {
        local.value = localFields(first.timestamp, offset.value)
      } else if (single && first.timestamp !== originalTimestamp) {
        useMessageStore('mainId').info(
          `Current timestamp changed to ${formatTimestamp(first.timestamp, offset.value)}. Your input was kept.`
        )
      }
      originalTimestamp = first.timestamp
    }
    if (single && result.total !== 1) error.value = 'This item is no longer available.'
  } catch {
    error.value = 'Could not load the selected items. Refresh the gallery and try again.'
  } finally {
    if (previous && old) void release(old.token)
    loading.value = false
  }
}

async function page(index: number) {
  if (data.value === null || busy.value) return
  loading.value = true
  try {
    data.value = await fetchTimestampPage(data.value.token, index)
    error.value = ''
  } catch {
    error.value = 'Preview expired or unavailable. Reload the preview.'
  } finally {
    loading.value = false
  }
}

function chooseAnchor(index: number, row: TimestampRow) {
  anchor.value = { index, row }
  local.value = localFields(row.timestamp, offset.value)
}

function refreshGallery() {
  if (context?.kind === 'batch') useCollectionStore(context.isolationId).leaveEdit()
  for (const id of ['mainId', 'subId', 'tempId', 'shareId'] as const) useAlbumStore(id).clearAll()
  for (const id of ['detailId', 'subDetailId'] as const) {
    const resource = useRouteResourceStore(id)
    const resourceId = resource.requestedId
    if (resourceId !== null) void tryWithMessageStore('mainId', () => resource.load(resourceId, true))
  }
  // The collection reload hooks invalidate snapshots and locate the current route ID.
  const reload = useCollectionReloadStore('mainId')
  reload.requestMainCollectionReload()
  reload.requestSubCollectionReload()
}

async function save() {
  if (!valid.value || data.value === null) return
  saving.value = true
  try {
    await editTimestamps(data.value.token, settings.value)
    data.value = null // The server consumed the preview on commit.
  } catch (cause) {
    error.value = axios.isAxiosError(cause) && (!cause.response || cause.response.status >= 500)
      ? 'Save could not be confirmed. Refresh the gallery and check the timestamps before retrying.'
      : 'Could not save the changes. Reload the preview before retrying.'
    return
  } finally {
    saving.value = false
  }
  refreshGallery()
  useMessageStore('mainId').success(clearing.value
    ? (single ? 'Manual timestamp removed.' : 'Manual timestamps removed.')
    : (single ? 'Timestamp updated.' : 'Timestamps updated.'))
  modal.timestampContext = null
}

onMounted(() => prepare())
onBeforeUnmount(() => {
  disposed = true
  if (data.value !== null) void release(data.value.token)
})
</script>

<template>
  <v-dialog
    id="edit-timestamp-overlay"
    :model-value="modal.timestampContext !== null"
    :data-testid="single ? 'edit-timestamp-modal' : 'batch-edit-timestamp-modal'"
    :max-width="single ? 400 : 1200"
    :width="single ? undefined : '95vw'"
    :height="!single && smAndDown ? '90vh' : undefined"
    aria-label="Edit Timestamp"
    persistent
    scrollable
  >
    <v-card variant="elevated" class="timestamp-card">
      <template #title>Edit Timestamp</template>
      <template #text>
        <v-progress-linear v-if="single && loading" indeterminate color="primary" class="mb-3" />
        <v-alert v-if="error" type="error" density="compact" variant="tonal" class="mb-3">
          {{ error }}
        </v-alert>
        <v-row no-gutters>
          <v-col v-if="!single" cols="12" md="7" class="pr-md-3 min-w-0">
            <TimestampPreviewTable
              :data="data"
              :sort="sort"
              :settings="settings"
              :anchor-timestamp="anchor?.row.timestamp ?? null"
              :offset="offset"
              :loading="loading"
              :disabled="busy"
              @sort="prepare"
              @anchor="chooseAnchor"
              @page="page"
            />
          </v-col>
          <v-col cols="12" :md="single ? 12 : 5" :class="{ 'pl-md-3 pt-4 pt-md-0': !single }">
            <v-checkbox
              v-if="manualCount > 0"
              v-model="clearing"
              :disabled="busy"
              :label="single ? 'Remove manual timestamp' : 'Remove manual timestamps'"
              color="error"
              density="compact"
              hide-details
              class="mb-2"
            />
            <v-alert v-if="clearing && data" type="error" variant="tonal" density="compact">
              <template v-if="single && firstRow && firstRow.automaticTimestamp !== null">
                This will restore the automatic time ({{ offsetLabel(offset) }}).
                <v-sheet color="transparent" class="mt-2 text-body-small">
                  Current: {{ formatTimestamp(firstRow.timestamp, offset) }}
                </v-sheet>
                <v-sheet color="transparent" class="text-body-small font-weight-medium">
                  Restored: {{ formatTimestamp(firstRow.automaticTimestamp, offset) }}
                </v-sheet>
              </template>
              <template v-else>
                This will restore automatic times for {{ manualCount }} of {{ data.total }} selected items.
                <template v-if="manualCount < data.total">Other items will stay unchanged.</template>
              </template>
            </v-alert>
            <TimestampSettingsPanel
              v-else-if="!clearing"
              v-model:local="local"
              v-model:offset="offset"
              v-model:mode="mode"
              v-model:interval="interval"
              v-model:unit="unit"
              :single="single"
              :disabled="busy"
              :invalid-date="invalidDate"
              :invalid-interval="invalidInterval"
              :anchor="anchor?.row ?? null"
            />
          </v-col>
        </v-row>
      </template>
      <v-divider />
      <template #actions>
        <v-btn v-if="error" variant="text" :disabled="busy" @click="prepare()">Reload preview</v-btn>
        <v-spacer />
        <v-btn variant="text" class="text-label-large" :disabled="saving" @click="modal.timestampContext = null">Cancel</v-btn>
        <v-btn
          variant="text"
          class="text-label-large"
          :color="clearing ? 'error' : undefined"
          :disabled="!valid"
          :loading="saving"
          @click="save"
        >
          {{ clearing ? 'Remove' : 'OK' }}
        </v-btn>
      </template>
    </v-card>
  </v-dialog>
</template>

<style scoped>
/* Match Litecissa's system typography only inside this editor. */
.timestamp-card {
  --v-font-body: 'Segoe UI', system-ui, sans-serif;
  --v-font-display: var(--v-font-body);
  font-family: var(--v-font-body);
}
</style>
