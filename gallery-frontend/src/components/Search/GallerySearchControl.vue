<script setup lang="ts">
import { computed, nextTick, shallowRef, useTemplateRef, watch } from 'vue'
import { useDisplay } from 'vuetify'
import { useSearchHistoryStore } from '@/store/searchHistoryStore'
import AdvancedSearchDialog from './AdvancedSearchDialog.vue'
import MobileSearchDialog from './MobileSearchDialog.vue'
import SearchHistoryList from './SearchHistoryList.vue'
import type { GallerySortOrder } from '@/type/types'
import {
  getQuickSortPresentation,
  nextQuickSortOrder,
  type GallerySearchSubmission
} from '@/script/utils/gallerySort'

const props = withDefaults(
  defineProps<{
    sortOrder: GallerySortOrder
    halfWidth?: boolean
    canSave?: boolean
    narrowActivator?: 'wide' | 'icon'
    showSaveAction?: boolean
    includeAlbumMediaType?: boolean
    desktopEndGap?: number
    desktopLayout?: 'flow' | 'center-quarter'
  }>(),
  {
    halfWidth: false,
    canSave: false,
    narrowActivator: 'wide',
    showSaveAction: true,
    includeAlbumMediaType: true,
    desktopEndGap: 10,
    desktopLayout: 'flow'
  }
)

const searchQuery = defineModel<string | null>({ required: true })

const emit = defineEmits<{
  search: [query: string]
  advancedSearch: [submission: GallerySearchSubmission]
  sort: [sortOrder: GallerySortOrder]
  save: [query: string]
}>()

const { smAndDown } = useDisplay()
const searchHistoryStore = useSearchHistoryStore()
const historyMenu = useTemplateRef<{ contentEl?: HTMLElement }>('historyMenu')
const hasHistory = computed(() => searchHistoryStore.history.length > 0)
const historyOpen = shallowRef(false)
const showMobileSearch = shallowRef(false)
const showAdvancedSearch = shallowRef(false)

const desktopIsCenteredQuarter = computed(
  () => props.desktopLayout === 'center-quarter'
)
const desktopCardWidth = computed(() => {
  if (desktopIsCenteredQuarter.value) return '25%'
  return props.halfWidth ? '50%' : '100%'
})
const desktopInputStyle = computed(() => ({
  marginInlineEnd: `${props.desktopEndGap}px`
}))
const quickSortPresentation = computed(() =>
  getQuickSortPresentation(props.sortOrder)
)
const hasActiveSearch = computed(() => (searchQuery.value?.trim() ?? '') !== '')
const narrowActivatorIcon = computed(() =>
  hasActiveSearch.value ? 'mdi-filter-check' : 'mdi-magnify'
)
const narrowActivatorColor = computed(() => (hasActiveSearch.value ? 'primary' : undefined))
const narrowActivatorAriaLabel = computed(() =>
  hasActiveSearch.value ? 'Search. Filter active.' : 'Search'
)
const saveDisabled = computed(
  () => !props.canSave || (searchQuery.value?.trim() ?? '') === ''
)

// Vuetify restores focus to the activator in the closing render cycle.
let closingHistory = false
watch(historyOpen, open => {
  if (open) return
  closingHistory = true
  void nextTick(() => { closingHistory = false })
})

function onSearchClick(event: MouseEvent): void {
  // A second click can reopen history while the field still has focus.
  if (event.target instanceof HTMLInputElement) historyOpen.value = hasHistory.value
}

function onSearchBlur(event: FocusEvent): void {
  const next = event.relatedTarget
  if (next instanceof Node && historyMenu.value?.contentEl?.contains(next) === true) return
  historyOpen.value = false
}

function commitSearch(rawQuery: string | null): string {
  const query = rawQuery?.trim() ?? ''
  searchQuery.value = query === '' ? null : query

  if (query !== '') searchHistoryStore.add(query)

  historyOpen.value = false
  showMobileSearch.value = false
  return query
}

function applySearch(rawQuery: string | null): void {
  const query = commitSearch(rawQuery)
  emit('search', query)
}

function submitCurrentSearch(): void {
  applySearch(searchQuery.value)
}

function onSearchEnter(event: KeyboardEvent): void {
  if (!event.isComposing && !event.repeat) submitCurrentSearch()
}

function clearAndSearch(): void {
  applySearch(null)
}

function selectHistoryItem(query: string): void {
  applySearch(query)
}

function removeHistoryItem(index: number): void {
  searchHistoryStore.remove(index)
  if (searchHistoryStore.history.length === 0) historyOpen.value = false
}

function clearSearchHistory(): void {
  searchHistoryStore.clear()
  historyOpen.value = false
}

function openAdvancedSearch(): void {
  historyOpen.value = false
  showAdvancedSearch.value = true
}

function openAdvancedSearchFromMobile(): void {
  showMobileSearch.value = false
  showAdvancedSearch.value = true
}

function submitAdvancedSearch(submission: GallerySearchSubmission): void {
  const query = commitSearch(submission.query)
  emit('advancedSearch', { query, sortOrder: submission.sortOrder })
}

function changeSort(sortOrder: GallerySortOrder): void {
  showMobileSearch.value = false
  emit('sort', sortOrder)
}

function toggleSort(): void {
  changeSort(nextQuickSortOrder(props.sortOrder))
}

function saveCurrentSearch(): void {
  const query = searchQuery.value?.trim() ?? ''
  if (saveDisabled.value || query === '') return

  searchQuery.value = query
  historyOpen.value = false
  showMobileSearch.value = false
  emit('save', query)
}
</script>

<template>
  <v-card
    v-if="!smAndDown"
    elevation="0"
    class="search-control-card"
    :width="desktopCardWidth"
    :position="desktopIsCenteredQuarter ? 'absolute' : undefined"
    :location="desktopIsCenteredQuarter ? 'center' : undefined"
  >
    <v-card-text class="pa-0 bg-surface">
      <v-menu
        ref="historyMenu"
        v-model="historyOpen"
        :disabled="!hasHistory"
        :close-on-content-click="false"
        :open-on-click="false"
        offset="4"
        max-height="400"
      >
        <template #activator="{ props: menuProps }">
          <v-text-field
            id="nav-search-input"
            v-model="searchQuery"
            rounded
            class="ma-0"
            bg-color="surface-light"
            label="Search"
            autocomplete="off"
            clearable
            persistent-clear
            variant="solo"
            flat
            prepend-inner-icon="mdi-magnify"
            single-line
            hide-details
            :style="desktopInputStyle"
            v-bind="menuProps"
            @click:prepend-inner="submitCurrentSearch"
            @click:clear="clearAndSearch"
            @keydown.enter="onSearchEnter"
            @focus="historyOpen = !closingHistory && hasHistory"
            @blur="onSearchBlur"
            @click:control="onSearchClick"
          >
            <template #clear="{ props: clearProps }">
              <v-btn
                v-bind="clearProps"
                icon="mdi-close-circle"
                variant="text"
                size="small"
                tabindex="0"
                aria-label="Clear search"
              />
            </template>
            <template #append-inner>
              <v-btn
                v-if="props.showSaveAction"
                icon="mdi-bookmark-plus-outline"
                variant="text"
                size="small"
                aria-label="Save search"
                :disabled="saveDisabled"
                @mousedown.stop.prevent
                @click.stop="saveCurrentSearch"
              />
              <v-btn
                icon="mdi-tune"
                variant="text"
                size="small"
                aria-label="Advanced search"
                @mousedown.stop.prevent
                @click.stop="openAdvancedSearch"
              />
              <v-btn
                :icon="quickSortPresentation.icon"
                variant="text"
                size="small"
                :aria-label="quickSortPresentation.ariaLabel"
                @mousedown.stop.prevent
                @click.stop="toggleSort"
              />
            </template>
          </v-text-field>
        </template>

        <SearchHistoryList
          v-if="hasHistory"
          :history="searchHistoryStore.history"
          @select="selectHistoryItem"
          @remove="removeHistoryItem"
          @clear="clearSearchHistory"
        />
      </v-menu>
    </v-card-text>
  </v-card>

  <v-btn
    v-else-if="props.narrowActivator === 'icon'"
    :icon="narrowActivatorIcon"
    :color="narrowActivatorColor"
    :aria-label="narrowActivatorAriaLabel"
    @click="showMobileSearch = true"
  />

  <v-btn
    v-else
    variant="flat"
    color="surface-light"
    rounded
    height="48"
    class="flex-grow-1 mx-2"
    aria-label="Search"
    @click="showMobileSearch = true"
  >
    <v-icon size="24">mdi-magnify</v-icon>
  </v-btn>

  <AdvancedSearchDialog
    v-if="showAdvancedSearch"
    v-model="showAdvancedSearch"
    :sort-order="props.sortOrder"
    :include-album-media-type="props.includeAlbumMediaType"
    @search="submitAdvancedSearch"
  />

  <MobileSearchDialog
    v-if="showMobileSearch"
    v-model="showMobileSearch"
    v-model:search-query="searchQuery"
    :history="searchHistoryStore.history"
    :sort-order="props.sortOrder"
    :can-save="props.canSave"
    :show-save-action="props.showSaveAction"
    @search="applySearch"
    @save="saveCurrentSearch"
    @select-history="selectHistoryItem"
    @remove-history="removeHistoryItem"
    @clear-history="clearSearchHistory"
    @open-advanced-search="openAdvancedSearchFromMobile"
    @sort="changeSort"
  />
</template>

<style scoped>
.search-control-card {
  flex: 1 1 auto;
  min-width: 0;
}

.search-control-card :deep(.v-field),
.search-control-card :deep(.v-field input) {
  cursor: text;
}

.search-control-card :deep(.v-btn) {
  cursor: pointer;
}
</style>
