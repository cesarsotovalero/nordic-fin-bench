//! Asks a model every question of a release and keeps the scored answers, one per line, as they come in.
//! A run that stops halfway goes on where it was.

use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

use anyhow::{Context, Result, ensure};
use clap::ValueEnum;
use futures::{StreamExt, TryStreamExt, stream};
use jiff::civil::Date;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::model::{Client, Settings, read_reply};
use crate::questions::{Question, Tasks};
use crate::report::{Report, load};
use crate::rules;
use crate::score::{Outcome, Reply, is_grounded, outcome};
use crate::search;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// The model reads the whole report.
    Full,
    /// The model reads the four passages that a word search finds.
    Search,
    /// No model. Looks up the name of the line and takes the number in the column of the year.
    Rules,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    Sv,
    En,
}

/// The first line of a results file. Two runs are comparable if the release and the number of reports are the same.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub model: String,
    pub mode: Mode,
    pub language: Language,
    pub release: String,
    pub reports: usize,
    pub started: Date,
    /// Version of this program, whose instructions and scoring were used.
    pub harness: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,
    /// Anything a reader should know, such as the quantisation of the model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    pub question: String,
    pub outcome: Outcome,
    pub grounded: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Decimal>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<usize>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub working: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub seconds: f64,
}

impl Run {
    /// The name of the results file, which is also the address of the run on the site.
    pub fn id(&self) -> String {
        let name =
            |text: String| text.to_lowercase().replace(|c: char| !c.is_ascii_alphanumeric() && c != '.', "-");
        let part = |v: serde_json::Value| v.as_str().unwrap_or_default().to_owned();
        let (mode, language) = (part(serde_json::json!(self.mode)), part(serde_json::json!(self.language)));
        format!("{}.{mode}.{language}", name(self.model.clone()))
    }
}

/// `client` is not needed for `Mode::Rules`.
pub async fn run(
    run: Run,
    folder: &Path,
    questions: &[Question],
    reports: &HashMap<String, Report>,
    client: Option<&Client>,
    parallel: usize,
) -> Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let path = folder.join(format!("{}.jsonl", run.id()));
    let done = resume(&path, &run)?;
    let tasks = Tasks::load()?;
    // One report at a time per worker, so that a server can keep its work on the report between questions.
    let mut groups: Vec<Vec<&Question>> = Vec::new();
    for q in questions.iter().filter(|q| !done.contains(&q.id)) {
        ensure!(
            reports.contains_key(&q.report),
            "{} is not in your data folder, import its file first",
            q.report
        );
        match groups.last_mut().filter(|g| g[0].report == q.report) {
            Some(group) => group.push(q),
            None => groups.push(vec![q]),
        }
    }
    let total = questions.len();
    let file = Mutex::new((OpenOptions::new().append(true).open(&path)?, done.len()));
    stream::iter(groups)
        .map(|group| {
            let (file, run, tasks) = (&file, &run, &tasks);
            async move {
                for q in group {
                    let answer = answer(run, tasks, q, &reports[&q.report], client).await?;
                    let mut guard = file.lock().expect("no thread panics while it writes");
                    let (file, count) = &mut *guard;
                    *count += 1;
                    tracing::info!("{count}/{total} {} {:?}", q.id, answer.outcome);
                    file.write_all(format!("{}\n", serde_json::to_string(&answer)?).as_bytes())?;
                }
                anyhow::Ok(())
            }
        })
        .buffer_unordered(parallel.max(1))
        .try_collect::<Vec<()>>()
        .await?;
    Ok(path)
}

/// Starts a results file, or returns the questions that an earlier start of the same run has answered.
fn resume(path: &Path, run: &Run) -> Result<HashSet<String>> {
    if !path.exists() {
        writeln!(File::create(path)?, "{}", serde_json::to_string(run)?)?;
        return Ok(HashSet::new());
    }
    let (before, answers) = read(path)?;
    let same = Run { started: run.started, note: run.note.clone(), ..before } == *run;
    ensure!(same, "{} is from a run with other settings, move it away first", path.display());
    Ok(answers.into_iter().map(|a| a.question).collect())
}

pub fn read(path: &Path) -> Result<(Run, Vec<Answer>)> {
    let mut lines: std::vec::IntoIter<serde_json::Value> = load(path)?.into_iter();
    let run = lines.next().with_context(|| format!("{} is empty", path.display()))?;
    let answers = lines.map(serde_json::from_value).collect::<serde_json::Result<_>>();
    Ok((
        serde_json::from_value(run)
            .with_context(|| format!("{} does not start with a run", path.display()))?,
        answers.with_context(|| format!("cannot read the answers in {}", path.display()))?,
    ))
}

async fn answer(
    run: &Run,
    tasks: &Tasks,
    q: &Question,
    report: &Report,
    client: Option<&Client>,
) -> Result<Answer> {
    let text = match run.language {
        Language::Sv => &q.sv,
        Language::En => &q.en,
    };
    let started = Instant::now();
    let (reply, working, input_tokens, output_tokens) = if run.mode == Mode::Rules {
        (Some(rules::answer(tasks, q, report)), String::new(), 0, 0)
    } else {
        let client = client.context("this run needs a model")?;
        let settings = Settings {
            model: &run.model,
            max_tokens: run.max_tokens.context("this run needs a limit on tokens")?,
            temperature: run.temperature,
        };
        let shown = if run.mode == Mode::Full { report.numbered() } else { search::passages(report, text) };
        let response =
            client.ask(settings, &shown, text).await.with_context(|| format!("no answer to {}", q.id))?;
        let (reply, working) = match read_reply(&response.text, &q.unit) {
            Ok((reply, working)) => (Some(reply), working),
            // The whole reply is kept, so that a reader can see why it has no answer.
            Err(e) => {
                tracing::debug!("{}: {e:#}", q.id);
                (None, response.text)
            }
        };
        (reply, working, response.input_tokens, response.output_tokens)
    };
    Ok(score(q, reply, working, input_tokens, output_tokens, started.elapsed().as_secs_f64()))
}

fn score(
    q: &Question,
    reply: Option<Reply>,
    working: String,
    input: u64,
    output: u64,
    seconds: f64,
) -> Answer {
    Answer {
        question: q.id.clone(),
        outcome: outcome(q, reply.as_ref()),
        grounded: reply.as_ref().is_some_and(|r| is_grounded(q, r)),
        value: reply.as_ref().and_then(|r| r.value),
        lines: reply.map(|r| r.lines).unwrap_or_default(),
        working,
        input_tokens: input,
        output_tokens: output,
        seconds: (seconds * 100.0).round() / 100.0,
    }
}

/// Scores the kept answers again, after a change to the scoring or the questions.
pub fn rescore(path: &Path, questions: &HashMap<&str, &Question>) -> Result<usize> {
    let (run, answers) = read(path)?;
    let mut text = serde_json::to_string(&run)? + "\n";
    let mut changed = 0;
    for a in answers {
        let q = questions
            .get(a.question.as_str())
            .with_context(|| format!("{} is not in the release", a.question))?;
        let readable = a.outcome != Outcome::Invalid;
        let reply = readable.then(|| Reply { value: a.value, lines: a.lines.clone() });
        let new = score(q, reply, a.working.clone(), a.input_tokens, a.output_tokens, a.seconds);
        changed += usize::from(new.outcome != a.outcome || new.grounded != a.grounded);
        text += &(serde_json::to_string(&new)? + "\n");
    }
    // Written next to the file first, so that a crash cannot lose answers that cost money.
    let draft = path.with_extension("draft");
    std::fs::write(&draft, text)?;
    std::fs::rename(&draft, path)?;
    Ok(changed)
}
