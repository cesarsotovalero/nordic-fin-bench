use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::Write;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use clap::{Args, Parser, Subcommand, ValueEnum};
use jiff::ZonedDateTime;
use tracing_subscriber::EnvFilter;

use nordic_fin_bench::model::Client;
use nordic_fin_bench::questions::{Question, Tier};
use nordic_fin_bench::release::Release;
use nordic_fin_bench::report::{Report, load, read_weekly, save};
use nordic_fin_bench::run::{self, Language, Mode, Run};
use nordic_fin_bench::site::Site;

/// A benchmark for financial document AI on Nordic annual reports.
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// Folder for the text of the reports. It stays on your computer.
    #[arg(long, env = "NORDIC_FIN_BENCH_DATA", default_value = "data", global = true)]
    data: PathBuf,
    /// Folder of the release: its questions, results and checks.
    #[arg(long, env = "NORDIC_FIN_BENCH_RELEASE", default_value = "releases/2026.1", global = true)]
    release: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Read weekly files with annual reports that you downloaded.
    ///
    /// Get them at https://vardefulla-datamangder.bolagsverket.se/arsredovisningar/
    Import {
        #[arg(required = true)]
        files: Vec<PathBuf>,
    },
    /// Write the questions of a new release from the imported reports.
    Generate {
        /// How many reports a normal run uses.
        #[arg(long, default_value_t = 20)]
        core: usize,
    },
    /// Ask a model the questions and score its answers.
    Run(RunArgs),
    /// Score the kept answers again, after a change to the scoring.
    Rescore,
    /// Print the leaderboard.
    Board {
        /// As a Markdown table.
        #[arg(long)]
        markdown: bool,
    },
    /// Open the web interface.
    Serve {
        #[arg(long, env = "NORDIC_FIN_BENCH_LISTEN", default_value = "127.0.0.1:8080")]
        listen: SocketAddr,
        #[arg(long, env = "NORDIC_FIN_BENCH_WEB", default_value = "web/dist")]
        web: PathBuf,
    },
    /// Write the web interface as plain files, without the text of the reports.
    Export {
        #[arg(long, default_value = "web/dist")]
        web: PathBuf,
        #[arg(long, default_value = "site")]
        to: PathBuf,
    },
}

#[derive(Args)]
struct RunArgs {
    /// Name of the model, as its provider writes it. Not needed with `--mode rules`.
    #[arg(long, required_if_eq_any([("mode", "full"), ("mode", "search")]))]
    model: Option<String>,
    #[arg(long, value_enum, default_value_t = Mode::Full)]
    mode: Mode,
    /// Language of the questions. The reports are in Swedish.
    #[arg(long, value_enum, default_value_t = Language::Sv)]
    language: Language,
    #[arg(long, value_enum, default_value_t = Provider::Openai)]
    provider: Provider,
    /// Address of a server with an OpenAI-compatible API.
    #[arg(long, env = "OPENAI_BASE_URL", default_value = "https://api.openai.com/v1")]
    base_url: String,
    #[arg(long, env = "OPENAI_API_KEY", hide_env_values = true)]
    api_key: Option<String>,
    /// Use this many reports instead of the core of the release.
    #[arg(long)]
    reports: Option<usize>,
    /// Limit per answer, with the thinking of the model.
    #[arg(long, default_value_t = 2048)]
    max_tokens: u32,
    #[arg(long)]
    temperature: Option<f64>,
    /// Reports to work on at the same time.
    #[arg(long, default_value_t = 1)]
    parallel: usize,
    /// Shown with the results, such as the quantisation of the model.
    #[arg(long)]
    note: Option<String>,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum Provider {
    Openai,
    Anthropic,
}

#[tokio::main]
async fn main() -> Result<()> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    tracing_subscriber::fmt().with_env_filter(filter).with_writer(std::io::stderr).init();
    let cli = Cli::parse();
    let library = cli.data.join("reports.jsonl");
    match cli.command {
        Command::Import { files } => import(&library, &files),
        Command::Generate { core } => {
            let release = Release::generate(
                &cli.release,
                &load::<Report>(&library)?,
                core,
                ZonedDateTime::now().date(),
            )?;
            println!(
                "{} questions about {} reports in {}",
                release.questions.len(),
                release.manifest.reports.len(),
                cli.release.display()
            );
            for (why, count) in &release.manifest.left_out {
                println!("Left out: {count} {why}");
            }
            Ok(())
        }
        Command::Run(args) => ask(&Release::open(&cli.release)?, &library, args).await,
        Command::Rescore => {
            let release = Release::open(&cli.release)?;
            let questions: HashMap<&str, &Question> =
                release.questions.iter().map(|q| (q.id.as_str(), q)).collect();
            for path in release.run_files()? {
                println!("{}: {} changed", path.display(), run::rescore(&path, &questions)?);
            }
            Ok(())
        }
        Command::Board { markdown } => {
            let site = Site { release: Release::open(&cli.release)?, reports: HashMap::new() };
            // A closed pipe, as with `| head`, is not a failure.
            let _ = std::io::stdout().write_all(board(&site, markdown)?.as_bytes());
            Ok(())
        }
        Command::Serve { listen, web } => {
            let release = Release::open(&cli.release)?;
            let reports =
                if library.exists() { release.local_reports(load(&library)?)? } else { HashMap::new() };
            let listener = tokio::net::TcpListener::bind(listen)
                .await
                .with_context(|| format!("cannot use {listen}"))?;
            println!("Open http://{}", listener.local_addr()?);
            let stop = async { tokio::signal::ctrl_c().await.unwrap_or_default() };
            let app = Site { release, reports }.router(web);
            Ok(axum::serve(listener, app).with_graceful_shutdown(stop).await?)
        }
        Command::Export { web, to } => {
            let pages =
                Site { release: Release::open(&cli.release)?, reports: HashMap::new() }.export(&web, &to)?;
            println!("{pages} files and the interface in {}", to.display());
            Ok(())
        }
    }
}

fn import(library: &Path, files: &[PathBuf]) -> Result<()> {
    let known: Vec<Report> = if library.exists() { load(library)? } else { Vec::new() };
    let mut reports: BTreeMap<String, Report> = known.into_iter().map(|r| (r.id.clone(), r)).collect();
    for path in files {
        let file = File::open(path).with_context(|| format!("cannot open {}", path.display()))?;
        for report in read_weekly(file)? {
            match report {
                Ok(r) => _ = reports.insert(r.id.clone(), r),
                Err(e) => tracing::warn!("{e:#}"),
            }
        }
    }
    let reports: Vec<Report> = reports.into_values().collect();
    save(library, &reports)?;
    println!("{} reports in {}", reports.len(), library.display());
    Ok(())
}

async fn ask(release: &Release, library: &Path, args: RunArgs) -> Result<()> {
    let reports = args.reports.unwrap_or(release.manifest.core);
    ensure!(reports > 0, "a run needs at least one report");
    let rules = args.mode == Mode::Rules;
    let run = Run {
        model: if rules { "Rules, no model".into() } else { args.model.context("a run needs a model")? },
        mode: args.mode,
        language: args.language,
        release: release.manifest.name.clone(),
        reports: reports.min(release.manifest.reports.len()),
        started: ZonedDateTime::now().date(),
        harness: env!("CARGO_PKG_VERSION").into(),
        max_tokens: (!rules).then_some(args.max_tokens),
        temperature: args.temperature,
        note: args.note,
    };
    let client = match (rules, args.provider) {
        (true, _) => None,
        (_, Provider::Openai) => Some(Client::openai(&args.base_url, args.api_key)?),
        (_, Provider::Anthropic) => Some(Client::anthropic()?),
    };
    let texts = release.local_reports(load(library)?)?;
    let questions = release.questions_of(run.reports);
    let folder = release.folder.join("runs");
    let path = run::run(run, &folder, &questions, &texts, client.as_ref(), args.parallel).await?;
    println!("Results in {}", path.display());
    Ok(())
}

fn board(site: &Site, markdown: bool) -> Result<String> {
    let mut text = if markdown {
        "| Model | Reads | Questions in | Score | Read | Calculate | Decline | Misleading | Grounded |\n\
         | --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |\n"
            .to_owned()
    } else {
        format!(
            "{:32} {:7} {:3} {:>18} {:>6} {:>6} {:>8} {:>11} {:>9}\n",
            "model", "mode", "in", "score (95% range)", "read", "calc", "decline", "misleading", "grounded"
        )
    };
    for row in site.board()? {
        let right = |tier| row.right.get(&tier).copied().unwrap_or(0.0);
        let mode = row.run.mode.to_possible_value().map_or_else(String::new, |v| v.get_name().to_owned());
        let language =
            row.run.language.to_possible_value().map_or_else(String::new, |v| v.get_name().to_owned());
        // Halves go up, as in the web interface. `{:.0}` would write 50.5 as 50.
        let whole = |n: f64| (n + 0.5).floor();
        let numbers =
            [right(Tier::Read), right(Tier::Calculate), right(Tier::Decline), row.misleading, row.grounded]
                .map(whole);
        let score = format!("{} ({} to {})", whole(row.score), whole(row.range[0]), whole(row.range[1]))
            .replace('-', "−");
        let unfinished = if row.answered < row.questions { "*" } else { "" };
        let model = format!("{}{unfinished}", row.run.model);
        text += &if markdown {
            let reads = match row.run.mode {
                Mode::Full => "Whole report",
                Mode::Search => "Four passages",
                Mode::Rules => "Labels only",
            };
            let language = if row.run.language == Language::Sv { "Swedish" } else { "English" };
            let mut cells = numbers.map(|n| format!("{n}%"));
            if row.run.mode == Mode::Rules {
                // It is told which questions have no answer.
                cells[2] = "n/a".into();
            }
            let cells = cells.join(" | ");
            format!("| {model} | {reads} | {language} | {score} | {cells} |\n")
        } else {
            let [read, calculate, decline, misleading, grounded] = numbers;
            format!(
                "{model:32} {mode:7} {language:3} {score:>18} {read:>5}% {calculate:>5}% {decline:>7}% \
                 {misleading:>10}% {grounded:>8}%\n"
            )
        };
    }
    Ok(text)
}
