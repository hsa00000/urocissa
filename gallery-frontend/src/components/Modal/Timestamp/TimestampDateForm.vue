<script setup lang="ts">
import { fields, localFields, timezoneOptions, type LocalFields } from './dateFields'

defineProps<{ disabled: boolean; invalid: boolean }>()
const local = defineModel<LocalFields>('local', { required: true })
const offset = defineModel<number>('offset', { required: true })
const zones = timezoneOptions()

function fillNow() {
  const now = new Date()
  offset.value = -now.getTimezoneOffset()
  local.value = localFields(now.getTime(), offset.value)
}
</script>

<template>
  <v-sheet color="transparent" class="d-flex flex-wrap align-center ga-2 mb-3">
    <v-sheet color="transparent" class="text-title-medium">Set Timestamp</v-sheet>
    <v-btn size="small" variant="tonal" rounded class="text-label-medium" :disabled="disabled" @click="fillNow">
      Fill Current Time
    </v-btn>
  </v-sheet>
  <v-row density="comfortable">
    <v-col v-for="(field, i) in fields" :key="field.key" :cols="i < 3 ? 4 : 6" :sm="i < 3 ? 4 : 3">
      <v-text-field
        :model-value="local[field.key]"
        :label="field.label"
        :maxlength="field.digits"
        inputmode="numeric"
        persistent-placeholder
        variant="outlined"
        density="compact"
        :disabled="disabled"
        hide-details
        @update:model-value="local = { ...local, [field.key]: $event ?? '' }"
      />
    </v-col>
  </v-row>
  <v-autocomplete
    :model-value="offset"
    :items="zones"
    :filter-keys="['title', 'raw.search']"
    label="Timezone"
    variant="outlined"
    density="compact"
    hide-details
    class="mt-3"
    :disabled="disabled"
    @update:model-value="value => { if (typeof value === 'number') offset = value }"
  >
    <template #selection="{ item }">{{ item.offsetLabel }}</template>
  </v-autocomplete>
  <v-alert v-if="invalid" type="error" variant="tonal" density="compact" class="mt-3">
    Check the date and time. All results must be within UTC years 1–9999.
  </v-alert>
</template>
