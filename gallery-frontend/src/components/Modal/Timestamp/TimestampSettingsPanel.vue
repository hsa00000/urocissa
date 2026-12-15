<script setup lang="ts">
import { formatTimestamp, type TimestampMode, type TimestampRow } from '@/api/editTimestamps'
import TimestampDateForm from './TimestampDateForm.vue'
import type { LocalFields } from './dateFields'

defineProps<{
  single: boolean
  disabled: boolean
  invalidDate: boolean
  invalidInterval: boolean
  anchor: TimestampRow | null
}>()
const local = defineModel<LocalFields>('local', { required: true })
const offset = defineModel<number>('offset', { required: true })
const mode = defineModel<TimestampMode>('mode', { required: true })
const interval = defineModel<string>('interval', { required: true })
const unit = defineModel<number>('unit', { required: true })
const modes = [
  { value: 'reorder', label: 'Reorder', hint: 'Sort files by name or time; timestamps stay in fixed slots' },
  { value: 'uniform', label: 'Uniform', hint: 'All items get the same timestamp' },
  { value: 'incremental', label: 'Incremental', hint: 'Each item gets base + i × interval' },
  { value: 'shift', label: 'Shift', hint: 'Pick an anchor, set its new time; all others shift by the same delta' }
]
const units = [
  { title: 'Millisecond (ms)', value: 1 },
  { title: 'Second (s)', value: 1000 },
  { title: 'Minute (min)', value: 60_000 },
  { title: 'Hour (h)', value: 3_600_000 }
]
</script>

<template>
  <v-btn-toggle
    v-if="!single"
    v-model="mode"
    mandatory
    density="compact"
    color="primary"
    class="mb-3"
    aria-label="Timestamp mode"
    :disabled="disabled"
  >
    <v-btn
      v-for="option in modes"
      :key="option.value"
      :value="option.value"
      :aria-pressed="mode === option.value"
      class="px-2 px-sm-3 text-label-medium"
      size="small"
    >
      {{ option.label }}
      <v-tooltip activator="parent" location="bottom" :text="option.hint" />
    </v-btn>
  </v-btn-toggle>
  <v-alert v-if="mode === 'reorder'" type="info" density="compact" variant="tonal">
    Sort the table by filename or timestamp. Each file will receive the timestamp of its new position.
  </v-alert>
  <template v-else>
    <TimestampDateForm
      v-model:local="local"
      v-model:offset="offset"
      :disabled="disabled"
      :invalid="invalidDate"
    />
    <v-divider v-if="!single" class="my-4" />
    <v-row v-if="mode === 'incremental'" density="comfortable" class="mt-2 align-center">
      <v-col cols="5">
        <v-text-field
          v-model="interval"
          label="Interval"
          type="number"
          min="1"
          variant="outlined"
          density="compact"
          :disabled="disabled"
          :error="invalidInterval"
          hide-details
        />
      </v-col>
      <v-col cols="7" sm="5">
        <v-select
          v-model="unit"
          :items="units"
          label="Unit"
          variant="outlined"
          density="compact"
          :disabled="disabled"
          hide-details
        />
      </v-col>
      <v-col v-if="invalidInterval" cols="12">
        <v-alert type="error" density="compact" variant="tonal">
          Enter a positive interval that keeps all dates in range.
        </v-alert>
      </v-col>
    </v-row>
    <template v-if="mode === 'shift'">
      <v-alert v-if="!anchor" type="info" density="compact" variant="tonal">
        Click a row in the table to select an anchor item.
      </v-alert>
      <v-alert v-else type="success" density="compact" variant="tonal">
        <v-sheet color="transparent" class="text-body-medium text-break">
          Anchor: <strong>{{ anchor.filename }}</strong>
        </v-sheet>
        <v-sheet color="transparent" class="text-body-small">
          Original: {{ formatTimestamp(anchor.timestamp, offset) }}
        </v-sheet>
      </v-alert>
    </template>
  </template>
</template>
