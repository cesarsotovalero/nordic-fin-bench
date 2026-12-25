import { Fragment, useEffect, useRef } from 'react'
import { type Question, type Release, type Report, useApi } from './api'
import { evidenceOf, excerpts, reportName } from './words'

export interface Pointer {
  model: string
  lines: number[]
}

interface Props {
  question: Question
  pointers?: Pointer[]
  /** Show every line, and not only those around the answer. */
  whole?: boolean
}

export function Page(props: Props) {
  const { data: release } = useApi<Release>('release')
  if (!release) return null
  if (release.has_text) return <Sheet {...props} />
  return (
    <p className="quiet">
      The text of the report is not published here. Import the weekly file on your own computer to read it next to the
      question.
    </p>
  )
}

/** The part of the report with the answer, and in its margin the models that pointed to each line. */
function Sheet({ question, pointers = [], whole = false }: Props) {
  const { data, error } = useApi<Report>(`reports/${question.report}`)
  const sheet = useRef<HTMLDivElement>(null)
  useEffect(() => {
    const first = sheet.current?.querySelector<HTMLElement>('.lit')
    if (first && sheet.current) sheet.current.scrollTop = first.offsetTop - 120
  }, [data])
  if (error) return <p role="alert">{error}</p>
  if (!data) return <p className="quiet">Opening the report.</p>
  const evidence = new Set(evidenceOf(question))
  const near = excerpts([...evidence, ...pointers.flatMap((p) => p.lines)], data.lines.length)
  const ranges: [number, number][] = whole || near.length === 0 ? [[1, data.lines.length]] : near
  return (
    <figure className={whole || near.length === 0 ? 'page tall' : 'page'}>
      <figcaption>{reportName(question.report)}</figcaption>
      <div className="sheet" ref={sheet} tabIndex={0} role="region" aria-label="Report">
        <table>
          <tbody>
            {ranges.map(([from, to], i) => (
              <Fragment key={from}>
                {i > 0 && (
                  <tr className="cut">
                    <td colSpan={3}>…</td>
                  </tr>
                )}
                {data.lines.slice(from - 1, to).map((text, at) => {
                  const line = from + at
                  const by = pointers.filter((p) => p.lines.includes(line))
                  const lit = evidence.has(line)
                  return (
                    <tr key={line} className={lit ? 'lit' : undefined}>
                      <th scope="row">{line}</th>
                      <td>
                        <Cells text={text} lit={lit} />
                      </td>
                      <td className={lit ? 'margin right' : 'margin misleading'}>{by.map((p) => p.model).join(', ')}</td>
                    </tr>
                  )
                })}
              </Fragment>
            ))}
          </tbody>
        </table>
      </div>
    </figure>
  )
}

/** Keeps each date on one line. */
export function Dated({ text }: { text: string }) {
  return text.split(/(\d{4}-\d{2}-\d{2})/).map((part, i) => (i % 2 ? <span key={i} className="date">{part}</span> : part))
}

function Cells({ text, lit }: { text: string; lit: boolean }) {
  const cells = text.split('|').map((c) => c.trim())
  const body =
    cells.length === 1 ? (
      text
    ) : (
      <span className="cells">
        {cells.map((c, i) => (
          <span key={i}>{c}</span>
        ))}
      </span>
    )
  return lit ? <mark>{body}</mark> : body
}
