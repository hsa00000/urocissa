export interface Size {
  width: number
  height: number
}

export interface Point {
  x: number
  y: number
}

export interface Viewport extends Point {
  scale: number
}

export const initialViewport: Viewport = { scale: 1, x: 0, y: 0 }

export function fitImage(image: Size, frame: Size, enlarge: boolean): Size {
  const scale = Math.min(
    frame.width / Math.max(1, image.width),
    frame.height / Math.max(1, image.height),
    enlarge ? Infinity : 1
  )
  return { width: image.width * scale, height: image.height * scale }
}

// Pointer coordinates are relative to the centre of the viewport. Keep the
// pixel under the old midpoint anchored to the new midpoint, even at a limit.
export function transformView(
  view: Viewport,
  frame: Size,
  content: Size,
  from: Point,
  to: Point,
  factor: number
): Viewport {
  const scale = Math.min(32, Math.max(1, view.scale * factor))
  if (scale === 1) return initialViewport
  function offset(axis: 'x' | 'y', dimension: keyof Size) {
    const limit = Math.max(0, (content[dimension] * scale - frame[dimension]) / 2)
    const value = to[axis] + (view[axis] - from[axis]) * (scale / view.scale)
    return Math.max(-limit, Math.min(limit, value))
  }
  return { scale, x: offset('x', 'width'), y: offset('y', 'height') }
}

export function gesture(points: Map<number, Point>) {
  const [a, b] = points.values()
  if (!a) return undefined
  if (!b) return { ...a, distance: 1 }
  return {
    x: (a.x + b.x) / 2,
    y: (a.y + b.y) / 2,
    distance: Math.max(1, Math.hypot(a.x - b.x, a.y - b.y))
  }
}
