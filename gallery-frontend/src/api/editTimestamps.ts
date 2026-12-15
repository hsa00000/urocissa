import axios from 'axios'
import type { TimestampContext } from '@/store/modalStore'

export const TIMESTAMP_PAGE_SIZE = 50
const MIN_TIMESTAMP = -62135596800000
const MAX_TIMESTAMP = 253402300799999

export function inTimestampRange(value: number): boolean {
  return Number.isSafeInteger(value) && value >= MIN_TIMESTAMP && value <= MAX_TIMESTAMP
}

export function shiftInRange(
  page: Pick<TimestampPage, 'minTimestamp' | 'maxTimestamp'>, delta: number
): boolean {
  return page.minTimestamp !== null && page.maxTimestamp !== null &&
    inTimestampRange(page.minTimestamp + delta) && inTimestampRange(page.maxTimestamp + delta)
}
export interface TimestampSort {
  key: 'filename' | 'timestamp'
  order: 'asc' | 'desc'
}
export type TimestampMode = 'reorder' | 'uniform' | 'incremental' | 'shift' | 'clear'
export interface TimestampRow {
  filename: string
  timestamp: number
  reorderTimestamp: number
  // Null means this item already uses its automatic timestamp.
  automaticTimestamp: number | null
}
export interface TimestampPage {
  manualCount: number
  minTimestamp: number | null
  maxTimestamp: number | null
  token: string
  total: number
  page: number
  rows: TimestampRow[]
  anchorIndex: number | null
}
export interface TimestampSettings {
  mode: TimestampMode
  baseTimestamp: number
  intervalMs: number
  anchor: number | null
}
export async function previewTimestamps(
  context: TimestampContext,
  sort: TimestampSort,
  previousAnchor: { token: string; index: number } | null
) {
  const response = await axios.post<TimestampPage>('/post/timestamp-preview', {
    timestamp: context.timestamp,
    selection: context.selection,
    sortKey: sort.key,
    locale: new Intl.Collator().resolvedOptions().locale,
    descending: sort.order === 'desc',
    previousAnchor
  }, { timeout: 120_000 })
  return response.data
}
export async function fetchTimestampPage(token: string, page: number) {
  const response = await axios.get<TimestampPage>('/get/timestamp-preview', {
    params: { token, page_number: page }, timeout: 30_000
  })
  return response.data
}
export async function releaseTimestampPreview(token: string) {
  await axios.delete('/delete/timestamp-preview', { params: { token }, timeout: 5_000 })
}
export async function editTimestamps(token: string, settings: TimestampSettings) {
  // A local timeout cannot cancel a running database transaction.
  await axios.put('/put/edit_timestamps', { token, ...settings }, { timeout: 0 })
}

export function previewTimestamp(
  row: TimestampRow, index: number, settings: TimestampSettings, anchorTimestamp: number | null
): number {
  switch (settings.mode) {
    case 'clear': return row.automaticTimestamp ?? row.timestamp
    case 'reorder': return row.reorderTimestamp
    case 'uniform': return settings.baseTimestamp
    case 'incremental': return settings.baseTimestamp + index * settings.intervalMs
    case 'shift': return anchorTimestamp === null
      ? row.timestamp
      : row.timestamp + (settings.baseTimestamp - anchorTimestamp)
  }
}

export function formatTimestamp(value: number, offset: number): string {
  const date = new Date(value + offset * 60_000)
  return Number.isFinite(date.getTime()) ? date.toISOString().replace('T', ' ').replace('Z', '') : 'Invalid date'
}

export function parseTimestamp(local: string, offset: number): number {
  if (!/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}(?::\d{2}(?:\.\d{1,3})?)?$/.test(local)) return NaN
  const normalized = local.length === 16 ? `${local}:00.000`
    : local.length === 19 ? `${local}.000` : local.padEnd(23, '0')
  const utc = Date.parse(`${local}Z`)
  if (!Number.isFinite(utc)) return NaN
  const canonical = new Date(utc).toISOString().slice(0, 23)
  // Compare the supplied components rather than accepting Date's overflow normalization.
  if (canonical !== normalized || !Number.isInteger(offset) || offset < -720 || offset > 840) return NaN
  const timestamp = utc - offset * 60_000
  return inTimestampRange(timestamp) ? timestamp : NaN
}
