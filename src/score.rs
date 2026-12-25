//! Compares an answer with the tagged number. Plain code, no model judges another model.

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::questions::{Question, Tier};

/// What a model gave back.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Reply {
    /// `None` if the model said that the report does not have the answer.
    pub value: Option<Decimal>,
    /// The lines it says the numbers are on.
    pub lines: Vec<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// The right number, or rightly no number.
    Correct,
    /// The report has the answer and the model said it does not.
    Missed,
    /// No reply that can be read.
    Invalid,
    /// The digits are right and the size is not, such as thousands read as kronor.
    WrongScale,
    /// The amount is right and the sign is not.
    WrongSign,
    /// The number for the other year.
    WrongYear,
    /// Another wrong number.
    WrongNumber,
    /// A number for something that the report does not have.
    Invented,
}

impl Outcome {
    /// An answer that would mislead someone, unlike a missing one.
    pub fn misleads(self) -> bool {
        !matches!(self, Self::Correct | Self::Missed | Self::Invalid)
    }

    /// One point for a right answer, minus one for a misleading one. No answer is worth zero.
    pub fn points(self) -> i64 {
        match self {
            Self::Correct => 1,
            _ if self.misleads() => -1,
            _ => 0,
        }
    }
}

pub fn outcome(question: &Question, reply: Option<&Reply>) -> Outcome {
    let Some(reply) = reply else {
        return Outcome::Invalid;
    };
    let (answer, given) = match (question.answer, reply.value) {
        (None, None) => return Outcome::Correct,
        (None, Some(_)) => return Outcome::Invented,
        (Some(_), None) => return Outcome::Missed,
        (Some(answer), Some(given)) => (answer, given),
    };
    let size = |n: Decimal| if question.ignore_sign { n.abs() } else { n };
    let near = |target: Decimal, given: Decimal| (size(given) - size(target)).abs() <= question.tolerance;
    let right = |given: Decimal| near(answer, given) || question.also.iter().any(|a| near(*a, given));

    if right(given) {
        return Outcome::Correct;
    }
    if right(-given) {
        return Outcome::WrongSign;
    }
    if question.other_year.is_some_and(|other| near(other, given)) {
        return Outcome::WrongYear;
    }
    let factors: &[i64] = if question.unit == "%" { &[100] } else { &[1_000, 1_000_000] };
    let rescaled = factors.iter().any(|f| {
        let factor = Decimal::from(*f);
        given.checked_mul(factor).is_some_and(|n| right(n) || right(-n)) || right(given / factor)
    });
    if rescaled && !given.is_zero() { Outcome::WrongScale } else { Outcome::WrongNumber }
}

/// Whether the lines a model points to show every number that is needed. Pointing at half the report does not count.
pub fn is_grounded(question: &Question, reply: &Reply) -> bool {
    question.tier != Tier::Decline
        && reply.lines.len() <= 3 * question.evidence.len()
        && question.evidence.iter().all(|places| places.iter().any(|line| reply.lines.contains(line)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn question(unit: &str, answer: Option<&str>) -> Question {
        Question {
            id: "r/t".into(),
            report: "r".into(),
            tier: if answer.is_some() { Tier::Read } else { Tier::Decline },
            task: "t".into(),
            en: String::new(),
            sv: String::new(),
            unit: unit.into(),
            answer: answer.map(|a| a.parse().unwrap()),
            also: vec![],
            tolerance: Decimal::ZERO,
            other_year: None,
            ignore_sign: false,
            evidence: vec![vec![4, 9]],
            facts: vec![],
        }
    }

    fn check(question: &Question, given: &str) -> Outcome {
        let value = Some(given.parse().unwrap());
        outcome(question, Some(&Reply { value, lines: vec![] }))
    }

    #[test]
    fn names_each_way_to_be_wrong() {
        let q = Question {
            also: vec![1_235_000.into()],
            other_year: Some(999_111.into()),
            ..question("SEK", Some("1234567"))
        };
        for (given, expected) in [
            ("1234567", Outcome::Correct),
            ("1234567.0", Outcome::Correct),
            ("1235000", Outcome::Correct),
            ("1234000", Outcome::WrongNumber),
            ("-1234567", Outcome::WrongSign),
            ("999111", Outcome::WrongYear),
            ("1234.567", Outcome::WrongScale),
            ("1235", Outcome::WrongScale),
            ("1234567000", Outcome::WrongScale),
            ("0", Outcome::WrongNumber),
        ] {
            assert_eq!(check(&q, given), expected, "{given}");
        }
        assert_eq!(outcome(&q, Some(&Reply::default())), Outcome::Missed);
        assert_eq!(outcome(&q, None), Outcome::Invalid);
    }

    #[test]
    fn percentages_have_a_margin_and_a_cost_has_no_sign() {
        let margin = Question { tolerance: Decimal::new(1, 1), ..question("%", Some("12.3")) };
        assert_eq!(check(&margin, "12.4"), Outcome::Correct);
        assert_eq!(check(&margin, "12.41"), Outcome::WrongNumber);
        assert_eq!(check(&margin, "0.123"), Outcome::WrongScale);
        let cost = Question { ignore_sign: true, ..question("SEK", Some("500")) };
        assert_eq!(check(&cost, "-500"), Outcome::Correct);
    }

    #[test]
    fn a_number_that_is_not_in_the_report_is_invented_even_if_it_is_zero() {
        let q = question("SEK", None);
        assert_eq!(check(&q, "0"), Outcome::Invented);
        assert_eq!(outcome(&q, Some(&Reply::default())), Outcome::Correct);
        assert_eq!(Outcome::Invented.points(), -1);
    }

    #[test]
    fn grounded_means_every_number_and_few_lines() {
        let mut q = question("SEK", Some("5"));
        q.evidence.push(vec![12]);
        let cites = |lines: &[usize]| is_grounded(&q, &Reply { value: None, lines: lines.to_vec() });
        assert!(cites(&[9, 12]));
        assert!(!cites(&[9]));
        assert!(!cites(&[1, 2, 3, 4, 5, 6, 12]));
    }
}
