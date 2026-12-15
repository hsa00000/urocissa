import { describe, expect, it } from 'vitest'
import { parseTimestamp, previewTimestamp, shiftInRange } from './editTimestamps'
import { localFields, timestampFromFields } from '@/components/Modal/Timestamp/dateFields'

describe('timestamp editing', () => {
  it('checks UTC limits after applying offsets and shifting all pages', () => {
    const minTimestamp = parseTimestamp('0001-01-01T00:00', 0)
    const maxTimestamp = parseTimestamp('9999-12-31T23:59:59.999', 0)
    expect(parseTimestamp('0001-01-01T00:00', 60)).toBeNaN()
    expect(parseTimestamp('9999-12-31T23:59', -60)).toBeNaN()
    expect(shiftInRange({ minTimestamp, maxTimestamp }, 0)).toBe(true)
    expect(shiftInRange({ minTimestamp, maxTimestamp }, -1)).toBe(false)
    expect(shiftInRange({ minTimestamp, maxTimestamp }, 1)).toBe(false)
  })
  it('preserves milliseconds and explicit UTC offsets without browser timezone dependence', () => {
    expect(parseTimestamp('1970-01-01T08:00:00.123', 480)).toBe(123)
    expect(parseTimestamp('1969-12-31T23:59:59.999', 0)).toBe(-1)
    expect(parseTimestamp('1970-01-01T00:00', 0)).toBe(0)
  })
  it('rejects invalid calendar dates and malformed input instead of normalizing it', () => {
    expect(parseTimestamp('2025-02-29T12:00', 0)).toBeNaN()
    expect(parseTimestamp('2024-02-29T12:00:00.005', 0)).toBe(Date.UTC(2024, 1, 29, 12, 0, 0, 5))
    expect(parseTimestamp('2024-01-01T24:00', 0)).toBeNaN()
    expect(parseTimestamp('', 0)).toBeNaN()
  })
  it('uses global page positions and retains relative distances for shift', () => {
    const row = { filename: 'photo', timestamp: 5000, reorderTimestamp: 2000, automaticTimestamp: null }
    const settings = { mode: 'incremental' as const, baseTimestamp: 100, intervalMs: 10, anchor: null }
    expect(previewTimestamp(row, 50, settings, null)).toBe(600)
    expect(previewTimestamp(row, 50, { ...settings, mode: 'reorder' }, null)).toBe(2000)
    expect(previewTimestamp(row, 50, { ...settings, mode: 'shift' }, 4000)).toBe(1100)
    expect(previewTimestamp(row, 50, { ...settings, mode: 'shift' }, null)).toBe(5000)
    expect(previewTimestamp(row, 50, { ...settings, mode: 'shift' }, 0)).toBe(5100)
  })

  it('previews clearing only manual timestamps, including a fallback at the epoch', () => {
    const row = { filename: 'photo', timestamp: 5000, reorderTimestamp: 2000, automaticTimestamp: null }
    const clear = { mode: 'clear' as const, baseTimestamp: 0, intervalMs: 0, anchor: null }
    expect(previewTimestamp(row, 0, clear, null)).toBe(5000)
    expect(previewTimestamp({ ...row, automaticTimestamp: 0 }, 50, clear, null)).toBe(0)
    expect(previewTimestamp({ ...row, automaticTimestamp: -100 }, 51, clear, null)).toBe(-100)
  })

  it('round trips the seven fields across day boundaries, including the epoch', () => {
    for (const value of [-1, 0, 5, Date.UTC(2024, 1, 29, 23, 59, 59, 999)]) {
      for (const offset of [-720, 345, 480, 840]) {
        expect(timestampFromFields(localFields(value, offset), offset)).toBe(value)
      }
    }
    const fields = localFields(0, 0)
    expect(timestampFromFields({ ...fields, ms: '5' }, 0)).toBe(5)
    expect(timestampFromFields({ ...fields, ms: '' }, 0)).toBeNaN()
    expect(timestampFromFields({ ...fields, minute: '60' }, 0)).toBeNaN()
    expect(timestampFromFields({ ...fields, month: '2', day: '29' }, 0)).toBeNaN()
    expect(timestampFromFields({ ...fields, year: '0099' }, 0)).toBe(Date.parse('0099-01-01T00:00:00Z'))
  })
})
