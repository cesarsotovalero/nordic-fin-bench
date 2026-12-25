//! The annual reports that questions are asked about, read from the open data of Bolagsverket,
//! the Swedish companies registration office: a zip file per week, with a zip file per company in it.
//! Source: <https://vardefulla-datamangder.bolagsverket.se/arsredovisningar/>

use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Cursor, Read, Write};
use std::path::Path;

use anyhow::{Context, Result, ensure};
use jiff::ToSpan;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zip::ZipArchive;

use crate::page::{self, Fact};

/// Far above any real report, and low enough to survive a broken file.
const MAX_BYTES: u64 = 100 << 20;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Report {
    /// Country, organisation number and last day of the fiscal year, as in `SE-5590000000-2025-12-31`.
    pub id: String,
    /// Hash of the filed page, so that two people know they read the same report.
    pub sha256: String,
    pub year: Year,
    pub previous: Option<Year>,
    pub lines: Vec<String>,
    pub facts: Vec<Fact>,
}

/// A fiscal year. Many Swedish companies do not follow the calendar.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Year {
    pub start: Date,
    pub end: Date,
}

impl Year {
    /// Growth and comparisons only make sense between years of about the same length.
    pub fn is_full(&self) -> bool {
        let days = self.start.until(self.end).map_or(0, |s| s.get_days());
        (350..=380).contains(&days)
    }
}

impl Report {
    /// Reads one filed page. `None` if it has no numbers for the fiscal year, as in an auditor's report.
    pub fn read(id: String, end: Date, page: &[u8]) -> Result<Option<Self>> {
        let read = page::read(&page::parse(page)?);
        let longest = |end: Date| {
            let starts = read.facts.iter().filter(|f| f.end == end).filter_map(|f| f.start);
            starts.min().map(|start| Year { start, end })
        };
        let Some(year) = longest(end) else {
            return Ok(None);
        };
        Ok(Some(Self {
            id,
            sha256: hex(&Sha256::digest(page)),
            year,
            previous: year.start.checked_sub(1.day()).ok().and_then(longest),
            lines: read.lines,
            facts: read.facts,
        }))
    }

    /// The report as a model sees it, with a number before each line.
    pub fn numbered(&self) -> String {
        self.passage(1..=self.lines.len())
    }

    pub fn passage(&self, lines: impl Iterator<Item = usize>) -> String {
        lines.map(|n| format!("[{n}] {}\n", self.lines[n - 1])).collect()
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Reads a weekly file. Reports that cannot be read are returned as errors with their name.
pub fn read_weekly(file: File) -> Result<Vec<Result<Report>>> {
    let mut weekly = ZipArchive::new(BufReader::new(file)).context("not a zip file")?;
    let mut reports = Vec::new();
    for index in 0..weekly.len() {
        let mut entry = weekly.by_index(index)?;
        let name = entry.name()?.into_owned();
        let report = read_all(&mut entry)
            .and_then(|bytes| read_package(&name, bytes))
            .with_context(|| format!("cannot read {name}"));
        reports.extend(report.transpose());
    }
    Ok(reports)
}

fn read_all(entry: &mut impl Read) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    entry.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= MAX_BYTES, "the file is too large");
    Ok(bytes)
}

/// `name` is the organisation number and the last day of the fiscal year, as in `5590000000_2025-12-31.zip`.
fn read_package(name: &str, bytes: Vec<u8>) -> Result<Option<Report>> {
    let (number, end) = name
        .strip_suffix(".zip")
        .and_then(|n| n.split_once('_'))
        .filter(|(n, _)| n.len() == 10 && n.bytes().all(|b| b.is_ascii_digit()))
        .context("the package is not named after a company and a year")?;
    let end: Date = end.parse()?;
    // Limited companies only. Numbers of other forms can be the identity number of a person.
    if !number.starts_with('5') {
        return Ok(None);
    }
    let mut package = ZipArchive::new(Cursor::new(bytes))?;
    for index in 0..package.len() {
        let mut entry = package.by_index(index)?;
        if !entry.name()?.ends_with(".xhtml") {
            continue;
        }
        let page = read_all(&mut entry)?;
        if let Some(report) = Report::read(format!("SE-{number}-{end}"), end, &page)? {
            return Ok(Some(report));
        }
    }
    Ok(None)
}

/// One JSON document per line.
pub fn load<T: for<'a> Deserialize<'a>>(path: &Path) -> Result<Vec<T>> {
    let file = File::open(path).with_context(|| format!("cannot open {}", path.display()))?;
    BufReader::new(file)
        .lines()
        .enumerate()
        .map(|(i, line)| {
            serde_json::from_str(&line?).with_context(|| format!("{} line {}", path.display(), i + 1))
        })
        .collect()
}

pub fn save<T: Serialize>(path: &Path, items: &[T]) -> Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut file =
        BufWriter::new(File::create(path).with_context(|| format!("cannot write {}", path.display()))?);
    for item in items {
        serde_json::to_writer(&mut file, item)?;
        file.write_all(b"\n")?;
    }
    Ok(file.flush()?)
}
