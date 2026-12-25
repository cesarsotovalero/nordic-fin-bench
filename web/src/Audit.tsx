import { useState } from 'react'
import { type Audit, type Check, type Question, type Release, type Verdict, sendCheck, useApi } from './api'
import { Dated, Page } from './Page'
import { amount } from './words'

const VERDICTS: Record<Verdict, string> = { right: 'Right', wrong: 'Wrong', unclear: 'Unclear' }
const REVIEWER = 'nordic-fin-bench reviewer'

export function AuditPage() {
  const audit = useApi<Audit>('audit')
  const { data: questions } = useApi<Question[]>('questions')
  const { data: release } = useApi<Release>('release')
  if (audit.error) return <p role="alert">{audit.error}</p>
  if (!audit.data || !questions || !release) return <p>Loading the sample.</p>
  const byId = new Map(questions.map((q) => [q.id, q]))
  const sample = audit.data.sample.flatMap((id) => byId.get(id) ?? [])
  return (
    <>
      <div className="opening">
        <h1>Check the answers yourself</h1>
        <p>
          The right answers come from the tags in the filings, not from a person. Tags can be wrong, and so can the
          wording of a question. The same {sample.length} questions are set aside for anyone who wants to read the report
          and judge the answer.
        </p>
      </div>
      {release.has_text ? (
        <Checking sample={sample} before={audit.data.checks} />
      ) : (
        <>
          <Tally checks={audit.data.checks} />
          <p>
            This needs the text of the reports, which is not published here. Follow the guide in the repository to import
            the reports on your own computer, and open this page there.
          </p>
        </>
      )}
    </>
  )
}

function Tally({ checks }: { checks: Check[] }) {
  if (checks.length === 0) return <p className="quiet">Nobody has checked an answer in this release yet.</p>
  const people = new Set(checks.map((c) => c.reviewer)).size
  const count = (v: Verdict) => checks.filter((c) => c.verdict === v).length
  return (
    <p className="quiet">
      {checks.length} checks by {people} {people === 1 ? 'person' : 'people'}: {count('right')} right, {count('wrong')}{' '}
      wrong, {count('unclear')} unclear.
    </p>
  )
}

function Checking({ sample, before }: { sample: Question[]; before: Check[] }) {
  const [reviewer, setReviewer] = useState(() => localStorage.getItem(REVIEWER) ?? '')
  const [checks, setChecks] = useState(before)
  const [note, setNote] = useState('')
  const [error, setError] = useState('')
  const [sending, setSending] = useState(false)
  const mine = new Map(checks.filter((c) => c.reviewer === reviewer.trim()).map((c) => [c.question, c]))
  const [at, setAt] = useState(() => Math.max(0, sample.findIndex((q) => !mine.has(q.id))))
  const q = sample[at]
  if (!q) return null
  const go = (to: number) => {
    setAt((to + sample.length) % sample.length)
    setNote('')
    setError('')
  }
  const judge = async (verdict: Verdict) => {
    const check: Check = { question: q.id, reviewer: reviewer.trim(), verdict, note: note.trim() }
    setSending(true)
    try {
      await sendCheck(check)
      localStorage.setItem(REVIEWER, check.reviewer)
      setChecks((all) => [...all.filter((c) => c.question !== q.id || c.reviewer !== check.reviewer), check])
      go(at + 1)
    } catch (e) {
      setError(`The check was not saved: ${(e as Error).message}`)
    } finally {
      setSending(false)
    }
  }
  const verdict = mine.get(q.id)?.verdict
  return (
    <>
      <Tally checks={checks} />
      <label className="name">
        Your name, shown with the checks
        <input value={reviewer} maxLength={60} onChange={(e) => setReviewer(e.target.value)} autoComplete="name" />
      </label>
      <div className="desk">
        <section className="checking">
          <p className="quiet">
            Question {at + 1} of {sample.length}, {mine.size} checked by you
            {verdict && `. You called this one ${VERDICTS[verdict].toLowerCase()}`}
          </p>
          <h2>
            <Dated text={q.en} />
          </h2>
          <p lang="sv" className="quiet">
            {q.sv}
          </p>
          <p className="claim">
            {q.answer === null ? 'The report does not say' : amount(q.answer, q.unit)}
            {q.also && <small>also right: {q.also.map((a) => amount(a, q.unit)).join(', ')}</small>}
          </p>
          <label className="name">
            Note, if something is off
            <input value={note} maxLength={1000} onChange={(e) => setNote(e.target.value)} />
          </label>
          <div className="verdicts">
            {(Object.keys(VERDICTS) as Verdict[]).map((v) => (
              <button key={v} type="button" disabled={sending || !reviewer.trim()} onClick={() => judge(v)}>
                {VERDICTS[v]}
              </button>
            ))}
            <button type="button" className="plain" onClick={() => go(at - 1)}>
              Back
            </button>
            <button type="button" className="plain" onClick={() => go(at + 1)}>
              Skip
            </button>
          </div>
          {!reviewer.trim() && <p className="quiet">Fill in your name to save a check.</p>}
          {error && <p role="alert">{error}</p>}
        </section>
        <Page key={q.id} question={q} whole />
      </div>
    </>
  )
}
