import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createPinia, setActivePinia } from 'pinia'
import { effectScope, nextTick, shallowRef } from 'vue'
import axios from 'axios'
import { useTokenStore } from '@/store/tokenStore'
import { useShareStore } from '@/store/shareStore'
import type { GalleryImage, ResolvedShare } from '@type/types'
import { useViewerImage } from './useViewerImage'

const photo = { id: 'abcd', width: 600, height: 400, ext: 'jpg', updateAt: 2, cacheVersion: 4 } as GalleryImage
const scope = () => {
  const owner = effectScope()
  const source = shallowRef<GalleryImage | undefined>(photo)
  const state = owner.run(() => useViewerImage('mainId', () => source.value, true))
  if (!state) throw new Error('Inactive scope')
  return { ...state, owner, source }
}

describe('viewer image lifecycle', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
    const tokens = useTokenStore('mainId')
    tokens.hashTokenMap.set(photo.id, 'test-token')
    vi.spyOn(tokens, 'tryRefreshAndStoreTokenToDb').mockResolvedValue()
    vi.stubGlobal('Image', class {
      naturalWidth = 600
      naturalHeight = 400
      decode = vi.fn().mockResolvedValue(undefined)
    })
  })

  afterEach(() => {
    vi.restoreAllMocks()
    vi.unstubAllGlobals()
  })

  it('uses the share URL and releases only its own URL on close', async () => {
    const share = useShareStore('mainId')
    share.albumId = 'album'
    share.shareId = 'link'
    share.resolvedShare = { share: { showDownload: true } } as ResolvedShare
    const get = vi.spyOn(axios, 'get').mockResolvedValue({ data: new Blob() })
    const revoke = vi.spyOn(URL, 'revokeObjectURL')
    const state = scope()
    await vi.waitFor(() => { expect(state.url.value).toBeDefined() })
    expect(get.mock.calls[0]?.[0]).toBe('/object/imported/ab/abcd.jpg?updated_at=2&albumId=album&shareId=link')
    expect(get.mock.calls[0]?.[1]?.headers?.Authorization).toBe('Bearer test-token')
    state.owner.stop()
    expect(revoke).toHaveBeenCalledExactlyOnceWith(state.url.value)
  })

  it('requests previews only when a share disables downloads', async () => {
    const share = useShareStore('mainId')
    share.resolvedShare = { share: { showDownload: false } } as ResolvedShare
    const tokens = useTokenStore('mainId')
    const originalToken = vi.spyOn(tokens, 'tryRefreshAndStoreTokenToDb')
    vi.spyOn(tokens, 'refreshHashTokenIfExpired').mockResolvedValue()
    const get = vi.spyOn(axios, 'get').mockResolvedValue({ data: new Blob() })
    const state = scope()
    await vi.waitFor(() => { expect(state.preview.value).toBe(true) })
    expect(get).toHaveBeenCalledOnce()
    expect(get.mock.calls[0]?.[0]).toBe('/object/compressed/ab/abcd-v4.jpg')
    expect(originalToken).not.toHaveBeenCalled()
    state.owner.stop()
  })

  it('cancels an outstanding fetch when zoom is reset', async () => {
    const get = vi.spyOn(axios, 'get').mockImplementation((_url, config) =>
      new Promise((_resolve, reject) => {
        config?.signal?.addEventListener?.('abort', () => { reject(new Error('Aborted')) })
      })
    )
    const state = scope()
    await vi.waitFor(() => { expect(get).toHaveBeenCalledOnce() })
    state.source.value = undefined
    await nextTick()
    expect(get.mock.calls[0]?.[1]?.signal?.aborted).toBe(true)
    expect(state.url.value).toBeUndefined()
    state.owner.stop()
  })

  it('retries a failed request without downgrading authorization errors to previews', async () => {
    const get = vi.spyOn(axios, 'get')
      .mockRejectedValueOnce(new axios.AxiosError('Forbidden'))
      .mockResolvedValue({ data: new Blob() })
    const state = scope()
    await vi.waitFor(() => { expect(state.failed.value).toBe(true) })
    expect(get).toHaveBeenCalledOnce()
    state.retry()
    await vi.waitFor(() => { expect(state.url.value).toBeDefined() })
    expect(state.failed.value).toBe(false)
    state.owner.stop()
  })

  it('uses the versioned gallery preview if the original orientation differs', async () => {
    const get = vi.spyOn(axios, 'get').mockResolvedValue({ data: new Blob() })
    const state = scope()
    state.source.value = { ...photo, width: 400, height: 600 }
    await vi.waitFor(() => { expect(state.preview.value).toBe(true) })
    expect(get.mock.calls.at(-1)?.[0]).toBe('/object/compressed/ab/abcd-v4.jpg')
    state.owner.stop()
  })
})
