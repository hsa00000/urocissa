import { computed, shallowRef, watch } from 'vue'
import { gesture, initialViewport, transformView, type Point, type Size } from '@utils/imageViewport'

export function useImageViewport(frame: () => Size, content: () => Size) {
  const view = shallowRef(initialViewport)
  const points = new Map<number, Point>()
  const pinching = shallowRef(false)
  const zoomed = computed(() => view.value.scale > 1)
  const locked = computed(() => pinching.value || zoomed.value)
  let start = gesture(points)
  let startView = view.value

  // Anchor to the start of the gesture, so clamping one intermediate move
  // (e.g. when an image is still letterboxed) cannot shift the pinch centre.
  function anchor() {
    start = gesture(points)
    startView = view.value
  }

  let lastTouch = -Infinity
  let tap: Point | undefined
  let lastTap: (Point & { time: number }) | undefined

  function reset() {
    view.value = initialViewport
    points.clear()
    anchor()
    pinching.value = false
    tap = lastTap = undefined
  }
  watch([() => frame().width, () => frame().height, () => content().width, () => content().height], reset)

  function point(event: MouseEvent) {
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect()
    return {
      x: event.clientX - rect.left - rect.width / 2,
      y: event.clientY - rect.top - rect.height / 2
    }
  }

  function toggle(at: Point) {
    view.value = zoomed.value
      ? initialViewport
      : transformView(view.value, frame(), content(), at, at, 2.5)
  }

  function down(event: PointerEvent) {
    if (event.button !== 0 || points.size >= 2) return
    const at = point(event)
    points.set(event.pointerId, at)
    anchor()
    tap = points.size === 1 && event.pointerType === 'touch' ? at : undefined
    if (points.size === 2) {
      pinching.value = true
      lastTap = undefined
    }
    const target = event.currentTarget as HTMLElement
    target.setPointerCapture(event.pointerId)
    if (locked.value) event.stopPropagation()
  }

  function move(event: PointerEvent) {
    if (!points.has(event.pointerId)) return
    const at = point(event)
    if (tap && Math.hypot(at.x - tap.x, at.y - tap.y) > 8) tap = undefined
    points.set(event.pointerId, at)
    const after = gesture(points)
    if (!locked.value || !start || !after) return
    event.stopPropagation()
    view.value = transformView(
      startView, frame(), content(), start, after, after.distance / start.distance
    )
  }

  function end(event: PointerEvent) {
    if (!points.delete(event.pointerId)) return
    anchor()
    if (points.size === 0) pinching.value = false
    if (event.pointerType === 'touch') lastTouch = event.timeStamp
    if (tap && event.type === 'pointerup') {
      const time = event.timeStamp
      if (lastTap && time - lastTap.time < 320 &&
          Math.hypot(tap.x - lastTap.x, tap.y - lastTap.y) < 32) {
        toggle(tap)
        lastTap = undefined
        event.preventDefault()
      } else {
        lastTap = { ...tap, time }
      }
    }
    tap = undefined
  }

  function wheel(event: WheelEvent) {
    if (event.deltaY === 0) return
    const unit = event.deltaMode === 0 ? 1 : event.deltaMode === 1 ? 16 : frame().height
    const at = point(event)
    const factor = Math.exp(Math.max(-1, Math.min(1, -event.deltaY * unit / 400)))
    view.value = transformView(view.value, frame(), content(), at, at, factor)
    anchor()
  }

  function doubleClick(event: MouseEvent) {
    // Touch browsers may also synthesize a mouse double-click after two taps.
    if (event.timeStamp - lastTouch > 500) toggle(point(event))
  }

  return { view, zoomed, locked, reset, down, move, end, wheel, doubleClick }
}
