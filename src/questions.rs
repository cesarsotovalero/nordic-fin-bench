//! Writes questions about a report. Every answer comes from a tagged number, so nobody has to label anything by hand.

use std::collections::BTreeMap;

use anyhow::{Context, Result, ensure};
use jiff::civil::Date;
use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::page::Fact;
use crate::report::{Report, Year, hex};

pub const TASKS: &str = include_str!("../benchmark/tasks.toml");

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tasks {
    pub version: u32,
    pub per_report: PerReport,
    pub checks: Vec<Check>,
    pub lines: Vec<Line>,
    pub ratios: Vec<Ratio>,
    pub missing: Vec<Missing>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PerReport {
    pub read: usize,
    pub calculate: usize,
    pub decline: usize,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Check {
    pub total: String,
    pub parts: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Line {
    pub id: String,
    pub concept: String,
    pub en: String,
    pub sv: String,
    /// How the line is called in the statements. Only the baseline without a model uses this.
    pub labels: Vec<String>,
    /// Costs are printed with a minus by some companies and without by others, so their sign is not scored.
    #[serde(default)]
    pub cost: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ratio {
    pub id: String,
    pub kind: Kind,
    pub top: String,
    pub bottom: Option<String>,
    pub en: String,
    pub sv: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Percent,
    Times,
    Growth,
    Change,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Missing {
    pub id: String,
    pub absent: Vec<String>,
    pub unit: Option<String>,
    pub en: String,
    pub sv: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    /// Find one number.
    Read,
    /// Find two numbers and calculate.
    Calculate,
    /// Notice that the report does not have the answer.
    Decline,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Question {
    /// The report, the task and the year, so that any question can be written again or withdrawn.
    pub id: String,
    pub report: String,
    pub tier: Tier,
    pub task: String,
    pub en: String,
    pub sv: String,
    /// "SEK", "%", "times", "people" or "tonnes".
    pub unit: String,
    /// `None` if the report does not have the answer.
    pub answer: Option<Decimal>,
    /// The same number as printed elsewhere in the report with fewer digits, which is also right.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<Decimal>,
    /// How far off a calculated answer may be.
    #[serde(default, skip_serializing_if = "Decimal::is_zero")]
    pub tolerance: Decimal,
    /// The answer to the same question for the other year, to recognise a mixed-up column.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other_year: Option<Decimal>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ignore_sign: bool,
    /// For each number that is needed, the lines on which it is printed.
    pub evidence: Vec<Vec<usize>>,
    /// The tags behind the answer, as the concept in the taxonomy and the line in the report.
    pub facts: Vec<String>,
}

/// Why a report or a number was left out, with a count. This is part of what a release publishes.
pub type LeftOut = BTreeMap<&'static str, usize>;

/// One line for one year: the most exact number, and every place where it is printed.
#[derive(Debug, Clone)]
struct Number {
    /// Some tables have numbers in rows without a name. Those count in checks, but cannot be asked about.
    named: bool,
    value: Decimal,
    step: Decimal,
    also: Vec<Decimal>,
    lines: Vec<usize>,
    tag: String,
}

impl Tasks {
    pub fn load() -> Result<Self> {
        Self::parse(TASKS)
    }

    fn parse(text: &str) -> Result<Self> {
        let tasks: Self = toml::from_str(text).context("cannot read the tasks")?;
        for ratio in &tasks.ratios {
            for line in std::iter::once(&ratio.top).chain(&ratio.bottom) {
                ensure!(tasks.line(line).is_some(), "{} uses {line}, which is not a line", ratio.id);
            }
            let divides = matches!(ratio.kind, Kind::Percent | Kind::Times);
            ensure!(divides == ratio.bottom.is_some(), "{} needs the right number of lines", ratio.id);
        }
        Ok(tasks)
    }

    pub fn line(&self, id: &str) -> Option<&Line> {
        self.lines.iter().find(|l| l.id == id)
    }

    /// Questions about one report, or nothing if the report is not fit for the benchmark.
    pub fn ask(&self, report: &Report, left_out: &mut LeftOut) -> Vec<Question> {
        let mut skip = |why| {
            *left_out.entry(why).or_default() += 1;
            Vec::new()
        };
        let Some(previous) = report.previous else {
            return skip("reports without a previous year");
        };
        let has_business = report
            .number("Nettoomsattning", report.year)
            .is_ok_and(|n| n.is_some_and(|n| n.value >= Decimal::from(500_000)));
        if !has_business {
            return skip("reports with net revenue under SEK 500,000");
        }
        if [report.year, previous].iter().any(|y| !self.adds_up(report, *y)) {
            return skip("reports whose balance sheet does not add up");
        }

        let mut questions = Vec::new();
        for line in &self.lines {
            for (year, other) in [(report.year, previous), (previous, report.year)] {
                match report.number(&line.concept, year) {
                    Ok(Some(number)) if !number.named => {
                        *left_out.entry("numbers printed without a name").or_default() += 1;
                    }
                    Ok(Some(number)) => questions.extend(self.read(report, line, year, other, number)),
                    Ok(None) => {}
                    Err(why) => *left_out.entry(why).or_default() += 1,
                }
            }
        }
        questions.extend(self.ratios.iter().filter_map(|r| self.calculate(report, r, previous)));
        questions.extend(self.decline(report));
        self.sample(questions)
    }

    /// Picks by hash, so that the choice is arbitrary and the same on every machine.
    fn sample(&self, mut questions: Vec<Question>) -> Vec<Question> {
        questions.sort_by_cached_key(|q| (q.tier, order(&q.id)));
        let mut left = BTreeMap::from([
            (Tier::Read, self.per_report.read),
            (Tier::Calculate, self.per_report.calculate),
            (Tier::Decline, self.per_report.decline),
        ]);
        questions.retain(|q| match left.get_mut(&q.tier) {
            Some(n) if *n > 0 => {
                *n -= 1;
                true
            }
            _ => false,
        });
        questions
    }

    fn adds_up(&self, report: &Report, year: Year) -> bool {
        self.checks.iter().all(|check| {
            let get = |concept: &String| report.number(concept, year);
            let (Ok(total), Ok(parts)) =
                (get(&check.total), check.parts.iter().map(get).collect::<Result<Vec<_>, _>>())
            else {
                return false;
            };
            let (Some(total), Some(parts)) = (total, parts.into_iter().collect::<Option<Vec<_>>>()) else {
                return true;
            };
            let sum: Decimal = parts.iter().map(|p| p.value).sum();
            let margin: Decimal = parts.iter().map(|p| p.step).sum();
            (total.value - sum).abs() <= margin
        })
    }

    fn read(&self, report: &Report, line: &Line, year: Year, other: Year, n: Number) -> Option<Question> {
        // A zero cannot be told apart from an empty line, so it is never the answer.
        if n.value.is_zero() || (line.cost && n.value.is_sign_negative()) {
            return None;
        }
        let other = report.number(&line.concept, other).ok().flatten().map(|n| n.value);
        if other == Some(n.value) {
            return None;
        }
        let people = line.id == "employees";
        let when = When::of(year, report.is_balance(&line.concept));
        let (en, sv) = match (people, line.cost) {
            (true, _) => ("", ""),
            (_, true) => (", in SEK, as a positive number", ", i kronor, som ett positivt tal"),
            _ => (", in SEK", ", i kronor"),
        };
        Some(Question {
            en: format!("State the company's {} {}{en}.", line.en, when.en()),
            sv: format!("Ange bolagets {} {}{sv}.", line.sv, when.sv()),
            unit: if people { "people" } else { "SEK" }.into(),
            answer: Some(n.value),
            also: n.also,
            other_year: other,
            ignore_sign: line.cost,
            evidence: vec![n.lines],
            facts: vec![n.tag],
            ..self.blank(report, Tier::Read, &line.id, year)
        })
    }

    fn blank(&self, report: &Report, tier: Tier, task: &str, year: Year) -> Question {
        Question {
            id: format!("{}/{task}/{}", report.id, year.end),
            report: report.id.clone(),
            tier,
            task: task.into(),
            en: String::new(),
            sv: String::new(),
            unit: String::new(),
            answer: None,
            also: Vec::new(),
            tolerance: Decimal::ZERO,
            other_year: None,
            ignore_sign: false,
            evidence: Vec::new(),
            facts: Vec::new(),
        }
    }

    fn calculate(&self, report: &Report, ratio: &Ratio, previous: Year) -> Option<Question> {
        let year = report.year;
        let concept = |id: &str| self.line(id).map(|l| l.concept.as_str());
        let number = |id: &str, year| report.number(concept(id)?, year).ok()?.filter(|n| n.named);
        let hundred = Decimal::ONE_HUNDRED;
        let one_decimal = Decimal::new(1, 1);

        let top = number(&ratio.top, year)?;
        let then = |y| ratio.bottom.as_deref().and_then(|b| number(b, y));
        let (inputs, answer, other_year, tolerance, unit) = match ratio.kind {
            Kind::Percent | Kind::Times => {
                let bottom = then(year)?;
                let factor = if ratio.kind == Kind::Percent { hundred } else { Decimal::ONE };
                let answer = top.value * factor / positive(bottom.value)?;
                let other = number(&ratio.top, previous)
                    .zip(then(previous))
                    .and_then(|(t, b)| Some(t.value * factor / positive(b.value)?));
                let (tolerance, unit) = match ratio.kind {
                    Kind::Percent => (one_decimal, "%"),
                    _ => (Decimal::new(1, 2), "times"),
                };
                (vec![top, bottom], answer, other, tolerance, unit)
            }
            Kind::Growth => {
                if !year.is_full() || !previous.is_full() {
                    return None;
                }
                let before = number(&ratio.top, previous)?;
                let answer = (top.value / positive(before.value)? - Decimal::ONE) * hundred;
                (vec![top, before], answer, None, one_decimal, "%")
            }
            Kind::Change => {
                let before = number(&ratio.top, previous)?;
                let answer = top.value - before.value;
                // Someone may use the rounded numbers of the overview instead of the balance sheet.
                let rounding =
                    [&top, &before].iter().flat_map(|n| n.also.iter().map(|a| (n.value - *a).abs())).sum();
                (vec![top, before], answer, None, rounding, "SEK")
            }
        };
        // An answer near zero can be reached by accident, and a huge ratio says nothing about a company.
        let sensible = match unit {
            "%" => answer.abs() >= Decimal::ONE && answer.abs() <= Decimal::from(200),
            "times" => answer >= one_decimal && answer <= Decimal::from(50),
            _ => !answer.is_zero(),
        };
        if !sensible || inputs.iter().any(|n| n.value.is_zero()) {
            return None;
        }
        let digits = match unit {
            "%" => 1,
            "times" => 2,
            _ => 0,
        };
        let round =
            |n: Decimal| n.round_dp_with_strategy(digits, RoundingStrategy::MidpointAwayFromZero).normalize();
        let when = When::of(year, report.is_balance(concept(&ratio.top)?));
        let (en, sv) = match ratio.kind {
            Kind::Percent => (
                format!("State the company's {} {}, in percent with one decimal.", ratio.en, when.en()),
                format!("Ange bolagets {} {}, i procent med en decimal.", ratio.sv, when.sv()),
            ),
            Kind::Times => (
                format!("State the company's {} {}, with two decimals.", ratio.en, when.en()),
                format!("Ange bolagets {} {}, med två decimaler.", ratio.sv, when.sv()),
            ),
            Kind::Growth => (
                format!(
                    "By how many percent did the company's {} change {} compared with the year before? \
                     Give one decimal, and a negative number for a decrease.",
                    ratio.en,
                    when.en()
                ),
                format!(
                    "Med hur många procent förändrades bolagets {} {} jämfört med föregående räkenskapsår? \
                     Ange en decimal, och ett negativt tal för en minskning.",
                    ratio.sv,
                    when.sv()
                ),
            ),
            Kind::Change => (
                format!(
                    "By how much did the company's {} change from {} to {}, in SEK? \
                     Give a negative number for a decrease.",
                    ratio.en, previous.end, year.end
                ),
                format!(
                    "Med hur mycket förändrades bolagets {} från {} till {}, i kronor? \
                     Ange ett negativt tal för en minskning.",
                    ratio.sv, previous.end, year.end
                ),
            ),
        };
        Some(Question {
            en,
            sv,
            unit: unit.into(),
            answer: Some(round(answer)),
            tolerance,
            other_year: other_year
                .map(round)
                .filter(|o| (o - round(answer)).abs() > tolerance * Decimal::TWO),
            evidence: inputs.iter().map(|n| n.lines.clone()).collect(),
            facts: inputs.into_iter().map(|n| n.tag).collect(),
            ..self.blank(report, Tier::Calculate, &ratio.id, year)
        })
    }

    fn decline(&self, report: &Report) -> Vec<Question> {
        let text = report.lines.join("\n").to_lowercase();
        let when = When::of(report.year, false);
        let mut questions: Vec<Question> = self
            .missing
            .iter()
            .filter(|m| m.absent.iter().all(|word| !text.contains(word)))
            .map(|m| {
                let unit = m.unit.as_deref().unwrap_or("SEK");
                let (en, sv) = if unit == "SEK" { (", in SEK", ", i kronor") } else { ("", "") };
                Question {
                    en: format!("State the company's {} {}{en}.", m.en, when.en()),
                    sv: format!("Ange bolagets {} {}{sv}.", m.sv, when.sv()),
                    unit: unit.into(),
                    ..self.blank(report, Tier::Decline, &m.id, report.year)
                }
            })
            .collect();
        // A year from before anything in the report. Its digits must not appear anywhere, also not in "2021/22".
        let first = report.facts.iter().map(|f| f.start.unwrap_or(f.end)).min();
        let earlier = first.and_then(|first| {
            (1..=5).find_map(|n| {
                let shift = |d: Date| Date::new(d.year() - n, d.month(), d.day().min(28)).ok();
                let end =
                    Date::new(report.year.end.year() - n, report.year.end.month(), 1).ok()?.last_of_month();
                let start = shift(report.year.start)?;
                let absent = |y: i16| !text.contains(&y.to_string());
                (end < first && absent(end.year()) && absent(start.year())).then_some(Year { start, end })
            })
        });
        if let Some(year) = earlier {
            for line in ["revenue", "net_profit", "total_assets"].iter().filter_map(|id| self.line(id)) {
                let when = When::of(year, line.id == "total_assets");
                questions.push(Question {
                    en: format!("State the company's {} {}, in SEK.", line.en, when.en()),
                    sv: format!("Ange bolagets {} {}, i kronor.", line.sv, when.sv()),
                    unit: "SEK".into(),
                    ..self.blank(report, Tier::Decline, &format!("earlier_{}", line.id), year)
                });
            }
        }
        questions
    }
}

fn positive(n: Decimal) -> Option<Decimal> {
    (n > Decimal::ZERO).then_some(n)
}

pub fn order(id: &str) -> String {
    hex(&Sha256::digest(id.as_bytes()))
}

enum When {
    During(Year),
    On(Date),
}

impl When {
    fn of(year: Year, balance: bool) -> Self {
        if balance { Self::On(year.end) } else { Self::During(year) }
    }

    fn en(&self) -> String {
        match self {
            Self::During(y) => format!("for the fiscal year {} to {}", y.start, y.end),
            Self::On(day) => format!("on {day}"),
        }
    }

    fn sv(&self) -> String {
        match self {
            Self::During(y) => format!("för räkenskapsåret {} till {}", y.start, y.end),
            Self::On(day) => format!("den {day}"),
        }
    }
}

impl Report {
    fn is_balance(&self, concept: &str) -> bool {
        self.facts.iter().any(|f| f.concept == concept && f.start.is_none())
    }

    /// `Ok(None)` if the report does not have the number, and the reason if it cannot be used.
    fn number(&self, concept: &str, year: Year) -> Result<Option<Number>, &'static str> {
        let facts: Vec<&Fact> = self
            .facts
            .iter()
            .filter(|f| f.concept == concept && f.end == year.end && f.start.is_none_or(|s| s == year.start))
            .collect();
        let Some(best) = facts.iter().min_by_key(|f| f.step) else {
            return Ok(None);
        };
        if !matches!(best.unit.as_str(), "SEK" | "pure") {
            return Ok(None);
        }
        let mut also: Vec<Decimal> = Vec::new();
        for f in &facts {
            if (f.value - best.value).abs() >= f.step.max(Decimal::ONE) {
                return Err("numbers printed twice with different values");
            }
            if f.value != best.value && !also.contains(&f.value) {
                also.push(f.value);
            }
        }
        let has_name = |f: &&Fact| {
            self.lines[f.line - 1].split('|').next().is_some_and(|c| c.contains(char::is_alphabetic))
        };
        let named = facts.iter().any(has_name);
        // The same number often stands on more lines, such as cash and its total. Those lines show it just as well.
        let same =
            |f: &&Fact| f.value == best.value && f.end == year.end && f.value.abs() >= Decimal::ONE_THOUSAND;
        let twins = self.facts.iter().filter(same);
        let mut lines: Vec<usize> = facts.iter().copied().chain(twins).map(|f| f.line).collect();
        lines.sort_unstable();
        lines.dedup();
        Ok(Some(Number {
            named,
            value: best.value,
            step: best.step,
            also,
            lines,
            tag: format!("{concept}@{}", best.line),
        }))
    }
}
