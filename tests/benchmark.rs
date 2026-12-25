//! Follows a made-up report through the whole benchmark: weekly file, questions, runs, scores, site.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Cursor, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::routing::post;
use axum::{Json, Router};
use http_body_util::BodyExt;
use rust_decimal::Decimal;
use serde_json::{Value, json};
use tower::ServiceExt;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use nordic_fin_bench::model::Client;
use nordic_fin_bench::questions::{LeftOut, Question, Tasks, Tier};
use nordic_fin_bench::release::Release;
use nordic_fin_bench::report::{Report, read_weekly};
use nordic_fin_bench::run::{self, Language, Mode, Run};
use nordic_fin_bench::score::Outcome;
use nordic_fin_bench::site::Site;

const PAGE: &str = include_str!("fixtures/exempel-ab-2025.xhtml");

fn report(page: &str) -> Report {
    let end = "2025-12-31".parse().unwrap();
    Report::read("SE-5590000000-2025-12-31".into(), end, page.as_bytes()).unwrap().unwrap()
}

fn folder(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn release(name: &str) -> (Release, HashMap<String, Report>) {
    let reports = vec![report(PAGE)];
    let release =
        Release::generate(&folder(name).join("test"), &reports, 20, "2026-01-01".parse().unwrap()).unwrap();
    let local = release.local_reports(reports).unwrap();
    (release, local)
}

fn settings(model: &str, mode: Mode) -> Run {
    Run {
        model: model.into(),
        mode,
        language: Language::Sv,
        release: "test".into(),
        reports: 1,
        started: "2026-01-01".parse().unwrap(),
        harness: "0".into(),
        max_tokens: Some(100),
        temperature: None,
        note: None,
    }
}

/// Every question there is about a report, before some are picked.
fn all_questions(page: &str) -> (Vec<Question>, LeftOut) {
    let mut tasks = Tasks::load().unwrap();
    (tasks.per_report.read, tasks.per_report.calculate, tasks.per_report.decline) = (99, 99, 99);
    let mut left_out = LeftOut::new();
    (tasks.ask(&report(page), &mut left_out), left_out)
}

#[test]
fn reads_a_weekly_file() {
    let zip = |files: &[(&str, &[u8])]| {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in files {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap().into_inner()
    };
    let company =
        zip(&[("revisionsberattelse.xhtml", b"<html/>"), ("arsredovisning.xhtml", PAGE.as_bytes())]);
    let path = folder("weekly").join("51_6.zip");
    let weekly = zip(&[
        ("5590000000_2025-12-31.zip", &company),
        ("8001010000_2025-12-31.zip", &company),
        ("5590000001_2025-12-31.zip", b"broken"),
    ]);
    std::fs::write(&path, weekly).unwrap();

    let reports = read_weekly(File::open(&path).unwrap()).unwrap();
    // The number of the second one could belong to a person, so it is left out.
    assert_eq!(reports.len(), 2);
    assert_eq!(*reports[0].as_ref().unwrap(), report(PAGE));
    assert!(reports[1].is_err());
}

#[test]
fn asks_what_the_report_can_answer_and_what_it_cannot() {
    let (questions, left_out) = all_questions(PAGE);
    let find = |id: &str| {
        let id = format!("SE-5590000000-2025-12-31/{id}");
        questions.iter().find(|q| q.id == id).unwrap_or_else(|| panic!("no question {id}"))
    };
    let number = |text: &str| Some(text.parse::<Decimal>().unwrap());

    let revenue = find("revenue/2025-12-31");
    assert_eq!(
        revenue.en,
        "State the company's net revenue for the fiscal year 2025-01-01 to 2025-12-31, in SEK."
    );
    assert_eq!(
        revenue.sv,
        "Ange bolagets nettoomsättning för räkenskapsåret 2025-01-01 till 2025-12-31, i kronor."
    );
    assert_eq!((revenue.answer, revenue.other_year), (number("1234567"), number("800000")));
    assert_eq!(revenue.also, [Decimal::from(1_235_000)], "the overview has the same number in thousands");

    assert_eq!(find("operating_profit/2024-12-31").answer, number("-12000"));
    assert_eq!(find("operating_margin/2025-12-31").answer, number("16.2"));
    assert_eq!(find("equity_to_assets/2025-12-31").answer, number("46.5"));
    assert_eq!(find("revenue_growth/2025-12-31").answer, number("54.3"));

    let backlog = find("order_backlog/2025-12-31");
    assert_eq!((backlog.tier, backlog.answer), (Tier::Decline, None));
    assert!(questions.iter().any(|q| q.tier == Tier::Decline && q.task == "earlier_revenue"));
    assert_eq!(left_out, LeftOut::new());
}

#[test]
fn does_not_ask_about_a_topic_or_a_year_that_the_report_mentions() {
    let page =
        PAGE.replace("<h2>Balansräkning</h2>", "<p>Orderstocken är 5 mkr. Bolaget växte 2022 och 2023.</p>");
    let (questions, _) = all_questions(&page);
    assert!(!questions.iter().any(|q| q.task == "order_backlog"));
    let earlier = questions.iter().find(|q| q.task == "earlier_revenue").unwrap();
    assert!(earlier.en.contains("2021-01-01 to 2021-12-31"), "{}", earlier.en);
}

#[test]
fn leaves_out_reports_that_do_not_add_up() {
    let (questions, left_out) = all_questions(&PAGE.replace(">403 000<", ">404 000<"));
    assert!(questions.is_empty());
    assert_eq!(left_out, LeftOut::from([("reports whose balance sheet does not add up", 1)]));
}

#[tokio::test]
async fn scores_a_run_without_a_model() {
    let (release, reports) = release("rules");
    let folder = release.folder.join("runs");
    run::run(settings("Rules", Mode::Rules), &folder, &release.questions, &reports, None, 1).await.unwrap();
    let rows = Site { release, reports }.board().unwrap();
    assert_eq!((rows[0].id.as_str(), rows[0].answered, rows[0].score), ("rules.rules.sv", 10, 100.0));
}

#[tokio::test]
async fn asks_a_model_and_goes_on_after_a_failure() {
    // Says that every number is on line 1 and is 7. Fails on the third question, and then works again.
    let count = Arc::new(AtomicUsize::new(0));
    let asked = count.clone();
    let model = Router::new().route(
        "/v1/chat/completions",
        post(move |Json(body): Json<Value>| async move {
            let text = body["messages"][1]["content"].as_str().unwrap();
            assert!(text.starts_with("<report>\n[1] ") && text.contains("\n\nQuestion: "), "{text}");
            if asked.fetch_add(1, Ordering::Relaxed) == 2 {
                return Err(StatusCode::BAD_REQUEST);
            }
            let answer = r#"{"lines": [1], "working": "a guess", "value": 7}"#;
            let usage = json!({ "prompt_tokens": 50, "completion_tokens": 10 });
            Ok(Json(json!({ "choices": [{ "message": { "content": answer } }], "usage": usage })))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = Client::openai(&format!("http://{}/v1", listener.local_addr().unwrap()), None).unwrap();
    tokio::spawn(async move { axum::serve(listener, model).await });

    let (release, reports) = release("model");
    let folder = release.folder.join("runs");
    let start = |s: Run| run::run(s, &folder, &release.questions, &reports, Some(&client), 1);
    let error = start(settings("Seven", Mode::Full)).await.unwrap_err();
    assert!(format!("{error:#}").contains("400"), "{error:#}");
    let path = start(settings("Seven", Mode::Full)).await.unwrap();
    assert_eq!(count.load(Ordering::Relaxed), 11, "ten questions, one of them twice");

    let (_, answers) = run::read(&path).unwrap();
    let of = |o| answers.iter().filter(|a| a.outcome == o).count();
    assert_eq!((answers.len(), of(Outcome::Invented), of(Outcome::Correct)), (10, 2, 0));

    // Answers of a run with other settings are not mixed in.
    let other = Run { max_tokens: Some(200), ..settings("Seven", Mode::Full) };
    assert!(start(other).await.unwrap_err().to_string().contains("other settings"));

    // Scoring again changes nothing when the rules are the same.
    let questions = release.questions.iter().map(|q| (q.id.as_str(), q)).collect();
    assert_eq!(run::rescore(&path, &questions).unwrap(), 0);

    // A reply that could not be read is read again, because the program may have learned its form since.
    let mut kept: Vec<Value> =
        std::fs::read_to_string(&path).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    for (at, reply) in [(1, r#"{"lines":[1],"value":7}"#), (2, "I do not know")] {
        kept[at]["outcome"] = json!("invalid");
        kept[at]["working"] = json!(reply);
    }
    std::fs::write(&path, kept.iter().map(|v| format!("{v}\n")).collect::<String>()).unwrap();
    assert_eq!(run::rescore(&path, &questions).unwrap(), 1);
    let (_, answers) = run::read(&path).unwrap();
    assert_eq!((answers[0].outcome != Outcome::Invalid, answers[0].working.as_str()), (true, ""));
    assert_eq!((answers[1].outcome, answers[1].working.as_str()), (Outcome::Invalid, "I do not know"));
}

#[tokio::test]
async fn serves_the_release_and_takes_checks() {
    let (release, reports) = release("site");
    let (id, folder) = (release.audit_sample()[0].to_owned(), release.folder.clone());
    let web = folder.join("web");
    std::fs::create_dir_all(&web).unwrap();
    std::fs::write(web.join("index.html"), "the site").unwrap();
    let app = Site { release, reports }.router(web.clone());
    let send = async |request: Request<Body>| {
        let response = app.clone().oneshot(request).await.unwrap();
        let (parts, body) = response.into_parts();
        (parts, String::from_utf8(body.collect().await.unwrap().to_bytes().to_vec()).unwrap())
    };
    let get = |path: &str| Request::get(path).body(Body::empty()).unwrap();
    let check = |body: &Value| {
        let request = Request::post("/api/audit").header(header::CONTENT_TYPE, "application/json");
        request.body(Body::from(body.to_string())).unwrap()
    };

    let (parts, body) = send(get("/")).await;
    assert_eq!((parts.status, body.as_str()), (StatusCode::OK, "the site"));
    assert!(parts.headers.contains_key(header::CONTENT_SECURITY_POLICY));
    let release: Value = serde_json::from_str(&send(get("/api/release.json")).await.1).unwrap();
    assert_eq!((&release["questions"], &release["has_text"]), (&json!(10), &json!(true)));
    assert!(send(get("/api/reports/SE-5590000000-2025-12-31.json")).await.1.contains("Resultaträkning"));
    for missing in ["/api/nothing.json", "/api/reports/other.json", "/api/release", "/api/../release.json"] {
        assert_eq!(send(get(missing)).await.0.status, StatusCode::NOT_FOUND, "{missing}");
    }

    let good = json!({ "question": id, "reviewer": "Eva", "verdict": "right" });
    assert_eq!(send(check(&good)).await.0.status, StatusCode::NO_CONTENT);
    let unknown = json!({ "question": "other", "reviewer": "Eva", "verdict": "right" });
    assert_eq!(send(check(&unknown)).await.0.status, StatusCode::BAD_REQUEST);
    let audit: Value = serde_json::from_str(&send(get("/api/audit.json")).await.1).unwrap();
    assert_eq!(audit["checks"], json!([good]));

    // The published site has everything but the text of the reports.
    let to = folder.join("published");
    Site { release: Release::open(&folder).unwrap(), reports: HashMap::new() }.export(&web, &to).unwrap();
    let published = std::fs::read_to_string(to.join("api/release.json")).unwrap();
    assert!(published.contains(r#""has_text":false"#));
    assert!(to.join("index.html").exists() && !to.join("api/reports").exists());
}

#[test]
fn refuses_another_version_of_a_report_and_new_questions_after_a_run() {
    let (release, _) = release("frozen");
    assert!(release.local_reports(vec![report(&PAGE.replace("Dotterexempel", "Annat"))]).is_err());
    std::fs::create_dir(release.folder.join("runs")).unwrap();
    let again = Release::generate(&release.folder, &[report(PAGE)], 20, "2026-01-01".parse().unwrap());
    assert!(again.err().unwrap().to_string().contains("already has results"));
}
