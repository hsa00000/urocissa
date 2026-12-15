<script setup lang="ts">
import { computed, shallowRef } from 'vue'
import { useEventListener } from '@vueuse/core'
import { useViewerImage } from '@/script/hook/useViewerImage'
import { handlePriorityEscape } from '@utils/priorityEscape'
import type { GalleryImage, IsolationId } from '@type/types'
import ImageViewport from '@/components/View/Display/ImageViewport.vue'

const props = defineProps<{ first: GalleryImage, second: GalleryImage, isolationId: IsolationId }>()
const emit = defineEmits<{ close: [] }>()
const a = useViewerImage(props.isolationId, () => props.first, true)
const b = useViewerImage(props.isolationId, () => props.second, true)
const ready = computed(() => a.url.value !== undefined && b.url.value !== undefined)
const failed = computed(() => a.failed.value || b.failed.value)
const swapped = shallowRef(false)
const stretch = shallowRef(false)
const revision = shallowRef(0)

function reset() {
  revision.value++
  swapped.value = stretch.value = false
}

function retry() {
  if (a.failed.value) a.retry()
  if (b.failed.value) b.retry()
}

// Consume Escape before PageTemplate clears the selection underneath.
useEventListener(window, 'keydown', event => {
  handlePriorityEscape(event, () => { emit('close') })
}, { capture: true })
</script>

<template>
  <v-dialog
    :model-value="true"
    fullscreen
    aria-label="Compare images"
    @update:model-value="!$event && emit('close')"
  >
    <v-card class="d-flex flex-column" rounded="0">
      <!-- Match HomeBarTemplate's 64px toolbar and two 2px edge rows. -->
      <v-toolbar height="68" class="bg-surface flex-shrink-0">
        <v-btn icon="mdi-close" aria-label="Close comparison" @click="emit('close')" />
        <v-card variant="flat" class="w-100" title="Compare" />
        <v-spacer />
        <v-btn
          :disabled="!ready"
          :aria-pressed="stretch"
          :prepend-icon="stretch ? 'mdi-arrow-expand-horizontal' : 'mdi-fit-to-screen-outline'"
          :text="stretch ? 'Stretch' : 'Fit'"
          aria-label="Stretch images to the same size"
          @click="stretch = !stretch"
        />
        <v-btn
          icon="mdi-swap-horizontal"
          aria-label="Swap images"
          title="Swap images"
          :disabled="!ready"
          @click="swapped = !swapped"
        />
        <v-btn
          icon="mdi-restore"
          aria-label="Reset comparison"
          title="Reset comparison"
          :disabled="!ready"
          @click="reset"
        />
        <v-progress-linear
          v-if="!ready && !failed"
          absolute
          location="bottom"
          indeterminate
          color="primary"
          height="2"
        />
      </v-toolbar>
      <v-alert
        v-if="a.preview.value || b.preview.value"
        type="info"
        variant="tonal"
        density="compact"
        class="flex-grow-0"
      >
        Comparing gallery previews where originals are unavailable.
      </v-alert>
      <v-sheet class="d-flex align-center justify-center flex-grow-1 min-h-0 overflow-hidden" color="background">
        <v-alert v-if="failed" type="error" variant="tonal" max-width="520" class="ma-4">
          Could not load both images.
          <v-btn variant="text" @click="retry">Retry</v-btn>
        </v-alert>
        <ImageViewport
          v-else-if="a.url.value && b.url.value"
          :key="revision"
          :first="{ image: first, src: a.url.value }"
          :second="{ image: second, src: b.url.value }"
          :stretch="stretch"
          :swapped="swapped"
        />
      </v-sheet>
    </v-card>
  </v-dialog>
</template>
