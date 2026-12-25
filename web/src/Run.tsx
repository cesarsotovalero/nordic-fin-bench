import { useMemo, useState } from 'react'
import { Link, useParams } from 'react-router'
import { type Answer, type Outcome, type Question, type Row, useApi } from './api'
import { List } from './Questions'
import { LANGUAGES, OUTCOMES, READS, signed } from './words'

export function RunPage() {
  const { id = '' } = useParams()
  const { data: rows, error } = useApi<Row[]>('board')
  const row = rows?.find((r) => r.id === id)
  if (error) return <p role="alert">{error}</p>
  if (!rows) return <p>Loading the results.</p>
  if (!row)
    return (
      <p>
        This release has no such run. Go back to the <Link to="/">leaderboard</Link>.
      </p>
    )
  return <Run key={id} row={row} />
}

function Run({ row }: { row: Row }) {
  const { data: answers, error } = useApi<Answer[]>(`runs/${row.id}`)
  const { data: questions } = useApi<Question[]>('questions')
  const [only, setOnly] = useState<Outcome | null>(null)
  const byQuestion = useMemo(() => new Map((answers ?? []).map((a) => [a.question, a])), [answers])
  if (error) return <p role="alert">{error}</p>
  if (!answers || !questions) return <p>Loading the answers.</p>
  const shown = questions.filter((q) => {
    const outcome = byQuestion.get(q.id)?.outcome
    return outcome && (!only || outcome === only)
  })
  return (
    <>
      <div className="opening">
        <h1>{row.model}</h1>
        <p>
          It {READS[row.mode]}
          {row.mode !== 'rules' && ` and is asked in ${LANGUAGES[row.language]}`}. {row.answered} of {row.questions}{' '}
          questions answered. Run on {row.started} with version {row.harness}
          {row.note && `, ${row.note}`}.
        </p>
      </div>
      <p>
        <strong>Score {signed(row.score)}</strong> (95% range {signed(row.range[0])} to {signed(row.range[1])})
      </p>
      <fieldset className="outcomes">
        <legend>Show the answers that were</legend>
        <Choice name="All" long="Every answer" count={answers.length} on={only === null} pick={() => setOnly(null)} />
        {(Object.keys(OUTCOMES) as Outcome[]).map((o) => {
          const count = row.outcomes[o]
          if (!count) return null
          const { name, long, kind } = OUTCOMES[o]
          return <Choice key={o} {...{ name, long, kind, count }} on={only === o} pick={() => setOnly(o)} />
        })}
      </fieldset>
      <List questions={shown} answers={byQuestion} />
    </>
  )
}

interface Option {
  name: string
  long: string
  kind?: string
  count: number
  on: boolean
  pick: () => void
}

function Choice({ name, long, kind, count, on, pick }: Option) {
  return (
    <button type="button" aria-pressed={on} onClick={pick} title={long}>
      <b className={kind}>{count}</b> {name}
    </button>
  )
}
