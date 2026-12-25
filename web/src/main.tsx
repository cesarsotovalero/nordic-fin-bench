import '@fontsource-variable/familjen-grotesk'
import './style.css'
import { StrictMode, useEffect } from 'react'
import { createRoot } from 'react-dom/client'
// The page is part of the address after the #, because a host of plain files knows only one page.
import { HashRouter, Link, NavLink, Route, Routes, useLocation } from 'react-router'
import { AuditPage } from './Audit'
import { Board } from './Board'
import { QuestionPage, Questions } from './Questions'
import { RunPage } from './Run'

function App() {
  const { pathname } = useLocation()
  useEffect(() => {
    window.scrollTo(0, 0)
  }, [pathname])
  return (
    <>
      <header className="bar">
        <Link to="/" className="brand">
          <img src="./mark.svg" alt="" width="30" height="30" />
          NordicFinBench
        </Link>
        <nav>
          <NavLink to="/" end>
            Leaderboard
          </NavLink>
          <NavLink to="/questions">Questions</NavLink>
          <NavLink to="/check">Check</NavLink>
        </nav>
      </header>
      <main>
        <Routes>
          <Route path="/" element={<Board />} />
          <Route path="/runs/:id" element={<RunPage />} />
          <Route path="/questions" element={<Questions />} />
          <Route path="/questions/*" element={<QuestionPage />} />
          <Route path="/check" element={<AuditPage />} />
          <Route
            path="*"
            element={
              <p>
                There is no page here. Go back to the <Link to="/">leaderboard</Link>.
              </p>
            }
          />
        </Routes>
      </main>
      <footer>
        Questions built from annual reports that <a href="https://bolagsverket.se">Bolagsverket</a> publishes as open
        data. For research and education. Not investment advice, and a high score does not make a model fit for a decision
        about a company.
      </footer>
    </>
  )
}

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <HashRouter>
      <App />
    </HashRouter>
  </StrictMode>,
)
