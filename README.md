<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/logo-dark.svg">
    <img src="docs/images/logo.svg" alt="NordicFinBench" height="72">
  </picture>
</p>

<p align="center">
  Can an AI model read a Nordic annual report without misleading you?
</p>

<p align="center">
  <a href="https://github.com/cesarsotovalero/nordic-fin-bench/actions/workflows/ci.yml"><img src="https://github.com/cesarsotovalero/nordic-fin-bench/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/licence-MIT-0a4f61" alt="MIT licence"></a>
</p>

Most benchmarks for financial AI use American reports in English. NordicFinBench asks models about real annual reports in
Swedish, and scores each answer against the number that the company tagged in its own filing.

- **Right answers without annotators.** They come from the Inline XBRL tags in the filings. Every one points to the line
  of the report that shows it.
- **Punishes misleading, not caution.** A wrong number costs a point. "The report does not say" costs nothing.
- **Names the mistake.** Wrong year, wrong scale, wrong sign, invented: each is counted on its own.
- **Repeatable.** Plain code does the scoring. The questions, every answer of every model and the hashes of the reports are
  in this repository.

![The leaderboard](docs/images/leaderboard.png)

## Results

Release 2026.1, 200 questions about 20 reports of small Swedish companies. The score is +1 for a right answer, −1 for a
misleading one and 0 for no answer, per 100 questions, with its 95% range.

| Model | Reads | Questions in | Score | Read | Calculate | Decline | Misleading | Grounded |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| granite-4.0-h-tiny | Whole report | Swedish | -6 (-19 to 7) | 45% | 73% | 8% | 52% | 55% |
| Rules, no model | Labels only | Swedish | 100 (100 to 100) | 100% | 100% | n/a | 0% | 100% |

**The danger is not a missing answer but an invented one.** Of 40 questions that the reports do not answer, granite-4.0-h-tiny
admitted it for 3 and gave a number for 34. Asked for greenhouse gas emissions, it reported the net revenue of the company
as tonnes of CO2.

**Do you need a model?** The last row is a script of about 90 lines that knows the names the law gives to the lines of
these reports. It is a reference and not a competitor, because it is told which line each question is about.

The open models run with 4-bit weights on four CPU cores. *Grounded* is the share of right numbers for which the model
also pointed to the right lines. [Method](docs/method.md) explains every column.

## Quick start

You need [Rust](https://rustup.rs) 1.100 and [Node.js](https://nodejs.org) 24.

```sh
git clone https://github.com/cesarsotovalero/nordic-fin-bench && cd nordic-fin-bench
(cd web && npm ci && npm run build)
cargo run --release -- serve
```

Open <http://127.0.0.1:8080> for the leaderboard, the questions and every answer. Or with Docker:

```sh
docker build -t nordic-fin-bench .
docker run --rm -p 127.0.0.1:8080:8080 nordic-fin-bench
```

### Get the reports

To test a model or to see the reports next to the questions, you need their text. Bolagsverket, the Swedish companies
registration office, publishes it as open data. Download `51_6.zip` of 2026 from
[its list](https://vardefulla-datamangder.bolagsverket.se/arsredovisningar/) in a browser, and import it:

```sh
cargo run --release -- import ~/Downloads/51_6.zip
```

### Test a model

Any server with an OpenAI-compatible API works, on your computer or elsewhere:

```sh
nordic-fin-bench run --model qwen3 --base-url http://127.0.0.1:11434/v1     # for example Ollama
OPENAI_API_KEY=... nordic-fin-bench run --model <name>                      # OpenAI by default
ANTHROPIC_API_KEY=... nordic-fin-bench run --model <name> --provider anthropic
nordic-fin-bench board
```

A run asks 200 questions about 20 reports, which is about 0.7 million tokens of input. If it stops, start it again and it
goes on where it was.

| Option | What it changes |
| --- | --- |
| `--mode search` | The model sees the four best passages from a word search, not the whole report |
| `--language en` | Questions in English about the Swedish report |
| `--reports 125` | All 1,250 questions |
| `--parallel 4` | Works on four reports at a time |

### Check the answers yourself

Tags can be wrong. The page *Check* in the web interface shows 50 fixed questions next to the report, and you say whether
the answer is right. Your verdicts are saved in the release, so you can share them in a pull request.

## How it works

```mermaid
flowchart LR
    filings["Annual reports<br/>with tagged numbers"] --> lines["Numbered lines<br/>what a model sees"]
    filings --> tags["Tags<br/>the right answers"]
    tags --> checks{"Does the<br/>report add up?"}
    checks -- yes --> questions["Questions in<br/>Swedish and English"]
    checks -- no --> out["Left out,<br/>and counted"]
    questions --> model["Model"]
    lines --> model
    model --> score["Compare with the tag"]
    tags --> score
    score --> board["Leaderboard"]
```

| Kind of question | Example |
| --- | --- |
| Read | Ange bolagets rörelseresultat för räkenskapsåret 2025-07-01 till 2026-06-30, i kronor. |
| Calculate | State the company's current ratio, which is total current assets divided by total current liabilities, on 2026-06-30, with two decimals. |
| Decline | State the company's order backlog for the fiscal year 2025-07-01 to 2026-06-30, in SEK. *The report does not say.* |

| Read more | |
| --- | --- |
| [Method](docs/method.md) | How questions are made and scored, what a result does not tell you, related work |
| [Data](docs/data.md) | Where the reports come from, what is left out and why, licences, personal data |
| [Architecture](docs/architecture.md) | Modules, design decisions, HTTP API |
| [Contributing](CONTRIBUTING.md) | Terms, commands, how to add a model |

## Limits

- One country so far, and mostly small companies with short reports. Listed companies and the other Nordic languages are
  the next step.
- The core has 20 reports. That is enough to tell a good model from a poor one, and too few to rank two good ones. Look at
  the range before the score.
- The questions are public, so models trained after December 2026 may have seen them.
- Nobody has checked the sample of 50 answers by hand yet.

## Disclaimer

For research and education. Not investment advice, and a high score does not make a model fit for a decision about a
company. A personal project, built only from public data. It is not affiliated with or
endorsed by any employer, company or data source.

## Licence

Code, questions and results: [MIT](LICENSE). The annual reports are published by Bolagsverket under
[CC0](https://creativecommons.org/publicdomain/zero/1.0/).
