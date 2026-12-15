import { describe, expect, it, vi } from 'vitest'
import { effectScope } from 'vue'
import { useImageViewport } from './useImageViewport'

const frame = () => ({ width: 390, height: 570 })
const content = () => ({ width: 390, height: 292.5 })

function pointer(pointerId: number, clientX: number, timeStamp = 0) {
  return {
    pointerId, clientX, clientY: 236, timeStamp,
    pointerType: 'touch', button: 0, type: 'pointerup',
    currentTarget: {
      getBoundingClientRect: () => ({ left: 0, top: 0, ...frame() }),
      setPointerCapture: vi.fn()
    },
    stopPropagation: vi.fn(),
    preventDefault: vi.fn()
  } as unknown as PointerEvent
}

describe('mobile viewport gestures', () => {
  it('allows single-finger paging until pinch, then pans without moving the pinch centre', () => {
    const scope = effectScope()
    scope.run(() => {
      const viewer = useImageViewport(frame, content)
      viewer.down(pointer(1, 145))
      expect(viewer.locked.value).toBe(false)
      viewer.down(pointer(2, 245))
      expect(viewer.locked.value).toBe(true)
      viewer.move(pointer(1, 120))
      viewer.move(pointer(2, 270))
      viewer.move(pointer(1, 45))
      viewer.move(pointer(2, 345))
      expect(viewer.view.value).toEqual({ scale: 3, x: 0, y: 98 })
      viewer.end(pointer(2, 345))
      viewer.move(pointer(1, 85))
      expect(viewer.view.value.x).toBe(40)
      viewer.end(pointer(1, 85))
      expect(viewer.locked.value).toBe(true)
      viewer.reset()
      expect(viewer.locked.value).toBe(false)
    })
    scope.stop()
  })

  it('ignores the synthetic mouse double click after a touch double tap', () => {
    const scope = effectScope()
    scope.run(() => {
      const viewer = useImageViewport(frame, content)
      for (const t of [100, 220]) {
        const tap = pointer(t, 180, t)
        viewer.down(tap)
        viewer.end(tap)
      }
      viewer.doubleClick(pointer(3, 180, 225))
      expect(viewer.zoomed.value).toBe(true)
      viewer.doubleClick(pointer(4, 180, 1300))
      expect(viewer.zoomed.value).toBe(false)
    })
    scope.stop()
  })
})
