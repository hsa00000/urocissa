<script setup lang="ts">
import { computed } from 'vue'
import { useDisplay } from 'vuetify'
import {
  formatTimestamp,
  previewTimestamp,
  TIMESTAMP_PAGE_SIZE,
  type TimestampPage,
  type TimestampRow,
  type TimestampSettings,
  type TimestampSort
} from '@/api/editTimestamps'

const props = defineProps<{
  data: TimestampPage | null
  sort: TimestampSort
  settings: TimestampSettings
  anchorTimestamp: number | null
  offset: number
  loading: boolean
  disabled: boolean
}>()
const emit = defineEmits<{
  anchor: [index: number, row: TimestampRow]
  page: [index: number]
  sort: [sort: TimestampSort]
}>()
const { xs } = useDisplay()
const headers = computed(() => [
  { title: 'Filename', key: 'filename', sortable: true },
  { title: xs.value ? 'Original' : 'Timestamp', key: 'timestamp', sortable: true },
  { title: xs.value ? 'New' : 'New Timestamp', key: 'newTimestamp', sortable: false }
])
const page = computed(() => props.data?.page ?? 0)
const last = computed(() => Math.max(0, Math.ceil((props.data?.total ?? 0) / TIMESTAMP_PAGE_SIZE) - 1))
const rows = computed(() => (props.data?.rows ?? []).map((row, i) => {
  const index = page.value * TIMESTAMP_PAGE_SIZE + i
  const after = previewTimestamp(row, index, props.settings, props.anchorTimestamp)
  return {
    ...row,
    index,
    before: formatTimestamp(row.timestamp, props.offset).split(' '),
    after: Number.isFinite(after) ? formatTimestamp(after, props.offset).split(' ') : ['—']
  }
}))

function changeSort(items: readonly { key: string; order?: boolean | 'asc' | 'desc' }[]) {
  const item = items[0]
  if (props.disabled || (item?.key !== 'timestamp' && item?.key !== 'filename')) return
  emit('sort', { key: item.key, order: item.order === 'desc' ? 'desc' : 'asc' })
}

function rowProps({ item }: { item: TimestampRow & { index: number } }) {
  if (props.disabled || props.settings.mode !== 'shift') return {}
  const select = () => { emit('anchor', item.index, item) }
  const selected = props.settings.anchor === item.index
  return {
    class: selected ? 'bg-primary' : 'cursor-pointer',
    tabindex: 0,
    'aria-selected': selected,
    onClick: select,
    onKeydown: (event: KeyboardEvent) => {
      if (event.key === 'Enter' || event.key === ' ') {
        event.preventDefault()
        select()
      }
    }
  }
}
</script>

<template>
  <v-sheet border rounded class="overflow-hidden">
    <v-data-table-server
      :key="page"
      class="timestamp-table"
      :headers="headers"
      :items="rows"
      item-value="index"
      :items-length="data?.total ?? 0"
      :items-per-page="TIMESTAMP_PAGE_SIZE"
      :page="page + 1"
      :sort-by="[sort]"
      :row-props="rowProps"
      :header-props="{ class: 'px-1 px-sm-4 font-weight-medium' }"
      :cell-props="{ class: xs ? 'px-1 text-body-small' : 'px-4' }"
      :mobile="false"
      :loading="loading"
      :disable-sort="disabled"
      density="compact"
      fixed-header
      :height="xs ? 'min(400px, 35vh)' : 400"
      must-sort
      no-data-text="No selected items."
      @update:sort-by="changeSort"
    >
      <template #[`item.filename`]="{ item }">
        <v-sheet color="transparent" class="text-truncate" :title="item.filename">
          {{ item.filename }}
        </v-sheet>
      </template>
      <template #[`item.timestamp`]="{ item }">
        <time class="text-medium-emphasis">{{ item.before[0] }}<br />{{ item.before[1] }}</time>
      </template>
      <template #[`item.newTimestamp`]="{ item }">
        <v-sheet
          v-if="settings.mode === 'clear' && item.automaticTimestamp === null"
          color="transparent"
          class="text-medium-emphasis"
        >
          Unchanged
        </v-sheet>
        <time v-else class="font-weight-medium">{{ item.after[0] }}<br />{{ item.after[1] }}</time>
      </template>
      <template #bottom>
        <v-sheet color="transparent" class="d-flex align-center justify-end pa-2 text-label-large">
          <v-sheet color="transparent" class="mr-2" aria-live="polite">
            {{ page + 1 }} / {{ last + 1 }}
          </v-sheet>
          <v-btn
            v-for="button in [
              { icon: 'mdi-page-first', label: 'First page', to: 0 },
              { icon: 'mdi-chevron-left', label: 'Previous page', to: page - 1 },
              { icon: 'mdi-chevron-right', label: 'Next page', to: page + 1 },
              { icon: 'mdi-page-last', label: 'Last page', to: last }
            ]"
            :key="button.icon"
            :icon="button.icon"
            :aria-label="button.label"
            size="small"
            variant="text"
            :disabled="disabled || button.to < 0 || button.to > last || button.to === page"
            @click="emit('page', button.to)"
          />
        </v-sheet>
      </template>
    </v-data-table-server>
  </v-sheet>
</template>

<style scoped>
.timestamp-table :deep(table) {
  table-layout: fixed;
}
.timestamp-table time {
  display: block;
  white-space: nowrap;
  line-height: 1.3;
}
</style>
