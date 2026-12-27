import { createPinia, setActivePinia } from 'pinia'
import { expect, it, vi } from 'vitest'
import { useDataStore } from '@/store/dataStore'
import type { SlicedData } from '@type/types'
import { handleDataWorkerReturn, removeHandleDataWorkerReturn } from './fromDataWorker'
import { fromDataWorker } from './workerApi'

vi.mock('@/route/routes', () => ({ default: {} }))

it('keeps batch 5 fetchable after loading image 5 for comparison', () => {
  setActivePinia(createPinia())
  const worker = new EventTarget() as Worker
  const store = useDataStore('mainId')
  handleDataWorkerReturn(worker, 'mainId')
  const item = (index: number): SlicedData => ({
    index,
    data: { type: 'image', id: String(index) } as SlicedData['data'],
    hashToken: 'token',
    hashTokenExpiresAt: undefined
  })
  try {
    worker.dispatchEvent(new MessageEvent('message', {
      data: fromDataWorker.returnData({ fetchMethod: 'single', batch: 5, slicedDataArray: [item(5)] })
    }))
    expect(store.data.get(5)?.id).toBe('5')
    expect(store.batchFetched.size).toBe(0)

    worker.dispatchEvent(new MessageEvent('message', {
      data: fromDataWorker.returnData({ fetchMethod: 'batch', batch: 5, slicedDataArray: [item(100)] })
    }))
    expect(store.data.get(100)?.id).toBe('100')
    expect(store.batchFetched.get(5)).toBe(true)
  } finally {
    removeHandleDataWorkerReturn(worker)
  }
})
