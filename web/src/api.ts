import { useEffect, useState } from 'react'

export type Tier = 'read' | 'calculate' | 'decline'
export type Language = 'sv' | 'en'
export type Outcome =
  | 'correct'
  | 'missed'
  | 'invalid'
  | 'wrong_scale'
  | 'wrong_sign'
  | 'wrong_year'
  | 'wrong_number'
  | 'invented'

export interface Release {
  name: string
  created: string
  core: number
  reports: number
  questions: number
  left_out: Record<string, number>
  /** Whether the text of the reports is on this computer. The published site does not have it. */
  has_text: boolean
}

export interface Row {
  id: string
  model: string
  mode: 'full' | 'search' | 'rules'
  language: Language
  reports: number
  started: string
  harness: string
  note?: string
  answered: number
  questions: number
  score: number
  range: [number, number]
  outcomes: Partial<Record<Outcome, number>>
  right: Partial<Record<Tier, number>>
  grounded: number
  misleading: number
  input_tokens: number
  output_tokens: number
  seconds: number
}

export interface Question {
  id: string
  report: string
  tier: Tier
  task: string
  en: string
  sv: string
  unit: string
  /** Numbers are text, so that no digit is lost. */
  answer: string | null
  also?: string[]
  tolerance?: string
  evidence: number[][]
}

export interface Answer {
  question: string
  outcome: Outcome
  grounded: boolean
  value?: string
  lines?: number[]
  working?: string
}

export type Verdict = 'right' | 'wrong' | 'unclear'
export interface Check {
  question: string
  reviewer: string
  verdict: Verdict
  note?: string
}
export interface Audit {
  sample: string[]
  checks: Check[]
}

export interface Report {
  lines: string[]
}

export type Loaded<T> = { data?: T; error?: string }

const files = new Map<string, Promise<unknown>>()

/** Loads one of the files that the server and the published site both have. Each is loaded once per visit. */
function load(path: string): Promise<unknown> {
  const known = files.get(path)
  if (known) return known
  const file = fetch(`./api/${path}.json`).then((r) => {
    if (r.status === 404) throw new Error('This is not part of the release.')
    if (!r.ok) throw new Error(`The server answered with error ${r.status}.`)
    return r.json()
  })
  files.set(path, file)
  // A failure is not kept, so that opening the page again tries again.
  file.catch(() => files.delete(path))
  return file
}

function useFiles(paths: string[]): Loaded<unknown[]> {
  const key = paths.join('\n')
  const [state, setState] = useState<Loaded<unknown[]> & { key?: string }>({})
  useEffect(() => {
    let left = false
    Promise.all(key ? key.split('\n').map(load) : [])
      .then((data) => left || setState({ data, key }))
      .catch((e: Error) => {
        // The browser gives a TypeError when there is no answer at all.
        const error = e instanceof TypeError ? 'The server cannot be reached. Is "nordic-fin-bench serve" running?' : e.message
        if (!left) setState({ error, key })
      })
    return () => {
      left = true
    }
  }, [key])
  return state.key === key ? state : {}
}

export function useApi<T>(path: string): Loaded<T> {
  const { data, error } = useFiles([path])
  return { data: data?.[0] as T | undefined, error }
}

/** The answers of every run, in the order of the leaderboard. */
export function useRuns(rows: Row[] | undefined): { row: Row; answers: Answer[] }[] {
  const { data } = useFiles((rows ?? []).map((r) => `runs/${r.id}`))
  return (rows ?? []).flatMap((row, i) => (data?.[i] ? [{ row, answers: data[i] as Answer[] }] : []))
}

export async function sendCheck(check: Check): Promise<void> {
  const r = await fetch('./api/audit', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(check),
  })
  if (!r.ok) throw new Error(await r.text())
  files.delete('audit')
}
