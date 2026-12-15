<script setup lang="ts">
import { computed, shallowRef, useTemplateRef, watch } from 'vue'
import { useElementSize, useEventListener } from '@vueuse/core'
import { useImageViewport } from '@/script/hook/useImageViewport'
import { fitImage } from '@utils/imageViewport'
import { handlePriorityEscape } from '@utils/priorityEscape'
import { useEditStore } from '@/store/editStore'
import type { GalleryImage } from '@type/types'

interface Layer {
  image: GalleryImage
  src: string
}

const props = defineProps<{
  first: Layer
  second?: Layer
  stretch?: boolean
  swapped?: boolean
}>()
const emit = defineEmits<{ zoom: [active: boolean], lock: [active: boolean] }>()
const edit = useEditStore('mainId')
const surface = useTemplateRef('surface')
const { width, height } = useElementSize(surface)
const frame = computed(() => ({ width: width.value, height: height.value }))
const split = shallowRef(50)

function layout(image: GalleryImage) {
  const turns = edit.rotationCounts.get(image.id) ?? 0
  const vertical = Math.abs(turns % 2) === 1
  const size = vertical ? { width: image.height, height: image.width } : image
  return { ...fitImage(size, frame.value, !!props.second), turns, vertical }
}

const sizes = computed(() => {
  const first = layout(props.first.image)
  const second = props.second ? layout(props.second.image) : undefined
  return second ? [first, second] : [first]
})
const content = computed(() => props.stretch ? sizes.value[0] ?? frame.value : {
  width: Math.max(...sizes.value.map(size => size.width)),
  height: Math.max(...sizes.value.map(size => size.height))
})
const { view, zoomed, locked, reset, down, move, end, wheel, doubleClick } =
  useImageViewport(() => frame.value, () => content.value)
watch(locked, value => { emit('lock', value) }, { flush: 'sync' })
watch(zoomed, value => { emit('zoom', value) })

useEventListener(window, 'keydown', event => {
  if (!zoomed.value || props.second || event.key !== 'Escape') return
  const root = surface.value?.$el as HTMLElement | undefined
  const top = document.querySelectorAll('.v-overlay--active')
  if (root && (top.length === 0 || top[top.length - 1]?.contains(root) === true)) {
    handlePriorityEscape(event, reset)
  }
}, { capture: true })

const layers = computed(() => {
  const { x, y, scale } = view.value
  return sizes.value.map((size, index) => {
    const layer = index === 0 ? props.first : props.second
    const target = props.stretch ? content.value : size
    const left = (index === 0) !== props.swapped
    return {
      src: layer?.src,
      alt: layer?.image.alias[0]?.file ?? (left ? 'First image' : 'Second image'),
      clip: !props.second ? undefined : left
        ? `inset(0 ${100 - split.value}% 0 0)`
        : `inset(0 0 0 ${split.value}%)`,
      style: {
        width: `${size.vertical ? target.height : target.width}px`,
        height: `${size.vertical ? target.width : target.height}px`,
        transform: `translate(${x}px, ${y}px) scale(${scale}) rotate(${-90 * size.turns}deg)`
      }
    }
  })
})
</script>

<template>
  <v-sheet
    ref="surface"
    color="transparent"
    class="image-viewport position-relative overflow-hidden w-100 h-100"
    :class="{ 'cursor-grab': zoomed, 'swiper-no-swiping': locked }"
    @wheel.stop.prevent="wheel"
    @dblclick.stop.prevent="doubleClick"
    @pointerdown="down"
    @pointermove="move"
    @pointerup="end"
    @pointercancel="end"
    @lostpointercapture="end"
  >
    <v-sheet
      v-for="layer in layers"
      :key="layer.src"
      color="transparent"
      class="position-absolute w-100 h-100 d-flex align-center justify-center"
      :style="{ clipPath: layer.clip }"
    >
      <img :src="layer.src" :alt="layer.alt" :style="layer.style" draggable="false" class="flex-shrink-0" />
    </v-sheet>
    <v-slider
      v-if="second"
      v-model="split"
      class="comparison-slider position-absolute w-100"
      aria-label="Image comparison divider"
      hide-details
      :step="1"
      :thumb-size="32"
      thumb-color="surface"
      track-color="transparent"
      track-fill-color="transparent"
      @pointerdown.stop
      @dblclick.stop
      @keydown.stop
    />
  </v-sheet>
</template>

<style scoped>
.image-viewport {
  touch-action: none;
  user-select: none;
  container-type: size;
}
/* Keep the divider fixed in viewport space. Only its handle and vertical
   hit area should intercept gestures intended for the images. */
.comparison-slider {
  top: 50%;
  transform: translateY(-50%);
  pointer-events: none;
}
.comparison-slider :deep(.v-input__control) {
  margin-inline: 0;
}
.comparison-slider :deep(.v-slider-thumb) {
  transition: none;
  pointer-events: auto;
  cursor: ew-resize;
}
.comparison-slider :deep(.v-slider-thumb::before) {
  content: '';
  position: absolute;
  inset: 50% auto auto 50%;
  transform: translate(-50%, -50%);
  height: 100cqh;
  width: 32px;
  background: linear-gradient(to right, transparent 14px, rgb(var(--v-theme-on-surface)) 14px 15px,
    rgb(var(--v-theme-surface)) 15px 17px, rgb(var(--v-theme-on-surface)) 17px 18px, transparent 18px);
}
.comparison-slider :deep(.v-slider-thumb__surface::after) {
  content: '↔';
  color: rgb(var(--v-theme-on-surface));
  display: grid;
  place-items: center;
  font-size: 22px;
  cursor: ew-resize;
}
</style>
