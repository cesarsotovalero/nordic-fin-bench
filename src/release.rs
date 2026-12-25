//! A release is a folder with everything that is published: the questions, the hashes of the reports they are about,
//! the results of each run and the verdicts of the people who checked the questions.

use std::collections::{BTreeMap, HashMap};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::questions::{LeftOut, Question, Tasks, Tier, order};
use crate::report::{Report, load, save};
use crate::run::{self, Answer, Run};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub name: String,
    pub created: Date,
    /// Version of `benchmark/tasks.toml` that the questions were written with.
    pub tasks: u32,
    /// How many of the reports, from the top, a normal run uses.
    pub core: usize,
    pub reports: Vec<Source>,
    pub left_out: BTreeMap<String, usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Source {
    pub id: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Right,
    Wrong,
    Unclear,
}

/// What a person said about a question after reading the report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Check {
    pub question: String,
    pub reviewer: String,
    pub verdict: Verdict,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

pub struct Release {
    pub folder: PathBuf,
    pub manifest: Manifest,
    pub questions: Vec<Question>,
}

/// Questions for a person to check, spread over the tiers. Everyone gets the same ones, so that people can be compared.
const AUDIT: [(Tier, usize); 3] = [(Tier::Read, 25), (Tier::Calculate, 15), (Tier::Decline, 10)];

impl Release {
    pub fn open(folder: &Path) -> Result<Self> {
        let path = folder.join("release.json");
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("there is no release in {}", folder.display()))?;
        Ok(Self {
            folder: folder.into(),
            manifest: serde_json::from_str(&text)
                .with_context(|| format!("cannot read {}", path.display()))?,
            questions: load(&folder.join("questions.jsonl"))?,
        })
    }

    /// Writes questions about every report that is fit for it, in an order that only depends on the reports.
    pub fn generate(folder: &Path, reports: &[Report], core: usize, created: Date) -> Result<Self> {
        ensure!(
            !folder.join("runs").exists(),
            "{} already has results. Questions that were answered must not change, so make a new release",
            folder.display()
        );
        let tasks = Tasks::load()?;
        let mut left_out = LeftOut::new();
        let mut sorted: Vec<&Report> = reports.iter().collect();
        sorted.sort_by_cached_key(|r| order(&r.id));
        let (mut sources, mut questions) = (Vec::new(), Vec::new());
        for report in sorted {
            let asked = tasks.ask(report, &mut left_out);
            if !asked.is_empty() {
                sources.push(Source { id: report.id.clone(), sha256: report.sha256.clone() });
                questions.extend(asked);
            }
        }
        ensure!(!questions.is_empty(), "none of the {} reports is fit for a question", reports.len());
        let manifest = Manifest {
            name: folder.file_name().context("the release needs a folder name")?.to_string_lossy().into(),
            created,
            tasks: tasks.version,
            core: core.min(sources.len()),
            reports: sources,
            left_out: left_out.into_iter().map(|(why, n)| (why.to_owned(), n)).collect(),
        };
        save(&folder.join("questions.jsonl"), &questions)?;
        std::fs::write(folder.join("release.json"), serde_json::to_string_pretty(&manifest)? + "\n")?;
        Ok(Self { folder: folder.into(), manifest, questions })
    }

    pub fn questions_of(&self, reports: usize) -> Vec<Question> {
        let first: Vec<&str> = self.manifest.reports.iter().take(reports).map(|s| s.id.as_str()).collect();
        self.questions.iter().filter(|q| first.contains(&q.report.as_str())).cloned().collect()
    }

    /// The local reports that this release is about. A report that differs from the one in the release is an error.
    pub fn local_reports(&self, reports: Vec<Report>) -> Result<HashMap<String, Report>> {
        let hashes: HashMap<&str, &str> =
            self.manifest.reports.iter().map(|s| (s.id.as_str(), s.sha256.as_str())).collect();
        let mut local = HashMap::new();
        for report in reports {
            if let Some(hash) = hashes.get(report.id.as_str()) {
                ensure!(report.sha256 == *hash, "{} is not the version that the release is about", report.id);
                local.insert(report.id.clone(), report);
            }
        }
        Ok(local)
    }

    pub fn runs(&self) -> Result<Vec<(Run, Vec<Answer>)>> {
        self.run_files()?.iter().map(|path| run::read(path)).collect()
    }

    pub fn run_files(&self) -> Result<Vec<PathBuf>> {
        let Ok(folder) = std::fs::read_dir(self.folder.join("runs")) else {
            return Ok(Vec::new());
        };
        let mut paths = folder.map(|f| Ok(f?.path())).collect::<Result<Vec<_>>>()?;
        paths.retain(|p| p.extension().is_some_and(|e| e == "jsonl"));
        paths.sort();
        Ok(paths)
    }

    pub fn audit_sample(&self) -> Vec<&str> {
        let mut sample: Vec<&Question> = Vec::new();
        for (tier, count) in AUDIT {
            let mut some: Vec<&Question> = self.questions.iter().filter(|q| q.tier == tier).collect();
            some.sort_by_cached_key(|q| order(&format!("audit {}", q.id)));
            sample.extend(some.into_iter().take(count));
        }
        sample.into_iter().map(|q| q.id.as_str()).collect()
    }

    /// The last verdict of each reviewer on each question.
    pub fn checks(&self) -> Result<Vec<Check>> {
        let path = self.folder.join("audit.jsonl");
        if !path.exists() {
            return Ok(Vec::new());
        }
        let mut last: BTreeMap<(String, String), Check> = BTreeMap::new();
        for check in load::<Check>(&path)? {
            last.insert((check.question.clone(), check.reviewer.clone()), check);
        }
        Ok(last.into_values().collect())
    }

    pub fn add_check(&self, check: &Check) -> Result<()> {
        ensure!(
            self.audit_sample().contains(&check.question.as_str()),
            "{} is not up for checking",
            check.question
        );
        ensure!(!check.reviewer.trim().is_empty(), "a check needs the name of the reviewer");
        ensure!(check.reviewer.len() <= 100 && check.note.len() <= 2000, "the name or the note is too long");
        let mut file = OpenOptions::new().create(true).append(true).open(self.folder.join("audit.jsonl"))?;
        Ok(file.write_all(format!("{}\n", serde_json::to_string(check)?).as_bytes())?)
    }
}
