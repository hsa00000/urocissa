<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useDataStore } from '@/store/dataStore'
import ViewPageDisplayDatabase from './DisplayDatabase.vue'
import ViewPageDisplayAlbum from './DisplayAlbum.vue'
import { useConfigStore } from '@/store/configStore'
import { useModalStore } from '@/store/modalStore'
import { Manipulation } from 'swiper/modules'
import 'swiper/css'
import 'swiper/css/manipulation'
import type { Swiper as SwiperType } from 'swiper'
import type { EnrichedUnifiedData, IsolationId, GalleryAlbum } from '@type/types'
import { Swiper, SwiperSlide } from 'swiper/vue'

const props = defineProps<{
  isolationId: IsolationId
  hash: string
  index: number
  abstractData: EnrichedUnifiedData | undefined
  previousHash: string | undefined
  nextHash: string | undefined
  previousPage: Record<string, unknown> | undefined
  nextPage: Record<string, unknown> | undefined
}>()

const configStore = useConfigStore('mainId')
const dataStore = useDataStore(props.isolationId)
const route = useRoute()
const router = useRouter()

const locked = ref(false)
const modules = [Manipulation]
const swiperInstance = ref<SwiperType | null>(null)

const nextAbstractData = computed(() => dataStore.data.get(props.index + 1))
const previousAbstractData = computed(() => dataStore.data.get(props.index - 1))

const currentSlideIndex = computed(() => (props.previousHash !== undefined ? 1 : 0))

function canHandleNav(): boolean {
  const modalStore = useModalStore('mainId')
  return (
    configStore.isMobile &&
    ((route.meta.level === 2 && props.isolationId === 'mainId') ||
      (route.meta.level === 4 && props.isolationId === 'subId')) &&
    !modalStore.showEditTagsModal
  )
}

function onSwiper(swiper: SwiperType) {
  swiperInstance.value = swiper
}

function setGestureLock(active: boolean) {
  locked.value = active
  if (swiperInstance.value) swiperInstance.value.allowTouchMove = !active && canHandleNav()
}

function onSlideChange(swiper: SwiperType) {
  if (locked.value || !canHandleNav()) return

  const currentIndex = swiper.activeIndex
  const hasPrevious = props.previousHash !== undefined
  const hasNext = props.nextHash !== undefined

  if (hasPrevious) {
    if (currentIndex === 0 && props.previousPage) {
      router.replace(props.previousPage).catch((err: unknown) => {
        console.error(err)
      })
    } else if (currentIndex === 2 && hasNext && props.nextPage) {
      router.replace(props.nextPage).catch((err: unknown) => {
        console.error(err)
      })
    }
  } else {
    if (currentIndex === 1 && hasNext && props.nextPage) {
      router.replace(props.nextPage).catch((err: unknown) => {
        console.error(err)
      })
    }
  }
}

watch(
  () => props.index,
  () => {
    setGestureLock(false)
    if (swiperInstance.value && configStore.isMobile) {
      swiperInstance.value.slideTo(currentSlideIndex.value, 0)
    }
  }
)
</script>

<template>
  <v-sheet color="transparent" class="swiper-container h-100 w-100 overflow-hidden">
    <swiper
      :modules="modules"
      :slides-per-view="1"
      :space-between="10"
      :centered-slides="true"
      :initial-slide="currentSlideIndex"
      :resistance="true"
      :resistance-ratio="0.3"
      :allow-touch-move="canHandleNav() && !locked"
      @slide-change="onSlideChange"
      @swiper="onSwiper"
      class="h-100"
    >
      <swiper-slide v-if="previousHash !== undefined">
        <v-sheet color="transparent" class="w-100 h-100 d-flex align-center justify-center">
          <ViewPageDisplayDatabase
            v-if="
              previousAbstractData &&
              (previousAbstractData.type === 'image' || previousAbstractData.type === 'video') &&
              !configStore.disableImg
            "
            :index="index - 1"
            :hash="previousAbstractData.id"
            :abstract-data="previousAbstractData"
            :isolation-id="isolationId"
            :enable-watch="false"
          />
          <ViewPageDisplayAlbum
            v-if="
              previousAbstractData &&
              previousAbstractData.type === 'album' &&
              !configStore.disableImg
            "
            :index="index - 1"
            :album="previousAbstractData"
            :isolation-id="isolationId"
          />
        </v-sheet>
      </swiper-slide>

      <swiper-slide>
        <v-sheet color="transparent" class="w-100 h-100 d-flex align-center justify-center">
          <ViewPageDisplayDatabase
            v-if="
              abstractData &&
              ['image', 'video'].includes(abstractData.type) &&
              !configStore.disableImg
            "
            :index="index"
            :hash="hash"
            :abstract-data="abstractData"
            :isolation-id="isolationId"
            :enable-watch="true"
            @lock="setGestureLock"
          />
          <ViewPageDisplayAlbum
            v-if="abstractData && ['album'].includes(abstractData.type) && !configStore.disableImg"
            :index="index"
            :album="abstractData as GalleryAlbum"
            :isolation-id="isolationId"
          />
        </v-sheet>
      </swiper-slide>

      <swiper-slide v-if="nextHash !== undefined">
        <v-sheet color="transparent" class="w-100 h-100 d-flex align-center justify-center">
          <ViewPageDisplayDatabase
            v-if="
              nextAbstractData &&
              (nextAbstractData.type === 'image' || nextAbstractData.type === 'video') &&
              !configStore.disableImg
            "
            :index="index + 1"
            :hash="nextAbstractData.id"
            :abstract-data="nextAbstractData"
            :isolation-id="isolationId"
            :enable-watch="false"
          />
          <ViewPageDisplayAlbum
            v-if="nextAbstractData && nextAbstractData.type === 'album' && !configStore.disableImg"
            :index="index + 1"
            :album="nextAbstractData"
            :isolation-id="isolationId"
          />
        </v-sheet>
      </swiper-slide>
    </swiper>
  </v-sheet>
</template>

<style scoped>
.swiper-container {
  touch-action: none;
}
:deep(.swiper) {
  width: 100%;
  height: 100%;
}
:deep(.swiper-slide) {
  text-align: center;
  font-size: 18px;
  background: transparent;
  display: flex;
  justify-content: center;
  align-items: center;
}
</style>
