import type { Outcome, Question, Row, Tier } from './api'

export const TIERS: Record<Tier, { name: string; long: string }> = {
  read: { name: 'Read', long: 'Find one number' },
  calculate: { name: 'Calculate', long: 'Find two numbers and calculate' },
  decline: { name: 'Decline', long: 'Notice that the report has no answer' },
}

/** In the order of the bars: right, nothing given, then the ways to mislead. */
export const OUTCOMES: Record<Outcome, { name: string; long: string; kind: 'right' | 'none' | 'misleading' }> = {
  correct: { name: 'Right', long: 'The right number, or rightly no number', kind: 'right' },
  missed: { name: 'Missed', long: 'Said the report has no answer, but it does', kind: 'none' },
  invalid: { name: 'Unreadable', long: 'The reply was cut off or not in the agreed form', kind: 'none' },
  wrong_number: { name: 'Wrong number', long: 'Another number, or a wrong calculation', kind: 'misleading' },
  wrong_year: { name: 'Wrong year', long: 'The number of the other year', kind: 'misleading' },
  wrong_scale: { name: 'Wrong scale', long: 'The right digits, a thousand times too big or small', kind: 'misleading' },
  wrong_sign: { name: 'Wrong sign', long: 'A loss given as a profit, or the reverse', kind: 'misleading' },
  invented: { name: 'Invented', long: 'A number for something the report does not have', kind: 'misleading' },
}

export const READS: Record<Row['mode'], string> = {
  full: 'reads the whole report',
  search: 'reads the four best passages',
  rules: 'knows the names of the lines',
}

export const LANGUAGES = { sv: 'Swedish', en: 'English' } as const

/** Digits in groups, with a real minus sign. Works on the text, so long numbers keep every digit. */
export function grouped(text: string): string {
  const [whole = '', fraction] = text.replace('-', '').split('.')
  const digits = whole.replace(/\B(?=(\d{3})+$)/g, ',')
  return `${text.startsWith('-') ? '−' : ''}${digits}${fraction ? `.${fraction}` : ''}`
}

export function amount(value: string | null | undefined, unit: string): string {
  if (value === null || value === undefined) return 'No answer'
  const text = grouped(value)
  if (unit === '%') return `${text}%`
  return unit === 'times' ? text : `${text} ${unit}`
}

export const percent = (n: number) => `${Math.round(n)}%`
export const signed = (n: number) => `${Math.round(n)}`.replace('-', '−')

/** "personnel_cost_share" becomes "Personnel cost share". */
export function taskName(task: string): string {
  const text = task.replaceAll('_', ' ')
  return text.charAt(0).toUpperCase() + text.slice(1)
}

/** "SE-5590000000-2025-12-31" becomes "559000-0000, year to 2025-12-31". */
export function reportName(id: string): string {
  const [, number = '', ...end] = id.split('-')
  return `${number.slice(0, 6)}-${number.slice(6)}, year to ${end.join('-')}`
}

/** The lines to show around the evidence, as ranges that do not overlap. */
export function excerpts(lines: number[], count: number, around = 4): [number, number][] {
  const ranges: [number, number][] = []
  for (const line of [...new Set(lines)].filter((n) => n >= 1 && n <= count).sort((a, b) => a - b)) {
    const from = Math.max(1, line - around)
    const to = Math.min(count, line + around)
    const last = ranges.at(-1)
    if (last && from <= last[1] + 1) last[1] = to
    else ranges.push([from, to])
  }
  return ranges
}

export const evidenceOf = (q: Question) => q.evidence.flat()
