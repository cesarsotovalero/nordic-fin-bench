import { useMemo } from 'react'
import { Link, useParams, useSearchParams } from 'react-router'
import { type Answer, type Question, type Row, useApi, useRuns } from './api'
import { Dated, Page } from './Page'
import { LANGUAGES, OUTCOMES, READS, TIERS, amount, reportName, taskName } from './words'

const SHOWN = 100

export function Questions() {
  const { data, error } = useApi<Question[]>('questions')
  const [params, setParams] = useSearchParams()
  const tier = params.get('tier') ?? ''
  const task = params.get('task') ?? ''
  const text = params.get('text') ?? ''
  const tasks = useMemo(
    () => [...new Set((data ?? []).filter((q) => !tier || q.tier === tier).map((q) => q.task))].sort(),
    [data, tier],
  )
  if (error) return <p role="alert">{error}</p>
  if (!data) return <p>Loading the questions.</p>
  const set = (changes: Record<string, string>) => {
    const next = new URLSearchParams(params)
    for (const [k, v] of Object.entries(changes)) if (v) next.set(k, v)
    else next.delete(k)
    setParams(next, { replace: true })
  }
  const wanted = text.toLowerCase()
  const found = data.filter(
    (q) =>
      (!tier || q.tier === tier) &&
      (!task || q.task === task) &&
      (!wanted || `${q.en} ${q.sv} ${reportName(q.report)}`.toLowerCase().includes(wanted)),
  )
  return (
    <>
      <h1>Questions</h1>
      <form className="filters" onSubmit={(e) => e.preventDefault()}>
        <label>
          Search
          <input
            type="search"
            value={text}
            placeholder="A word or an organisation number"
            onChange={(e) => set({ text: e.target.value })}
          />
        </label>
        <label>
          Kind
          <select value={tier} onChange={(e) => set({ tier: e.target.value, task: '' })}>
            <option value="">All kinds</option>
            {Object.entries(TIERS).map(([id, t]) => (
              <option key={id} value={id}>
                {t.name}
              </option>
            ))}
          </select>
        </label>
        <label>
          Asks for
          <select value={task} onChange={(e) => set({ task: e.target.value })}>
            <option value="">Anything</option>
            {tasks.map((t) => (
              <option key={t} value={t}>
                {taskName(t)}
              </option>
            ))}
          </select>
        </label>
      </form>
      <p className="quiet" aria-live="polite">
        {found.length === 0
          ? 'No question matches. Remove a filter to see more.'
          : `${found.length.toLocaleString('en-GB')} questions${found.length > SHOWN ? `, the first ${SHOWN} are shown` : ''}`}
      </p>
      <List questions={found.slice(0, SHOWN)} />
    </>
  )
}

export function List({ questions, answers }: { questions: Question[]; answers?: Map<string, Answer> }) {
  if (questions.length === 0) return null
  return (
    <div className="scroll">
      <table className="wide">
        <thead>
          <tr>
            <th scope="col">Question</th>
            {answers && <th scope="col">Result</th>}
            {answers && <th scope="col" className="number">Its answer</th>}
            <th scope="col" className="number">Right answer</th>
          </tr>
        </thead>
        <tbody>
          {questions.map((q) => {
            const a = answers?.get(q.id)
            return (
              <tr key={q.id}>
                <th scope="row">
                  <Link to={`/questions/${q.id}`}>{q.en}</Link>
                  <small>{reportName(q.report)}</small>
                </th>
                {answers && <td className={a && OUTCOMES[a.outcome].kind}>{a && OUTCOMES[a.outcome].name}</td>}
                {answers && <td className="number">{a && a.outcome !== 'invalid' && amount(a.value, q.unit)}</td>}
                <td className="number">{amount(q.answer, q.unit)}</td>
              </tr>
            )
          })}
        </tbody>
      </table>
    </div>
  )
}

export function QuestionPage() {
  const id = useParams()['*'] ?? ''
  const { data: questions, error } = useApi<Question[]>('questions')
  const { data: rows } = useApi<Row[]>('board')
  const question = questions?.find((q) => q.id === id)
  if (error) return <p role="alert">{error}</p>
  if (!questions) return <p>Loading the question.</p>
  if (!question)
    return (
      <p>
        This release has no such question. Go back to <Link to="/questions">all questions</Link>.
      </p>
    )
  const report = questions.filter((q) => q.report === question.report)
  return <Detail key={id} question={question} rows={rows ?? []} siblings={report} />
}

function Detail({ question: q, rows, siblings }: { question: Question; rows: Row[]; siblings: Question[] }) {
  const at = siblings.indexOf(q)
  const next = siblings[(at + 1) % siblings.length]
  const replies = useRuns(rows).flatMap(({ row, answers }) => {
    const answer = answers.find((a) => a.question === q.id)
    return answer ? [{ row, answer }] : []
  })
  const pointers = replies.flatMap(({ row, answer }) =>
    row.mode !== 'rules' && answer.lines?.length ? [{ model: row.model, lines: answer.lines }] : [],
  )
  return (
    <>
      <div className="opening">
        <h1 className="long">
          <Dated text={q.en} />
        </h1>
        <p lang="sv" className="quiet">
          {q.sv}
        </p>
      </div>
      <dl className="facts">
        <div>
          <dt>Right answer</dt>
          <dd>{q.answer === null ? 'The report does not say' : amount(q.answer, q.unit)}</dd>
        </div>
        {q.also && (
          <div>
            <dt>Also right</dt>
            <dd>{q.also.map((a) => amount(a, q.unit)).join(', ')}</dd>
          </div>
        )}
        {q.tolerance && (
          <div>
            <dt>Margin</dt>
            <dd>±{amount(q.tolerance, q.unit)}</dd>
          </div>
        )}
        <div>
          <dt>Kind</dt>
          <dd>{TIERS[q.tier].long}</dd>
        </div>
      </dl>
      {replies.length > 0 && (
        <div className="scroll">
          <table className="wide">
            <thead>
              <tr>
                <th scope="col">Model</th>
                <th scope="col">Result</th>
                <th scope="col" className="number">Its answer</th>
                <th scope="col">Its working</th>
              </tr>
            </thead>
            <tbody>
              {replies.map(({ row, answer: a }) => (
                <tr key={row.id}>
                  <th scope="row">
                    <Link to={`/runs/${row.id}`}>{row.model}</Link>
                    <small>
                      {READS[row.mode]}
                      {row.mode !== 'rules' && `, asked in ${LANGUAGES[row.language]}`}
                    </small>
                  </th>
                  <td className={OUTCOMES[a.outcome].kind}>{OUTCOMES[a.outcome].name}</td>
                  <td className="number">{a.outcome === 'invalid' ? 'Unreadable' : amount(a.value, q.unit)}</td>
                  <td>{a.working}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      <Page question={q} pointers={pointers} />
      {next && next !== q && (
        <p>
          <Link to={`/questions/${next.id}`}>Next question about this report</Link>
        </p>
      )}
    </>
  )
}
