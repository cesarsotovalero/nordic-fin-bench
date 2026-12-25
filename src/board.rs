//! Turns the answers of a run into the numbers on the leaderboard.

use std::collections::{BTreeMap, HashMap};

use serde::Serialize;

use crate::questions::{Question, Tier};
use crate::run::{Answer, Mode, Run};
use crate::score::Outcome;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Row {
    pub id: String,
    #[serde(flatten)]
    pub run: Run,
    pub answered: usize,
    /// Questions in the reports that the run is about. A run that is not finished has fewer answers.
    pub questions: usize,
    /// Points per 100 questions: one for a right answer, minus one for a misleading one, zero for none.
    pub score: f64,
    /// The range that holds the score in 95% of resamples of the reports.
    pub range: [f64; 2],
    pub outcomes: BTreeMap<Outcome, usize>,
    /// Share of right answers per tier, in percent.
    pub right: BTreeMap<Tier, f64>,
    /// Share of right numbers for which the model pointed to the right lines, in percent.
    pub grounded: f64,
    pub misleading: f64,
    pub input_tokens: f64,
    pub output_tokens: f64,
    pub seconds: f64,
}

pub fn row(run: Run, answers: &[Answer], questions: &HashMap<&str, &Question>, expected: usize) -> Row {
    let known: Vec<(&Answer, &Question)> =
        answers.iter().filter_map(|a| Some((a, *questions.get(a.question.as_str())?))).collect();
    let mut outcomes = BTreeMap::new();
    let mut tiers: BTreeMap<Tier, (usize, usize)> = BTreeMap::new();
    let mut reports: BTreeMap<&str, (i64, i64)> = BTreeMap::new();
    let (mut numbers, mut grounded) = (0, 0);
    for (a, q) in &known {
        *outcomes.entry(a.outcome).or_insert(0) += 1;
        let right = a.outcome == Outcome::Correct;
        let tier = tiers.entry(q.tier).or_default();
        *tier = (tier.0 + usize::from(right), tier.1 + 1);
        let report = reports.entry(&q.report).or_default();
        *report = (report.0 + a.outcome.points(), report.1 + 1);
        if right && q.tier != Tier::Decline {
            numbers += 1;
            grounded += usize::from(a.grounded);
        }
    }
    let reports: Vec<(i64, i64)> = reports.into_values().collect();
    let mean =
        |of: fn(&Answer) -> f64| known.iter().map(|(a, _)| of(a)).sum::<f64>() / known.len().max(1) as f64;
    Row {
        id: run.id(),
        answered: known.len(),
        questions: expected,
        score: score(reports.iter()),
        range: range(&reports),
        right: tiers.into_iter().map(|(tier, (n, of))| (tier, percent(n, of))).collect(),
        grounded: percent(grounded, numbers),
        misleading: percent(known.iter().filter(|(a, _)| a.outcome.misleads()).count(), known.len()),
        input_tokens: mean(|a| a.input_tokens as f64),
        output_tokens: mean(|a| a.output_tokens as f64),
        seconds: mean(|a| a.seconds),
        outcomes,
        run,
    }
}

fn percent(part: usize, whole: usize) -> f64 {
    100.0 * part as f64 / whole.max(1) as f64
}

fn score<'a>(reports: impl Iterator<Item = &'a (i64, i64)>) -> f64 {
    let (points, count) = reports.fold((0, 0), |sum, r| (sum.0 + r.0, sum.1 + r.1));
    100.0 * points as f64 / count.max(1) as f64
}

/// Draws whole reports with replacement, because questions about one report tend to go wrong together.
fn range(reports: &[(i64, i64)]) -> [f64; 2] {
    const DRAWS: usize = 2000;
    if reports.is_empty() {
        return [0.0, 0.0];
    }
    // SplitMix64 with a fixed seed, so that the published range can be computed again.
    let mut state = 20_261_225_u64;
    let mut next = || {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (state ^ (state >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % reports.len() as u64) as usize
    };
    let mut scores: Vec<f64> = (0..DRAWS)
        .map(|_| score((0..reports.len()).map(|_| &reports[next()]).collect::<Vec<_>>().into_iter()))
        .collect();
    scores.sort_by(f64::total_cmp);
    [scores[DRAWS / 40], scores[DRAWS - 1 - DRAWS / 40]]
}

/// The best score first, then unfinished runs, and the reference last.
pub fn sort(rows: &mut [Row]) {
    rows.sort_by(|a, b| {
        let last = |r: &Row| (r.run.mode == Mode::Rules, r.answered < r.questions);
        last(a).cmp(&last(b)).then(b.score.total_cmp(&a.score)).then(a.id.cmp(&b.id))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_range_holds_the_score_and_narrows_with_more_reports() {
        let some: Vec<(i64, i64)> = (0..10).map(|i| (i % 5, 5)).collect();
        let many: Vec<(i64, i64)> = (0..1000).map(|i| (i % 5, 5)).collect();
        let (wide, narrow) = (range(&some), range(&many));
        for r in [wide, narrow] {
            assert!(r[0] < 40.0 && 40.0 < r[1], "{r:?}");
        }
        assert!(narrow[1] - narrow[0] < (wide[1] - wide[0]) / 5.0);
        assert_eq!(range(&[(5, 5), (5, 5)]), [100.0, 100.0]);
    }
}
