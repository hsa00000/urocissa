<script setup lang="ts">
import { useRoute } from 'vue-router'
import { useCollectionStore } from '@/store/collectionStore'
import { useDataStore } from '@/store/dataStore'
import { getIsolationIdByRoute } from '@utils/getter'
import axios from 'axios'
import { refreshAlbumMetadata } from '@utils/refreshAlbumMetadata'
import { usePrefetchStore } from '@/store/prefetchStore'

const props = defineProps<{ coverHash?: string }>()
const route = useRoute()

async function setAsCover() {
  const albumId = route.params.hash
  if (typeof albumId !== 'string') return

  // Only the level 3 batch action owns the selection. A direct level 4
  // link may have no collection entry for the displayed media.
  const isolationId = getIsolationIdByRoute(route)
  const selection = props.coverHash === undefined ? useCollectionStore(isolationId) : undefined
  let coverHash = props.coverHash
  if (selection) {
    const index = selection.singleSelectedIndex(usePrefetchStore(isolationId).dataLength)
    if (index === undefined) return

    const data = useDataStore(isolationId).data.get(index)
    if (data?.type !== 'image' && data?.type !== 'video') return
    coverHash = data.id
  }

  await axios.put('/put/set_album_cover', { albumId, coverHash })
  await refreshAlbumMetadata(albumId)
  if (selection) selection.editModeOn = false
}
</script>

<template>
  <v-list-item prepend-icon="mdi-archive-arrow-down" @click="setAsCover()">
    <v-list-item-title class="wrap">Set as Cover</v-list-item-title>
  </v-list-item>
</template>
