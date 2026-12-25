//! What the web interface reads. The server and the static export give the same files, so that the published
//! leaderboard and a local one cannot differ.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result};
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{Value, json};
use tower_http::compression::CompressionLayer;
use tower_http::services::ServeDir;
use tower_http::set_header::SetResponseHeaderLayer;

use crate::board;
use crate::questions::Question;
use crate::release::{Check, Release};
use crate::report::Report;

pub struct Site {
    pub release: Release,
    /// Empty in the published site, because the text of the reports is not published.
    pub reports: HashMap<String, Report>,
}

impl Site {
    /// `None` if there is no such page.
    fn page(&self, path: &str) -> Result<Option<Value>> {
        let release = &self.release;
        let Some(name) = path.strip_suffix(".json") else {
            return Ok(None);
        };
        Ok(match name.split_once('/') {
            None => match name {
                "release" => Some(json!({
                    "name": release.manifest.name,
                    "created": release.manifest.created,
                    "core": release.manifest.core,
                    "reports": release.manifest.reports.len(),
                    "questions": release.questions.len(),
                    "left_out": release.manifest.left_out,
                    "has_text": !self.reports.is_empty(),
                })),
                "board" => Some(json!(self.board()?)),
                "questions" => Some(json!(release.questions)),
                "audit" => Some(json!({ "sample": release.audit_sample(), "checks": release.checks()? })),
                _ => None,
            },
            Some(("runs", id)) => {
                release.runs()?.into_iter().find(|(run, _)| run.id() == id).map(|(_, answers)| json!(answers))
            }
            Some(("reports", id)) => self.reports.get(id).map(|r| json!({ "lines": r.lines })),
            Some(_) => None,
        })
    }

    pub fn board(&self) -> Result<Vec<board::Row>> {
        let questions: HashMap<&str, &Question> =
            self.release.questions.iter().map(|q| (q.id.as_str(), q)).collect();
        let mut rows: Vec<board::Row> = self
            .release
            .runs()?
            .into_iter()
            .map(|(run, answers)| {
                let expected = self.release.questions_of(run.reports).len();
                board::row(run, &answers, &questions, expected)
            })
            .collect();
        board::sort(&mut rows);
        Ok(rows)
    }

    /// Writes the site as plain files, for a host without a server.
    pub fn export(&self, web: &Path, to: &Path) -> Result<usize> {
        copy(web, to).with_context(|| format!("cannot copy {}, is it built?", web.display()))?;
        let mut pages: Vec<String> =
            ["release", "board", "questions", "audit"].map(|p| format!("{p}.json")).into();
        pages.extend(self.release.runs()?.iter().map(|(run, _)| format!("runs/{}.json", run.id())));
        std::fs::create_dir_all(to.join("api/runs"))?;
        for page in &pages {
            let value = self.page(page)?.context("every listed page exists")?;
            std::fs::write(to.join("api").join(page), serde_json::to_string(&value)?)?;
        }
        Ok(pages.len())
    }

    pub fn router(self, web: PathBuf) -> Router {
        // No other site may read this one or show it in a frame.
        let policy = "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; frame-ancestors 'none'";
        Router::new()
            .route("/api/health", get(|| async { "ok" }))
            .route("/api/audit", axum::routing::post(add_check))
            .route("/api/{*path}", get(read))
            .fallback_service(ServeDir::new(web))
            .layer(SetResponseHeaderLayer::overriding(
                header::CONTENT_SECURITY_POLICY,
                header::HeaderValue::from_static(policy),
            ))
            .layer(CompressionLayer::new())
            .with_state(Arc::new(self))
    }
}

struct Failure(anyhow::Error);

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        tracing::error!("{:#}", self.0);
        (StatusCode::INTERNAL_SERVER_ERROR, "the server could not read its files, see its log")
            .into_response()
    }
}

async fn read(
    State(site): State<Arc<Site>>,
    axum::extract::Path(path): axum::extract::Path<String>,
) -> Result<Response, Failure> {
    Ok(match site.page(&path).map_err(Failure)? {
        Some(value) => Json(value).into_response(),
        None => (StatusCode::NOT_FOUND, "there is no such page").into_response(),
    })
}

/// Takes JSON only. A form on another site cannot send that, so it cannot add checks behind someone's back.
async fn add_check(State(site): State<Arc<Site>>, Json(check): Json<Check>) -> Response {
    match site.release.add_check(&check) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, format!("{e:#}")).into_response(),
    }
}

fn copy(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}
