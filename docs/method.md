# Method

How the questions are made, how an answer is scored, and what the numbers can and cannot tell you.

## Where the right answers come from

Swedish limited companies can file their annual report as [Inline XBRL](https://www.xbrl.org/specification/inlinexbrl-part1/rec-2013-11-18/inlinexbrl-part1-rec-2013-11-18.html):
a normal page on which each number carries a tag, such as `Nettoomsattning` for net revenue. The tags give the right
answer, its fiscal year, its scale and the line it is printed on. No person or model writes an answer down.

The model never sees the tags. It gets the text that a reader sees, as numbered lines:

```
[53] Rörelseintäkter, lagerförändringar m. m.
[54] Nettoomsättning |  | 1 234 567 | 800 000
```

Names of people that the filing tags as names are replaced with `[name]`.

## Three kinds of question

| Kind | What it asks | Per report |
| --- | --- | ---: |
| Read | One of 17 lines, for this year or the year before | 5 |
| Calculate | One of 7 ratios or changes, which needs two numbers | 3 |
| Decline | Something the report does not state, such as the order backlog or a year it does not cover | 2 |

Every question exists in Swedish and in English. The reports are in Swedish either way.
[`benchmark/tasks.toml`](../benchmark/tasks.toml) lists every line, ratio and topic, so that someone who knows
accounting can review it without reading Rust.

Which questions a report gets is decided by a hash of the question. That is arbitrary, the same on every machine, and
nobody can pick the convenient ones.

### Which reports are left out

A question needs an answer that can be trusted. A report is left out if it

- has no previous year, because many questions compare two years,
- has net revenue under SEK 500,000, because most ratios of a company without a business mean nothing,
- has a balance sheet that does not add up, beyond the rounding of its numbers.

A single number is left out if the report prints it twice with different values, if it stands on a line without a name,
or if it is zero. [Data](data.md) has the counts.

### Questions without an answer

A topic is asked about only if none of its words is in the report. An earlier year is asked about only if it lies before
everything in the report and its digits appear nowhere.

## How an answer is scored

A model replies with the lines it used, one sentence of working and a number, or `null` if the report does not say. Plain
code compares the number with the tagged one. No model judges another model.

| Result | Meaning | Points |
| --- | --- | ---: |
| Right | The right number, or rightly no number | +1 |
| Missed | "The report does not say", but it does | 0 |
| Unreadable | The reply was cut off, or not in the agreed form | 0 |
| Wrong number | Another number, or a wrong calculation | −1 |
| Wrong year | The number of the other year | −1 |
| Wrong scale | The right digits, a thousand or a million times too big or small | −1 |
| Wrong sign | A loss given as a profit, or the reverse | −1 |
| Invented | A number for something the report does not have | −1 |

The **score** is the points per 100 questions. A model that is right half the time and misleading the other half scores
0, the same as a model that never answers. This is a choice: someone who has to check every answer gains nothing from
the first model.

Amounts have to be exact. Percentages may differ by 0.1 and ratios by 0.01. A rounded amount is right if the report
prints it that way somewhere else, as many reports do in an overview in thousands. A cost may be given with or without a
minus sign.

### The form of the reply

Servers can force a model to follow a JSON schema, and that can change an answer without anyone noticing. Two trials
showed it, both with the right number in the working:

- **`value` as a JSON number.** Qwen3 4B worked out 31,64 % and then wrote 3164. The schema does not allow a decimal
  comma, so the next digit was all it could write.
- **`value` as text or `null`.** Ministral 3 3B worked out a number and then wrote `null`. It writes numbers
  without quotes, which the schema does not allow. That way it left 128 of 200 answers empty, and at least 44 of them had
  the right number in the working.

So no schema is sent. The instructions describe the form, and the program reads what a model writes: a number with or
without quotes, the Swedish or the English way, with text around the JSON, with comments in it, or with a last value that
lacks its name, as Gemma 4 E4B wrote 13 times. The rules are the same for every model. A reply without a number that can
be read earns nothing, and is kept as the model wrote it.

### Pointing to the line

A right number is **grounded** if the lines that the model points to show every figure that is needed. A model may point
to three lines per figure at most, so that pointing at the whole page does not count. This does not change the score. It
tells you whether the answer can be checked quickly.

### The range

Questions about one report rise and fall together, so 200 questions about 20 reports hold less information than 200
separate ones. The 95% range comes from drawing whole reports again at random, 2,000 times. Two models whose ranges
overlap a lot are not clearly different.

## The reference without a model

`--mode rules` is a script of about 90 lines. It looks for the name of the line and takes the number in the column of
the year. The law fixes most of these names for small Swedish companies, so it gets nearly everything right.

It is a reference and not a competitor, because it is told which line each question is about. It is useful in two ways:

- It shows that the answers are in the text, where the tags say they are. It finds them without looking at the tags.
- It is a fair warning. If your documents have fixed names, a script is cheaper and better than a model.

## What a result does not tell you

- **Large companies.** These are mostly small companies with reports of a few pages. Group reports of listed companies are
  far longer and use names of their own.
- **Judgement.** The questions ask for facts, not for an opinion on a company.
- **Mistakes in the filings.** A company can tag the wrong number. The checks above catch some of that, and the page to
  [check the answers](../README.md#check-the-answers-yourself) is there for the rest.
- **Memory.** The questions and answers are public, so a future model may have seen them in its training. The reports were
  filed in December 2026, after the training of the models tested so far. New weekly files make a new release possible at
  any time.

## Related work

| Benchmark | Documents | Difference |
| --- | --- | --- |
| [FinanceBench](https://arxiv.org/abs/2311.11944) | American filings, in English | A wider range of questions, with the evidence for each |
| [LEDGER](https://arxiv.org/abs/2606.13100) | Long annual reports as PDF, mostly American | Also uses tagged data as the right answer, and tests reading of tables in a PDF |
| [MultiFinGround](https://arxiv.org/abs/2610.19432) | European listed companies, in English, French and Greek | Shows that finding a number and pointing to it are different skills |
| [Show Your Work](https://arxiv.org/abs/2611.24990) | American filings, in English | Finds that most confident mistakes are of scale, unit or period, which is why the table above names them |
| [EDINET-Bench](https://arxiv.org/abs/2506.08762) | Japanese filings | Tests harder judgements: fraud, next year's earnings, the industry |

None of these has reports in a Nordic language.
