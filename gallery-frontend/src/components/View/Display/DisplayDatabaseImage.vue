<script setup lang="ts">
import { computed, shallowRef } from 'vue'
import { useImgStore } from '@/store/imgStore'
import { useViewerImage } from '@/script/hook/useViewerImage'
import type { GalleryImage, IsolationId } from '@type/types'
import ImageViewport from './ImageViewport.vue'

const props = defineProps<{
  isolationId: IsolationId
  index: number
  abstractData: GalleryImage
}>()
const emit = defineEmits<{ lock: [active: boolean] }>()
const imgStore = useImgStore(props.isolationId)
const zoomed = shallowRef(false)
const { url, failed, retry } = useViewerImage(
  props.isolationId, () => zoomed.value ? props.abstractData : undefined
)
const src = computed(() => url.value ?? imgStore.imgOriginal.get(props.index))
</script>

<template>
  <v-sheet color="transparent" class="w-100 h-100 position-relative">
    <ImageViewport
      v-if="src"
      :first="{ image: abstractData, src }"
      @zoom="zoomed = $event"
      @lock="emit('lock', $event)"
    />
    <v-btn
      v-if="failed"
      class="position-absolute bottom-0 left-0 ma-2"
      variant="tonal"
      size="small"
      prepend-icon="mdi-refresh"
      @click.stop="retry"
    >
      Preview · Retry original
    </v-btn>
  </v-sheet>
</template>
