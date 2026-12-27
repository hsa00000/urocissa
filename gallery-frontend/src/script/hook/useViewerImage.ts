import { computed, shallowRef, watch } from 'vue'
import axios from 'axios'
import { getSrcOriginal, getThumbnailSrc } from '@utils/getter'
import { useShareStore } from '@/store/shareStore'
import { useTokenStore } from '@/store/tokenStore'
import type { GalleryImage, IsolationId } from '@type/types'

// Each consumer owns its own URL. The gallery worker may evict its preview
// while a comparison is open, and selected items need not be adjacent.
export function useViewerImage(
  isolationId: IsolationId,
  source: () => GalleryImage | undefined,
  allowPreview = false
) {
  const tokens = useTokenStore(isolationId)
  const share = useShareStore('mainId')
  const previewOnly = computed(() =>
    share.resolvedShare !== null ? !share.resolvedShare.share.showDownload : share.shareId !== null
  )
  const url = shallowRef<string>()
  const failed = shallowRef(false)
  const preview = shallowRef(false)
  const attempt = shallowRef(0)

  watch([source, previewOnly, attempt], async ([image, restricted], _, cleanup) => {
    url.value = undefined
    failed.value = preview.value = false
    if (!image) return
    // Both rotation and reindexing bump the preview version. Without a saved
    // angle, dimensions cannot rule out a half-turn or a rotated square.
    const requirePreview = restricted || image.cacheVersion > 0
    if (requirePreview && !allowPreview) return
    const controller = new AbortController()
    const signal = controller.signal
    let owned: string | undefined
    cleanup(() => {
      controller.abort()
      if (owned !== undefined) URL.revokeObjectURL(owned)
    })

    try {
      if (requirePreview) await tokens.refreshHashTokenIfExpired(image.id)
      else await tokens.tryRefreshAndStoreTokenToDb(image.id)
      const token = tokens.hashTokenMap.get(image.id)
      signal.throwIfAborted()
      if (token === undefined) throw new Error('Image unavailable')

      async function load(src: string) {
        const response = await axios.get<Blob>(src, {
          signal,
          timeout: 60000,
          responseType: 'blob',
          headers: { Authorization: `Bearer ${token}`, 'x-silent-route-resource-error': 'true' }
        })
        signal.throwIfAborted()
        owned = URL.createObjectURL(response.data)
        const img = new Image()
        img.src = owned
        await img.decode()
        signal.throwIfAborted()
        return img
      }

      let usePreview = requirePreview
      if (!requirePreview) {
        try {
          const img = await load(getSrcOriginal(image.id, true, image.ext, image.updateAt))
          // Gallery rotation can change the preview without changing the file.
          usePreview = img.naturalWidth * image.height !== img.naturalHeight * image.width
        } catch (error) {
          signal.throwIfAborted()
          // Only fall back for decoding problems. Surface request errors for retry.
          if (axios.isAxiosError(error)) throw error
          usePreview = true
        }
      }
      if (usePreview) {
        if (owned !== undefined) URL.revokeObjectURL(owned)
        owned = undefined
        // A single viewer already has the gallery preview in its image store.
        if (!allowPreview) return
        await load(getThumbnailSrc(image.id, image.cacheVersion))
        preview.value = true
      }
      signal.throwIfAborted()
      url.value = owned
    } catch {
      if (!signal.aborted) {
        if (owned !== undefined) URL.revokeObjectURL(owned)
        owned = undefined
        failed.value = true
      }
    }
  }, { immediate: true })

  return { url, failed, preview, retry: () => { attempt.value++ } }
}
