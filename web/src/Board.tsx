import { Link } from 'react-router'
import { type Release, type Row, useApi } from './api'
import { LANGUAGES, OUTCOMES, READS, TIERS, percent, signed } from './words'

export function Board() {
  const { data: rows, error } = useApi<Row[]>('board')
  const { data: release } = useApi<Release>('release')
  if (error) return <p role="alert">{error}</p>
  if (!rows || !release) return <p>Loading the results.</p>
  const models = rows.filter((r) => r.mode !== 'rules')
  return (
    <>
      <div className="opening">
        <h1>Can an AI model read a Nordic annual report without misleading you?</h1>
        <p>
          Each model answers questions about real annual reports of Swedish companies. The right answers are the numbers
          that the companies tagged in their own filings. A right answer earns a point, a misleading one costs a point,
          and “the report does not say” costs nothing.
        </p>
      </div>

      {models.length === 0 && (
        <p>
          No model has been tested in this release yet. Start with <code>nordic-fin-bench run --help</code>.
        </p>
      )}
      {models.length > 0 && <Bars rows={rows} />}

      <h2>By kind of question</h2>
      <div className="scroll">
        <table>
          <thead>
            <tr>
              <th scope="col">Model</th>
              <th scope="col" className="number">Score</th>
              <th scope="col" className="number">95% range</th>
              {Object.values(TIERS).map((t) => (
                <th scope="col" className="number" key={t.name}>
                  {t.name}
                  <small>{t.long}</small>
                </th>
              ))}
              <th scope="col" className="number">
                Points to the line
                <small>Of its right numbers</small>
              </th>
              <th scope="col" className="number">
                Tokens
                <small>In and out, per question</small>
              </th>
            </tr>
          </thead>
          <tbody>
            {rows.map((r) => (
              <tr key={r.id}>
                <th scope="row">
                  <Name row={r} />
                </th>
                <td className="number strong">{signed(r.score)}</td>
                <td className="number">
                  {signed(r.range[0])} to {signed(r.range[1])}
                </td>
                <td className="number">{percent(r.right.read ?? 0)}</td>
                <td className="number">{percent(r.right.calculate ?? 0)}</td>
                <td className="number">{r.mode === 'rules' ? 'n/a' : percent(r.right.decline ?? 0)}</td>
                <td className="number">{percent(r.grounded)}</td>
                <td className="number">
                  {r.mode === 'rules' ? 'none' : `${Math.round(r.input_tokens)} + ${Math.round(r.output_tokens)}`}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <p className="quiet">
        Release {release.name}: {release.questions.toLocaleString('en-GB')} questions about {release.reports} reports.
        The results here use the {release.core} core reports. The range shows how much the score moves when the reports
        are drawn again at random, so two models whose ranges overlap a lot are not clearly different.
      </p>
      {models.length < rows.length && (
        <p className="quiet">
          The last row is a short script without a model. The law fixes the names of the lines in these reports, and the
          script knows them, so it shows that the answers can be found. It is told what each question is about, which a
          model has to work out from the wording.
        </p>
      )}
    </>
  )
}

function Name({ row }: { row: Row }) {
  const unfinished = row.answered < row.questions && `, ${row.answered} of ${row.questions} answered so far`
  return (
    <>
      <Link to={`/runs/${row.id}`}>{row.model}</Link>
      <small>
        {READS[row.mode]}
        {row.mode !== 'rules' && `, asked in ${LANGUAGES[row.language]}`}
        {unfinished}
      </small>
    </>
  )
}

/** Leaves room for the number at the end of the longest bar. */
const length = (percent: number) => `calc((100% - 3.6rem) * ${percent / 100})`

/** Misleading answers to the left of the line and right ones to the right, so that a careful model leans right. */
function Bars({ rows }: { rows: Row[] }) {
  return (
    <figure className="bars">
      <figcaption className="keys">
        <span className="key misleading">Misleading</span>
        <span className="key right">Right</span>
        <span>Percent of the questions. The rest got no answer.</span>
      </figcaption>
      <ol>
        {rows.map((r) => {
          const right = (100 * (r.outcomes.correct ?? 0)) / Math.max(1, r.answered)
          const none = 100 - right - r.misleading
          return (
            <li key={r.id} className={r.mode === 'rules' ? 'reference' : undefined}>
              <div className="who">
                <Name row={r} />
              </div>
              <Link
                to={`/runs/${r.id}`}
                className="bar-row"
                aria-label={`${r.model}: ${percent(right)} right, ${percent(r.misleading)} misleading, ${percent(none)} without an answer`}
              >
                <span className="side left">
                  <b>{percent(r.misleading)}</b>
                  <i style={{ width: length(r.misleading) }} />
                </span>
                <span className="side">
                  <i style={{ width: length(right) }} />
                  <b>{percent(right)}</b>
                </span>
                <Tip row={r} />
              </Link>
            </li>
          )
        })}
      </ol>
    </figure>
  )
}

function Tip({ row }: { row: Row }) {
  return (
    <span className="tip" aria-hidden="true">
      {Object.entries(OUTCOMES).map(([id, o]) => {
        const count = row.outcomes[id as keyof typeof OUTCOMES]
        return count ? (
          <span key={id} className={o.kind}>
            <b>{count}</b> {o.name.toLowerCase()}
          </span>
        ) : null
      })}
    </span>
  )
}
