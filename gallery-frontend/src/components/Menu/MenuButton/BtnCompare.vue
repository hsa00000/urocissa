<script setup lang="ts">
import { computed, shallowRef, watch } from 'vue'
import { useDisplay } from 'vuetify'
import { fetchDataInWorker } from '@/api/fetchData'
import { useCollectionStore } from '@/store/collectionStore'
import { useConfigStore } from '@/store/configStore'
import { useDataStore } from '@/store/dataStore'
import { usePrefetchStore } from '@/store/prefetchStore'
import { selectionBatches } from '@/type/selection'
import type { IsolationId } from '@type/types'
import CompareDialog from '@/components/Modal/CompareDialog.vue'

const props = defineProps<{ isolationId: IsolationId }>()
const collection = useCollectionStore(props.isolationId)
const config = useConfigStore('mainId')
const data = useDataStore(props.isolationId)
const prefetch = usePrefetchStore(props.isolationId)
const { xs } = useDisplay()
const open = shallowRef(false)
const indices = computed(() => {
  const total = prefetch.dataLength
  if (config.disableImg || collection.selectedCount(total) !== 2) return []
  const batch = selectionBatches(collection.descriptor(), total, 2).next()
  return batch.done === true ? [] : batch.value
})

// Inverse selection can include items outside the loaded metadata window.
watch([indices, () => prefetch.timestamp], ([selected]) => {
  for (const index of selected) {
    if (!data.data.has(index)) {
      void fetchDataInWorker('single', index, props.isolationId).catch(console.error)
    }
  }
}, { immediate: true })

const pair = computed(() => {
  const [a, b] = indices.value
  if (a === undefined || b === undefined) return undefined
  const first = data.data.get(a)
  const second = data.data.get(b)
  if (first?.type === 'image' && second?.type === 'image' && first.id !== second.id) {
    return { first, second }
  }
  return undefined
})
watch(pair, () => { open.value = false })
</script>

<template>
  <template v-if="pair">
    <v-btn
      aria-label="Compare images"
      title="Compare images"
      :icon="xs ? 'mdi-compare' : false"
      :prepend-icon="xs ? undefined : 'mdi-compare'"
      :text="xs ? undefined : 'Compare'"
      @click="open = true"
    />
    <CompareDialog
      v-if="open"
      :first="pair.first"
      :second="pair.second"
      :isolation-id="isolationId"
      @close="open = false"
    />
  </template>
</template>
