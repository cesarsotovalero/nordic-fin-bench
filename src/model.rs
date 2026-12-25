//! Talks to the models. Any server with an OpenAI-compatible API works, which covers most providers and
//! local servers such as llama.cpp, vLLM and Ollama. Claude is reached through Anthropic's own SDK.

use std::time::Duration;

use anthropic::types::messages::{
    CacheControl, ContentBlockParam, JsonOutputFormat, MessageCreateParams, MessageParam, OutputConfig,
    TextBlockParam,
};
use anyhow::{Context, Result, bail, ensure};
use reqwest::StatusCode;
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::score::Reply;

pub const INSTRUCTIONS: &str = "\
You answer one question about the annual report of a Swedish company. Use only the report.

Each line of the report starts with its number in square brackets. Columns are separated by |. The newest year usually \
comes first. Some tables are in thousands (tkr) or millions (mkr).

Reply with JSON:
- lines: the numbers of the lines that show the figures you use.
- working: the figures you use and the calculation, in one short sentence.
- value: the answer as a number in quotes, without unit or thousands separator, with a point before decimals, such as \
\"1234000\" or \"31.6\". Give amounts in full, so 1 234 tkr is \"1234000\".

If the report does not state the figures that the question needs, set value to null and lines to []. Do not guess, do \
not use the figure of another year, and do not answer zero for a figure that is missing.";

pub enum Client {
    OpenAi { http: reqwest::Client, base: String, key: Option<String> },
    Anthropic(anthropic::Client),
}

#[derive(Debug, Clone, Copy)]
pub struct Settings<'a> {
    pub model: &'a str,
    pub max_tokens: u32,
    /// Left out when it is not set, because newer models refuse it.
    pub temperature: Option<f64>,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Response {
    pub text: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
}

fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "lines": { "type": "array", "items": { "type": "integer" } },
            "working": { "type": "string" },
            // Text, because a server that only allows a JSON number turns the Swedish 31,6 into 316.
            "value": { "anyOf": [{ "type": "string" }, { "type": "null" }] }
        },
        "required": ["lines", "working", "value"],
        "additionalProperties": false
    })
}

impl Client {
    pub fn openai(base: &str, key: Option<String>) -> Result<Self> {
        // A small model on a laptop can need minutes for a long report.
        let http = reqwest::Client::builder().timeout(Duration::from_secs(1800)).build()?;
        Ok(Self::OpenAi { http, base: base.trim_end_matches('/').into(), key })
    }

    pub fn anthropic() -> Result<Self> {
        let client = anthropic::Client::from_env().context("no credentials for the Claude API")?;
        Ok(Self::Anthropic(client))
    }

    /// The report comes before the question, so that servers can reuse their work on it for the next question.
    pub async fn ask(&self, settings: Settings<'_>, report: &str, question: &str) -> Result<Response> {
        let report = format!("<report>\n{report}</report>");
        let question = format!("Question: {question}");
        match self {
            Self::OpenAi { http, base, key } => {
                let mut body = json!({
                    "model": settings.model,
                    "max_completion_tokens": settings.max_tokens,
                    "messages": [
                        { "role": "system", "content": INSTRUCTIONS },
                        { "role": "user", "content": format!("{report}\n\n{question}") }
                    ],
                    "response_format": {
                        "type": "json_schema",
                        "json_schema": { "name": "answer", "strict": true, "schema": schema() }
                    }
                });
                if let Some(t) = settings.temperature {
                    body["temperature"] = json!(t);
                }
                post(http, &format!("{base}/chat/completions"), key.as_deref(), &body).await
            }
            Self::Anthropic(client) => {
                let report = TextBlockParam::new(report).cache_control(CacheControl::ephemeral());
                let content: [ContentBlockParam; 2] = [report.into(), ContentBlockParam::text(question)];
                ensure!(settings.temperature.is_none(), "Claude models do not take a temperature");
                let params = MessageCreateParams::new(
                    settings.model,
                    [MessageParam::user(content)],
                    settings.max_tokens.into(),
                )
                .system(INSTRUCTIONS)
                .output_config(OutputConfig::new().format(JsonOutputFormat::new(schema())));
                // A refusal or a cut-off reply has no JSON in it, and is scored as such. No other model steps in.
                let message = client.messages().create(params).await?;
                let usage = &message.usage;
                let cached = usage.cache_read_input_tokens.unwrap_or(0)
                    + usage.cache_creation_input_tokens.unwrap_or(0);
                Ok(Response {
                    text: message.text(),
                    input_tokens: u64::try_from(usage.input_tokens + cached)?,
                    output_tokens: u64::try_from(usage.output_tokens)?,
                })
            }
        }
    }
}

async fn post(http: &reqwest::Client, url: &str, key: Option<&str>, body: &Value) -> Result<Response> {
    #[derive(Deserialize)]
    struct Completion {
        choices: Vec<Choice>,
        #[serde(default)]
        usage: Usage,
    }
    #[derive(Deserialize)]
    struct Choice {
        message: Message,
    }
    #[derive(Deserialize)]
    struct Message {
        content: Option<String>,
    }
    #[derive(Default, Deserialize)]
    struct Usage {
        #[serde(default)]
        prompt_tokens: u64,
        #[serde(default)]
        completion_tokens: u64,
    }

    let mut wait = Duration::from_secs(2);
    for attempt in 1.. {
        let mut request = http.post(url).json(body);
        if let Some(key) = key {
            request = request.bearer_auth(key);
        }
        let error = match request.send().await {
            Ok(r) if r.status().is_success() => {
                let completion: Completion = r.json().await.context("the reply is not a chat completion")?;
                let message =
                    completion.choices.into_iter().next().context("the reply has no choices")?.message;
                return Ok(Response {
                    text: message.content.unwrap_or_default(),
                    input_tokens: completion.usage.prompt_tokens,
                    output_tokens: completion.usage.completion_tokens,
                });
            }
            Ok(r) => {
                let status = r.status();
                let error =
                    anyhow::anyhow!("{url} answered {status}: {}", r.text().await.unwrap_or_default());
                if !status.is_server_error() && status != StatusCode::TOO_MANY_REQUESTS {
                    return Err(error);
                }
                error
            }
            Err(e) => e.into(),
        };
        if attempt == 5 {
            return Err(error.context("gave up after five tries"));
        }
        tracing::warn!("{error:#}, trying again");
        tokio::time::sleep(wait).await;
        wait *= 2;
    }
    unreachable!("the loop returns on its last attempt")
}

/// Reads the JSON in a reply to a question with this unit. An error means the reply cannot be scored as an answer.
pub fn read_reply(text: &str, unit: &str) -> Result<(Reply, String)> {
    #[derive(Deserialize)]
    struct Raw {
        #[serde(default)]
        lines: Vec<usize>,
        #[serde(default)]
        working: String,
        value: Value,
    }
    let from = text.find('{').context("the reply has no JSON")?;
    let to = text.rfind('}').filter(|to| *to > from).context("the JSON is cut off")?;
    let raw: Raw =
        serde_json::from_str(&text[from..=to]).context("the JSON does not have the agreed fields")?;
    let value = match raw.value {
        Value::Null => None,
        Value::Number(n) => Some(read_number(&n.to_string(), unit)?),
        Value::String(s) => Some(read_number(&s, unit)?),
        other => bail!("the value is {other}"),
    };
    Ok((Reply { value, lines: raw.lines }, raw.working))
}

/// Reads a number the way Swedes and Americans write them. The unit of the question may follow it, and no other.
fn read_number(text: &str, unit: &str) -> Result<Decimal> {
    let mut plain: String =
        text.chars().filter(|c| !c.is_whitespace()).collect::<String>().replace(['−', '–'], "-");
    let units: &[&str] = if unit == "SEK" { &["SEK", "kronor", "kr"] } else { &[unit] };
    if let Some(number) = units.iter().find_map(|u| plain.strip_suffix(u)) {
        plain = number.into();
    }
    if let Some((whole, decimals)) = plain.rsplit_once(',') {
        // 31,625 is a percentage and 1,234 an amount in thousands.
        let amount = matches!(unit, "SEK" | "people" | "tonnes");
        let thousands = decimals.contains('.') || whole.contains(',') || (amount && decimals.len() == 3);
        plain =
            if thousands { plain.replace(',', "") } else { format!("{}.{decimals}", whole.replace('.', "")) };
    }
    let number = plain.parse().or_else(|_| Decimal::from_scientific(&plain));
    number.with_context(|| format!("{text} is not a number"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_replies_the_way_models_write_them() {
        let value = |text: &str| read_reply(text, "SEK").map(|(r, _)| r.value.map(|v| v.to_string())).ok();
        let some = |text: &str| Some(Some(text.to_owned()));
        assert_eq!(value(r#"{"lines":[3],"working":"","value":-12.5}"#), some("-12.5"));
        assert_eq!(value("```json\n{\"value\": \"1234\"}\n```"), some("1234"));
        assert_eq!(value(r#"{"value":1.5e6}"#), some("1500000.0"));
        assert_eq!(value(r#"{"value":null}"#), Some(None));
        for bad in ["", "I do not know", r#"{"lines":[]}"#, r#"{"value":"1 234 tkr"}"#, r#"{"value":[1]}"#] {
            assert_eq!(value(bad), None, "{bad}");
        }
    }

    #[test]
    fn reads_numbers_in_swedish_and_in_english() {
        let read =
            |text: &str, unit: &str| read_number(text, unit).map(|n| n.to_string()).unwrap_or_default();
        for (text, unit, number) in [
            ("31,64", "%", "31.64"),
            ("54,375 %", "%", "54.375"),
            ("−1 234 567 kr", "SEK", "-1234567"),
            ("1,234", "SEK", "1234"),
            ("1,234,567.50 SEK", "SEK", "1234567.50"),
            ("1.234.567,5", "SEK", "1234567.5"),
            ("1,86", "times", "1.86"),
            ("12 mkr", "SEK", ""),
            ("12 %", "SEK", ""),
        ] {
            assert_eq!(read(text, unit), number, "{text}");
        }
    }
}
