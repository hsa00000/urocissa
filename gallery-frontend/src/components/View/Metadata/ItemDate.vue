<script setup lang="ts">
import { computed } from 'vue'
import type { GalleryImage, GalleryVideo } from '@type/types'
import { dater } from '@utils/dater'
import { useMetadataItemLayout } from './useMetadataItemLayout'
import { useRoute } from 'vue-router'
import { getHashIndexDataFromRoute, getIsolationIdByRoute } from '@/script/utils/getter'
import { usePrefetchStore } from '@/store/prefetchStore'
import { useModalStore } from '@/store/modalStore'
import { useMessageStore } from '@/store/messageStore'
import { useConfigStore } from '@/store/configStore'

type DatabaseWithTimestamp = (GalleryImage | GalleryVideo) & { timestamp: number }

const props = defineProps<{
  database: DatabaseWithTimestamp
}>()

const { metadataTextClass } = useMetadataItemLayout()
const route = useRoute()
const config = useConfigStore('mainId')
const canEdit = computed(() => route.meta.baseName !== 'share' && config.config?.readOnlyMode !== true)
function openEditor() {
  if (!canEdit.value) return
  const item = getHashIndexDataFromRoute(route)
  const isolationId = getIsolationIdByRoute(route)
  const timestamp = usePrefetchStore(isolationId).timestamp
  if (item?.hash !== props.database.id || timestamp === null) {
    useMessageStore('mainId').error('Reload this item before editing its timestamp.')
    return
  }
  useModalStore('mainId').timestampContext = {
    kind: 'single', isolationId, timestamp,
    selection: { mode: 'explicit', indices: [item.index] }
  }
}

const formattedDate = computed(() => dater(props.database.timestamp))
const formattedTime = computed(() => timer(props.database.timestamp))

function timer(timestamp: number): string {
  const locale = navigator.language
  return new Intl.DateTimeFormat(locale, {
    weekday: 'long',
    hour: 'numeric',
    minute: 'numeric',
    second: 'numeric',
    hour12: true,
    dayPeriod: 'narrow',
    timeZoneName: 'short'
  }).format(timestamp)
}
</script>

<template>
  <v-list-item
    :link="canEdit"
    :aria-label="canEdit ? `Edit Timestamp: ${formattedDate} ${formattedTime}` : undefined"
    @click="openEditor"
  >
    <template #prepend>
      <v-avatar>
        <v-icon>mdi-calendar</v-icon>
      </v-avatar>
    </template>
    <v-list-item-title :class="metadataTextClass">{{ formattedDate }}</v-list-item-title>
    <v-list-item-subtitle :class="metadataTextClass">{{ formattedTime }}</v-list-item-subtitle>
  </v-list-item>
</template>
