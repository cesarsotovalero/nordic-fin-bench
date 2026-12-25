# Contributing to NordicFinBench

A benchmark that asks AI models about Nordic annual reports and takes the right answers from the tags in the filings. Rust
program in `src`, React interface in `web`, what is asked in `benchmark/tasks.toml`, questions and results in `releases`.
Read `docs/method.md` before changing a question or the scoring.

## Commands

```sh
cargo fmt && cargo clippy --all-targets -- -D warnings && cargo test
cd web && npm run lint && npm test && npm run build
cargo run -- serve      # API and web/dist on 127.0.0.1:8080
cargo run -- rescore    # after a change to the scoring
```

## Terms

- **Report**: the annual report of one company for one fiscal year.
- **Fact**: one tagged number in a report.
- **Line**: a numbered line of the text that a model sees. A row of a table is one line.
- **Evidence**: the lines that show a number that the question needs.
- **Tier**: the kind of question, which is read, calculate or decline.
- **Release**: a fixed set of questions with all results on them.
- **Core**: the reports at the top of a release that a normal run uses.
- **Run**: one model, in one mode and one language, on one release.
- **Misleading**: an answer that gives a wrong number. A missing answer is not misleading.
- **Grounded**: a right number whose lines show every figure that is needed.

## Add the results of a model

Run it on the core of the current release with `--note` for anything that a reader should know, such as the quantisation,
and open a pull request with the new file in `releases/<name>/runs`. Do not edit an answer by hand.

## Rules

- The questions of a release with results never change. Make a new release.
- No model decides whether an answer is right.
- A question that cannot be trusted is left out and counted. It is never repaired by hand.
- Amounts are `Decimal` in Rust and strings in JSON. No floats outside shares and scores.
- No personal data. Names of people are replaced, and sole traders are not read.
- Do not commit the text of real reports. Fixtures are made up.
- Bump `version` in `benchmark/tasks.toml` whenever it changes.
