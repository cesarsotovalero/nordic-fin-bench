//! The baseline without a model: finds the line by its name and takes the number in the column of the year.
//! A model that cannot beat this does not earn its cost. It is told which task a question is about, so it never
//! has to understand the wording.

use rust_decimal::Decimal;

use crate::questions::{Kind, Question, Tasks};
use crate::report::Report;
use crate::score::Reply;

pub fn answer(tasks: &Tasks, question: &Question, report: &Report) -> Reply {
    find(tasks, question, report).unwrap_or_default()
}

fn find(tasks: &Tasks, question: &Question, report: &Report) -> Option<Reply> {
    let read = |id: &str, column| {
        let labels = &tasks.line(id)?.labels;
        labels.iter().find_map(|label| look_up(report, label, column))
    };
    // The id ends with the last day of the year that is asked about.
    let column = usize::from(!question.id.ends_with(&report.year.end.to_string()));
    if tasks.line(&question.task).is_some() {
        let (value, line) = read(&question.task, column)?;
        return Some(Reply { value: Some(value), lines: vec![line] });
    }
    let ratio = tasks.ratios.iter().find(|r| r.id == question.task)?;
    let (top, first) = read(&ratio.top, 0)?;
    let (bottom, second) = match &ratio.bottom {
        Some(bottom) => read(bottom, 0)?,
        None => read(&ratio.top, 1)?,
    };
    let top = if tasks.line(&ratio.top)?.cost { top.abs() } else { top };
    let quotient = top.checked_div(bottom);
    let value = match ratio.kind {
        Kind::Percent => quotient? * Decimal::ONE_HUNDRED,
        Kind::Times => quotient?,
        Kind::Growth => (quotient? - Decimal::ONE) * Decimal::ONE_HUNDRED,
        Kind::Change => top - bottom,
    };
    Some(Reply { value: Some(value.round_dp(2)), lines: vec![first, second] })
}

/// The number in this column of the last line with the label. The last one, because the overview at the start of
/// a report is often in thousands and the statements come after it.
fn look_up(report: &Report, label: &str, column: usize) -> Option<(Decimal, usize)> {
    let label = label.to_lowercase();
    report.lines.iter().enumerate().rev().find_map(|(i, line)| {
        let mut cells = line.split('|').map(str::trim);
        if cells.next()?.to_lowercase() != label {
            return None;
        }
        let cells: Vec<&str> = cells.filter(|c| !c.is_empty()).collect();
        // With three filled cells, the first is the number of a note.
        let numbers = if cells.len() > 2 { &cells[cells.len() - 2..] } else { &cells[..] };
        Some((number(numbers.get(column)?)?, i + 1))
    })
}

fn number(text: &str) -> Option<Decimal> {
    let plain: String = text
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            '−' | '–' => '-',
            ',' => '.',
            c => c,
        })
        .collect();
    plain.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::Year;

    #[test]
    fn reads_the_last_line_with_the_label_and_skips_the_note() {
        let day = "2025-12-31".parse().unwrap();
        let lines =
            ["Personalkostnader | 9 | 8", "Personalkostnader | 2 | −1 692 864 | -1 778 303", "Kassa | 5"];
        let report = Report {
            id: String::new(),
            sha256: String::new(),
            year: Year { start: day, end: day },
            previous: None,
            lines: lines.map(str::to_owned).to_vec(),
            facts: vec![],
        };
        assert_eq!(look_up(&report, "personalkostnader", 0), Some((Decimal::from(-1_692_864), 2)));
        assert_eq!(look_up(&report, "personalkostnader", 1), Some((Decimal::from(-1_778_303), 2)));
        assert_eq!(look_up(&report, "Kassa", 1), None);
    }
}
