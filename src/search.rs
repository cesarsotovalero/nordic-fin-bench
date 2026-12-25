//! Picks the passages of a report that share the most telling words with a question (BM25).
//! This stands in for the search step of a retrieval pipeline.

use std::collections::{HashMap, HashSet};

use crate::report::Report;

const PASSAGE: usize = 15;
const PASSAGES: usize = 4;

/// The best passages in the order of the report, with their line numbers.
pub fn passages(report: &Report, question: &str) -> String {
    let count = report.lines.len();
    let starts: Vec<usize> = (0..count).step_by(PASSAGE).collect();
    let texts: Vec<Vec<String>> =
        starts.iter().map(|s| words(&report.lines[*s..(s + PASSAGE).min(count)].join(" "))).collect();
    let mut order: Vec<(usize, f64)> = bm25(&texts, &words(question)).into_iter().enumerate().collect();
    order.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut best: Vec<usize> = order.into_iter().take(PASSAGES).map(|(i, _)| starts[i]).collect();
    best.sort_unstable();
    best.into_iter()
        .map(|s| report.passage(s + 1..=(s + PASSAGE).min(count)))
        .collect::<Vec<_>>()
        .join("...\n")
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() > 1)
        .map(str::to_owned)
        .collect()
}

fn bm25(texts: &[Vec<String>], query: &[String]) -> Vec<f64> {
    const K: f64 = 1.2;
    const B: f64 = 0.75;
    let average = texts.iter().map(Vec::len).sum::<usize>() as f64 / texts.len().max(1) as f64;
    let counts: Vec<HashMap<&str, f64>> = texts
        .iter()
        .map(|t| {
            let mut count = HashMap::new();
            for word in t {
                *count.entry(word.as_str()).or_insert(0.0) += 1.0;
            }
            count
        })
        .collect();
    let mut scores = vec![0.0; texts.len()];
    for word in query.iter().collect::<HashSet<_>>() {
        let found = counts.iter().filter(|c| c.contains_key(word.as_str())).count() as f64;
        let rarity = (1.0 + (texts.len() as f64 - found + 0.5) / (found + 0.5)).ln();
        for ((score, count), text) in scores.iter_mut().zip(&counts).zip(texts) {
            let n = count.get(word.as_str()).copied().unwrap_or(0.0);
            *score += rarity * n * (K + 1.0) / (n + K * (1.0 - B + B * text.len() as f64 / average));
        }
    }
    scores
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::Year;

    #[test]
    fn finds_the_passage_and_keeps_line_numbers() {
        let mut lines: Vec<String> = (1..=150).map(|n| format!("rad {n} om något annat")).collect();
        lines[121] = "Kundfordringar | 387 844".into();
        let day = "2025-12-31".parse().unwrap();
        let year = Year { start: day, end: day };
        let report =
            Report { id: String::new(), sha256: String::new(), year, previous: None, lines, facts: vec![] };
        let text = passages(&report, "Ange bolagets kundfordringar den 2025-12-31.");
        assert!(text.contains("[122] Kundfordringar | 387 844\n"));
        assert_eq!(text.lines().filter(|l| l.starts_with('[')).count(), PASSAGE * PASSAGES);
    }
}
