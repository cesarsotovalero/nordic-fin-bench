# Architecture

NordicFinBench is one Rust program with a React interface. It has no database. A release is a folder of JSON files
that Git can compare, and the text of the reports is one file in a folder that Git ignores.

```mermaid
flowchart LR
    weekly["Weekly file<br/>Bolagsverket"] --> page["report.rs, page.rs<br/>numbered lines and tags"]
    page --> data[("data<br/>stays on your computer")]
    data --> questions["questions.rs"]
    tasks["benchmark/tasks.toml"] --> questions
    questions --> release[("releases/2026.1<br/>published")]
    release --> run["run.rs"]
    data --> run
    run --> model["model.rs<br/>any model"]
    run --> rules["rules.rs<br/>no model"]
    model --> score["score.rs"]
    rules --> score
    score --> release
    release --> board["board.rs"] --> site["site.rs<br/>server or plain files"] --> web["React interface"]
```

| Module | Job |
| --- | --- |
| `page.rs` | Turns an Inline XBRL page into numbered lines, and keeps the tagged numbers with the line they are on |
| `report.rs` | Opens the weekly files, finds the fiscal years, saves the reports |
| `questions.rs` | Checks a report and writes its questions from `benchmark/tasks.toml` |
| `release.rs` | Reads and writes a release, picks the sample for people to check |
| `run.rs` | Asks every question, one report at a time, and goes on where an earlier run stopped |
| `model.rs` | Talks to OpenAI-compatible servers and to the Claude API |
| `search.rs` | Finds the four best passages of 15 lines with BM25, for `--mode search` |
| `rules.rs` | The reference without a model |
| `score.rs` | Names the result of one answer |
| `board.rs` | Turns answers into the leaderboard, with the range |
| `site.rs` | Serves the interface and its data, or writes both as plain files |

## Decisions

**Lines instead of a PDF.** Reading a picture of a page is a different skill, with its own benchmarks. Numbered lines
also give a model a cheap way to point to its source.

**Results are kept as answers, not as scores.** The leaderboard is computed when it is read. `rescore` applies a change of
the scoring to every kept answer without asking a model again, and CI fails if the published scores differ from what the
code gives.

**The tags decide which line counts as evidence.** The text and the tags come out of the same pass over the page, so a line
number cannot drift from the number on it.

**The report comes before the question in every request.** The questions about one report follow each other, so a server
that keeps its work on the beginning of a request reads each report once.

**A published site without a server.** `export` writes the same JSON that the server gives, so the page on a static host and
the one on your computer cannot disagree.

## HTTP API

`nordic-fin-bench serve` listens on `127.0.0.1:8080`. It has no sign-in, and anyone who can reach it can add a check. Do
not expose it to a network. Use `export` to publish.

| Endpoint | Returns |
| --- | --- |
| `GET /api/release.json` | Name, size and left-out counts of the release |
| `GET /api/board.json` | One row per run, best score first |
| `GET /api/questions.json` | Every question with its answer and evidence |
| `GET /api/runs/{id}.json` | The answers of a run, such as `granite-4.0-h-tiny.full.sv` |
| `GET /api/reports/{id}.json` | The lines of a report. Only if you imported it, and never in an export |
| `GET /api/audit.json` | The sample to check and the checks so far |
| `POST /api/audit` | Adds a check: `{"question": "...", "reviewer": "...", "verdict": "right"}`. The verdict is `right`, `wrong` or `unclear`, and `note` is optional |

Amounts are strings with the exact decimal value.
