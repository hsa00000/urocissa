import { parseTimestamp } from '@/api/editTimestamps'

export const fields = [
  { key: 'year', label: 'Year', min: 1, max: 9999, digits: 4 },
  { key: 'month', label: 'Month', min: 1, max: 12, digits: 2 },
  { key: 'day', label: 'Day', min: 1, max: 31, digits: 2 },
  { key: 'hour', label: 'Hour', min: 0, max: 23, digits: 2 },
  { key: 'minute', label: 'Minute', min: 0, max: 59, digits: 2 },
  { key: 'second', label: 'Second', min: 0, max: 59, digits: 2 },
  { key: 'ms', label: 'Ms', min: 0, max: 999, digits: 3 }
] as const

export type LocalFields = Record<(typeof fields)[number]['key'], string>

export function localFields(timestamp: number, offset: number): LocalFields {
  const date = new Date(timestamp + offset * 60_000)
  return {
    year: String(date.getUTCFullYear()),
    month: String(date.getUTCMonth() + 1),
    day: String(date.getUTCDate()),
    hour: String(date.getUTCHours()),
    minute: String(date.getUTCMinutes()),
    second: String(date.getUTCSeconds()),
    ms: String(date.getUTCMilliseconds())
  }
}

export function timestampFromFields(input: LocalFields, offset: number): number {
  const values = { ...input }
  for (const { key, min, max, digits } of fields) {
    const value = input[key]
    if (!/^\d+$/.test(value) || value.length > digits || +value < min || +value > max) return NaN
    values[key] = value.padStart(digits, '0')
  }
  const { year, month, day, hour, minute, second, ms } = values
  return parseTimestamp(`${year}-${month}-${day}T${hour}:${minute}:${second}.${ms}`, offset)
}

export function offsetLabel(offset: number) {
  if (offset === 0) return 'GMT'
  const hours = String(Math.floor(Math.abs(offset) / 60)).padStart(2, '0')
  const minutes = String(Math.abs(offset) % 60).padStart(2, '0')
  return `GMT${offset < 0 ? '-' : '+'}${hours}:${minutes}`
}

interface ZoneOption {
  title: string
  offsetLabel: string
  value: number
}

let cachedZones: ZoneOption[] | undefined

// The picker selects a fixed offset. Zone names are search hints, not DST rules.
export function timezoneOptions(): ZoneOption[] {
  if (cachedZones !== undefined) return cachedZones
  const reference = new Date()
  const hints = new Map<number, Set<string>>()
  const timeZones = typeof Intl.supportedValuesOf === 'function' ? Intl.supportedValuesOf('timeZone') : []
  for (const timeZone of timeZones) {
    const formatter = new Intl.DateTimeFormat('en', { timeZone, timeZoneName: 'longOffset' })
    const label = formatter.formatToParts(reference).find(part => part.type === 'timeZoneName')?.value
    const match = /^GMT([+-])(\d\d):(\d\d)$/.exec(label ?? '')
    const offset = match === null ? 0 : (match[1] === '-' ? -1 : 1) * (Number(match[2]) * 60 + Number(match[3]))
    const cities = hints.get(offset) ?? new Set<string>()
    cities.add(timeZone.replaceAll('_', ' '))
    hints.set(offset, cities)
  }
  cachedZones = Array.from({ length: 105 }, (_, index) => {
    const value = -720 + index * 15
    const offset = offsetLabel(value)
    const cities = [...(hints.get(value) ?? [])]
    return {
      title: [offset, ...cities.slice(0, 3)].join(' · '),
      offsetLabel: offset,
      value,
      search: cities.join(' ')
    }
  })
  return cachedZones
}
