# Data

## Release 2026.1

| | |
| --- | --- |
| Source | [Bolagsverket](https://vardefulla-datamangder.bolagsverket.se/arsredovisningar/), the Swedish companies registration office, file `51_6.zip` |
| Licence of the reports | [CC0](https://creativecommons.org/publicdomain/zero/1.0/), as stated by Bolagsverket |
| Licence of the questions and answers | MIT, as the rest of this repository |
| Filed | Week 51 of 2026 |
| Language | Swedish |
| Reports read | 654 |
| Reports used | 125, of which the first 20 are the core that a normal run uses |
| Questions | 1,250: 625 read, 375 calculate, 250 decline |

Of the 654 reports, 529 are left out:

| Why | Reports |
| --- | ---: |
| No previous year | 354 |
| Net revenue under SEK 500,000 | 171 |
| Balance sheet does not add up | 4 |

In the reports that are used, 6 numbers are left out because their line has no name, and 1 because the report prints it
twice with different values.

## What is in the repository

`releases/2026.1` holds everything that is needed to repeat or check a result, except the text of the reports:

| File | Content |
| --- | --- |
| `release.json` | The reports, by organisation number and last day of the year, each with the SHA-256 of the filed page |
| `questions.jsonl` | The questions in both languages, with the answer, the lines it is on and the tags it comes from |
| `runs/*.jsonl` | One file per run. The first line has the settings, and each line after it has one answer |
| `audit.jsonl` | The verdicts of people who checked answers. It appears with the first check |

## What is not

- **The text of the reports.** It is open data, but a copy here would outlive a correction at the source. You download the
  weekly file yourself, and the hashes prove that it is the same one.
- **Names of people.** Board members and auditors sign the reports. Their names are replaced before a model or a reader
  sees the text. This relies on the tags for names, so a name in running text that is tagged nowhere can remain on your own
  computer.
- **Sole traders.** Their organisation number is the identity number of a person. Only limited companies are read.

## Get the reports

Bolagsverket refuses automated downloads, so use a browser. Open the
[list of files](https://vardefulla-datamangder.bolagsverket.se/arsredovisningar/), download `51_6.zip` of 2026, and run

```sh
nordic-fin-bench import ~/Downloads/51_6.zip
```

## Make a new release

```sh
nordic-fin-bench import 52_1.zip 52_2.zip
nordic-fin-bench --release releases/2026.2 generate --core 50
```

The same files give the same questions, byte for byte. Once a release has results, `generate` refuses to change it.
