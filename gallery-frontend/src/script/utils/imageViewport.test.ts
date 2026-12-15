import { describe, expect, it } from 'vitest'
import { fitImage, gesture, initialViewport, transformView } from './imageViewport'

const frame = { width: 400, height: 300 }
const center = { x: 0, y: 0 }

describe('image viewport', () => {
  it('normalizes upscaled pairs but keeps small single images at native size', () => {
    const small = { width: 120, height: 60 }
    expect(fitImage(small, frame, false)).toEqual(small)
    expect(fitImage(small, frame, true)).toEqual({ width: 400, height: 200 })
    expect(fitImage({ width: 4800, height: 2400 }, frame, true)).toEqual(fitImage(small, frame, true))
    expect(fitImage({ width: 60, height: 120 }, frame, true)).toEqual({ width: 150, height: 300 })
  })

  it('anchors the pixel under the cursor and restores the initial view', () => {
    const at = { x: 110, y: -55 }
    const view = transformView(initialViewport, frame, frame, at, at, 3)
    expect(view).toEqual({ scale: 3, x: -220, y: 110 })
    expect(transformView(view, frame, frame, at, at, 0.1)).toEqual(initialViewport)
  })

  it('combines two-finger translation and scaling in a single transform', () => {
    const points = new Map([[2, center], [7, { x: 60, y: 0 }]])
    const before = gesture(points)
    points.set(7, { x: 120, y: 0 })
    const after = gesture(points)
    if (!before || !after) throw new Error('Missing gesture')
    const view = transformView(initialViewport, frame, frame, before, after, after.distance / before.distance)
    expect(view).toEqual({ scale: 2, x: 0, y: 0 })
    points.delete(2)
    expect(gesture(points)).toEqual({ x: 120, y: 0, distance: 1 })
  })

  it('bounds panning per axis and caps zoom even for coincident pointers', () => {
    const wide = { width: 400, height: 100 }
    const far = { x: 900, y: 800 }
    expect(transformView(initialViewport, frame, wide, center, far, 2))
      .toEqual({ scale: 2, x: 200, y: 0 })
    expect(transformView(initialViewport, frame, frame, center, far, Infinity).scale).toBe(32)
    expect(gesture(new Map([[1, center], [2, center]]))?.distance).toBe(1)
  })
})
