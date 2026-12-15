<script setup lang="ts">
import { useRoute } from 'vue-router'
import { useConfigStore } from '@/store/configStore'
import { useModalStore } from '@/store/modalStore'
import { usePrefetchStore } from '@/store/prefetchStore'
import { useMessageStore } from '@/store/messageStore'
import { getIsolationIdByRoute } from '@/script/utils/getter'
import { normalizeSelection } from '@/type/selection'
import type { SelectionInput } from '@/type/selection'
const props = defineProps<{ indexList: SelectionInput }>()
const route = useRoute()
const config = useConfigStore('mainId')
function open() {
  const isolationId = getIsolationIdByRoute(route)
  const prefetch = usePrefetchStore(isolationId)
  if (prefetch.timestamp === null) {
    useMessageStore('mainId').error('Refresh the gallery before editing timestamps.')
    return
  }
  const selection = normalizeSelection(props.indexList)
  useModalStore('mainId').timestampContext = {
    kind: 'batch', isolationId, selection, timestamp: prefetch.timestamp
  }
}
</script>
<template>
  <v-list-item
    v-if="route.meta.baseName !== 'share' && config.config?.readOnlyMode !== true"
    prepend-icon="mdi-clock-edit-outline"
    data-testid="menu-batch-edit-timestamp"
    title="Edit Timestamp"
    @click="open"
  />
</template>
