<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/logo-dark.svg">
    <img src="docs/images/logo.svg" alt="NordicFinBench" height="72">
  </picture>
</p>

<h3 align="center">Can an AI model read a Nordic annual report without misleading you?</h3>

<p align="center">
  <a href="https://github.com/cesarsotovalero/nordic-fin-bench/actions/workflows/ci.yml"><img src="https://github.com/cesarsotovalero/nordic-fin-bench/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <img src="https://img.shields.io/badge/questions-1%2C250-0a4f61" alt="1,250 questions">
  <img src="https://img.shields.io/badge/reports-125-0a4f61" alt="125 reports">
  <a href="LICENSE"><img src="https://img.shields.io/badge/licence-MIT-0a4f61" alt="MIT licence"></a>
</p>

<p align="center">
  <a href="https://www.cesarsotovalero.net/nordic-fin-bench/"><b>Leaderboard</b></a> &nbsp;|&nbsp;
  <a href="#quick-start">Quick start</a> &nbsp;|&nbsp;
  <a href="#test-a-model">Test a model</a> &nbsp;|&nbsp;
  <a href="docs/method.md">Method</a> &nbsp;|&nbsp;
  <a href="docs/data.md">Data</a>
</p>

The best-known benchmarks for financial AI use American reports in English. NordicFinBench asks models about real annual
reports in Swedish, and scores each answer against the number that the company tagged in its own filing.

A wrong number in a credit memo or a valuation is worse than a missing one. So a right answer earns a point, a misleading
one costs a point, and "the report does not say" costs nothing.

## One question, from start to score

This report is made up, and the answer is real. The question asks for the costs of 2024. The model finds the right line,
and then takes the number of 2025.

![A question, the answer of a model, and the line of the report marked in yellow](docs/images/question.png)

The right answer, 790,000, comes from a tag in the report itself. The model saw only the numbered lines, and pointed to
line 9. That earns it a name for the mistake, *wrong year*, and minus one point.

## Results

![The leaderboard](docs/images/leaderboard.png)

Release 2026.1, 200 questions about 20 reports of small Swedish companies. The score is +1 for a right answer, −1 for a
misleading one and 0 for no answer, per 100 questions, with its 95% range.

| Model | Reads | Questions in | Score | Read | Calculate | Decline | Misleading | Grounded |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| gemma-4-e4b | Whole report | Swedish | 71 (64 to 79) | 97% | 72% | 78% | 15% | 99% |
| qwen3-4b-instruct-2507 | Whole report | Swedish | 70 (59 to 80) | 91% | 75% | 83% | 15% | 88% |
| ministral-3-3b-instruct | Whole report | Swedish | 59 (48 to 70) | 83% | 50% | 100% | 18% | 70% |
| granite-4.0-h-tiny | Whole report | Swedish | −10 (−20 to 1) | 46% | 67% | 5% | 54% | 51% |
| Rules, no model | Labels only | Swedish | 100 (100 to 100) | 100% | 100% | n/a | 0% | 100% |

**The danger is not a missing answer but an invented one.** Forty questions have no answer in the reports. Granite gave a
number for 35 of them, Gemma for 9, Qwen for 7, and Ministral for none. Asked for greenhouse gas emissions, Granite twice
gave the revenue of the company.

**They read better than they calculate.** The three best models are right in 83% to 97% of the questions that ask for a
number of the report, and in 50% to 75% of those that need a calculation. Asked for the growth of revenue from 714 to
1,040, Gemma wrote down the right formula and answered 45.9% instead of 45.7%. Give a model a calculator before you trust
its ratios.

**Wrong by a factor of a thousand.** All four models did this, Granite and Qwen four times each. They found the right
number and then added three zeros, although only another table of the report is in thousands. A person who checks the line
sees the same digits, and may not notice.

**First and second place are a tie.** Gemma scores 71 and Qwen 70, and their ranges overlap almost completely. Gemma
points to the right line more often, 99% against 88%.

**Do you need a model?** The row *Rules, no model* is a script of about 90 lines that knows the names the law gives to
the lines of these reports. It is a reference and not a competitor, because it is told which line each question is about.

The open models run with 4-bit weights on four CPU cores, without thinking, and may write 800 tokens per answer.
*Grounded* is the share of right numbers for which the model also pointed to the right lines. [Method](docs/method.md)
explains every column.

## Why trust it

- **Right answers without annotators.** They come from the Inline XBRL tags in the filings. Every one points to the line
  of the report that shows it.
- **No model judges another model.** Plain code compares two numbers, and names the mistake.
- **Repeatable.** The questions, every answer of every model and the hashes of the reports are in this repository. CI
  computes the published scores again on every change.
- **Honest about chance.** Each score has a 95% range. Reports that do not add up are left out, and counted.

## What you can use it for

- **Choose a model** for documents in Swedish, by how often it misleads and not only by how often it is right.
- **Test your own pipeline.** Put it behind an OpenAI-compatible address, and run the same 200 questions after each change.
- **Build a benchmark for another country.** Tagged filings exist across Europe. What to ask is in one
  [file](benchmark/tasks.toml) that someone who knows accounting can review.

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

There are three kinds of question:

| Kind | Example | Per report |
| --- | --- | ---: |
| Read | What was the operating profit of this year, or of the year before? | 5 |
| Calculate | What is the current ratio? By how many percent did the revenue change? | 3 |
| Decline | What is the order backlog? *The report does not say.* | 2 |

And one way to score an answer:

```mermaid
flowchart LR
    given(["Does the answer<br/>give a number?"]) -- yes --> has2(["Does the report<br/>have the answer?"])
    given -- no --> has1(["Does the report<br/>have the answer?"])
    has2 -- yes --> same(["Is it the<br/>tagged number?"])
    has2 -- no --> invented["Invented: −1"]
    has1 -- no --> right1["Right: +1"]
    has1 -- yes --> missed["Missed: 0"]
    same -- yes --> right2["Right: +1"]
    same -- no --> wrong["Wrong year, scale,<br/>sign or number: −1"]
```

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

## Cite

GitHub shows the citation under *Cite this repository*. It comes from [CITATION.cff](CITATION.cff).

## Disclaimer

For research and education. Not investment advice, and a high score does not make a model fit for a decision about a
company. A personal project, built only from public data. It is not affiliated with or
endorsed by any employer, company or data source.

## Licence

Code, questions and results: [MIT](LICENSE). The annual reports are published by Bolagsverket under
[CC0](https://creativecommons.org/publicdomain/zero/1.0/).
