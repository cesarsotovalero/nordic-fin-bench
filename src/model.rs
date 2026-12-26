//! Talks to the models. Any server with an OpenAI-compatible API works, which covers most providers and
//! local servers such as llama.cpp, vLLM and Ollama. Claude is reached through Anthropic's own SDK.

use std::time::Duration;

use anthropic::types::messages::{
    CacheControl, ContentBlockParam, MessageCreateParams, MessageParam, TextBlockParam,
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
- value: the answer as a number, without unit or thousands separator, with a point before decimals, such as 1234000 or \
31.6. Give amounts in full, so 1 234 tkr is 1234000.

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
    /// No JSON schema goes with it: a model that is forced into one can write a number that it did not mean, or none.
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
                    ]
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
                .system(INSTRUCTIONS);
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

/// The answer and its working. A reply that cannot be read is kept whole, so that anyone can see why.
pub fn read_or_keep(text: String, unit: &str) -> (Option<Reply>, String) {
    match read_reply(&text, unit) {
        Ok((reply, working)) => (Some(reply), working),
        Err(_) => (None, text),
    }
}

#[derive(Deserialize)]
struct Raw {
    #[serde(default)]
    lines: Value,
    #[serde(default)]
    working: Value,
    value: Value,
}

/// Reads the JSON in a reply to a question with this unit. An error means the reply cannot be scored as an answer.
fn read_reply(text: &str, unit: &str) -> Result<(Reply, String)> {
    // Reads the first JSON object, and ignores what a model writes after it.
    let json = &text[text.find('{').unwrap_or(text.len())..];
    let raw = match serde_json::Deserializer::from_str(json).into_iter::<Raw>().next() {
        Some(Ok(raw)) => raw,
        _ => read_loosely(text).context("the reply has no value")?,
    };
    let value = match raw.value {
        Value::Null => None,
        Value::Number(n) => Some(read_number(&n.to_string(), unit)?),
        Value::String(s) if s == "null" => None,
        Value::String(s) => Some(read_number(&s, unit)?),
        other => bail!("the value is {other}"),
    };
    let working = match raw.working {
        Value::Null => String::new(),
        Value::String(s) => s,
        other => other.to_string(),
    };
    Ok((Reply { value, lines: line_numbers(&raw.lines) }, working))
}

/// Reads a reply that is almost JSON. Models add comments, forget commas and braces, write 31,64 without quotes, or
/// leave out the name of the last field.
fn read_loosely(text: &str) -> Option<Raw> {
    let comment = |l: &str| l.find('#').into_iter().chain(l.find("//")).min().unwrap_or(l.len());
    let plain = text.lines().map(|l| if l.contains("working") { l } else { &l[..comment(l)] });
    let plain = plain.collect::<Vec<_>>().join("\n");
    let after = |name: &str| {
        plain.rmatch_indices(name).find_map(|(i, _)| {
            let named = i == 0 || plain[..i].ends_with(['"', '\n']);
            let rest = plain[i + name.len()..].trim_start_matches('"').trim_start().strip_prefix(':')?;
            named.then_some(rest.trim_start())
        })
    };
    let value = match after("value") {
        Some(rest) => rest.split(['}', '\n']).next()?.trim(),
        None => {
            let last = plain.rsplit_once('}')?.0.trim_end().lines().last()?.trim();
            (last.starts_with('"') && last.ends_with('"') && last.matches('"').count() == 2)
                .then_some(last)?
        }
    };
    let lines = after("lines").and_then(|rest| rest.split(char::is_alphabetic).next()).unwrap_or_default();
    let working = after("working").unwrap_or_default();
    let quoted = serde_json::Deserializer::from_str(working).into_iter::<String>().next();
    let working = match quoted {
        Some(Ok(working)) => working,
        _ => working.lines().next().unwrap_or_default().into(),
    };
    Some(Raw {
        lines: json!(lines),
        working: json!(working),
        value: serde_json::from_str(value).unwrap_or_else(|_| json!(value)),
    })
}

/// Models write lines as [3, 4], [[3], [4]], ["3", "4"] or "[3, 4]".
fn line_numbers(lines: &Value) -> Vec<usize> {
    match lines {
        Value::Array(all) => all.iter().flat_map(line_numbers).collect(),
        Value::String(s) => s.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect(),
        other => other.as_u64().and_then(|n| n.try_into().ok()).into_iter().collect(),
    }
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
        assert_eq!(value("{\"value\": 12}\n```\nThe {value} is on line 3."), some("12"));
        assert_eq!(value(r#"{"lines":[3],"working":"","value":1 234 567}"#), some("1234567"));
        assert_eq!(value("{\"lines\":[3],\n\"value\":31,64\n}\n```"), some("31.64"));
        assert_eq!(value("{\"lines\":[3],\n\"value\": 12000 # 12 tkr\n}"), some("12000"));
        assert_eq!(value("{\"lines\":[3], # none\n\"value\": \"12\"\n}"), some("12"));
        assert_eq!(value("{\"lines\":[], # none\n\"value\": null\n}"), Some(None));
        assert_eq!(value("{\"lines\":[\n\"\"]\n\"working\":\"\",\n\"value\": null\n}"), Some(None));
        assert_eq!(value("value: null\nlines: []\nworking: No such figure."), Some(None));
        assert_eq!(value("```json\n{\"lines\":[\"3\"],\n\"working\":\"12\",\n\"34\"\n}\n```"), some("34"));
        assert_eq!(value("{\"lines\":[\"3\"],\n\"working\":\"12\",\n\"null\"\n}"), Some(None));
        for bad in [
            r#"{"lines":[3],"working":"the value"#,
            r#"{"working":"12","value":"#,
            r#"{"working":"the value: 12"#,
            "{\"working\":\n\"12\"",
            "{\"lines\":[3],\n\"working\":\"12\"\n}",
            "",
            "I do not know",
            r#"{"lines":[]}"#,
            r#"{"value":"1 234 tkr"}"#,
            r#"{"value":[1]}"#,
        ] {
            assert_eq!(value(bad), None, "{bad}");
        }
    }

    #[test]
    fn reads_line_numbers_the_way_models_write_them() {
        for lines in [
            "[69,74]",
            "[\n[69], # line 12 is a note, 69 is right\n[74] // the sum\n]",
            "[[69],[74]]",
            r#"["69","[74]"]"#,
            r#""[69, 74]""#,
        ] {
            let (reply, _) = read_reply(&format!(r#"{{"lines":{lines},"value":1}}"#), "SEK").unwrap();
            assert_eq!(reply.lines, [69, 74], "{lines}");
        }
        let (reply, working) =
            read_reply("{\"lines\":[\n\"69\",\"74\"],\n\"working\":\"a \\\"b\\\" # 5\",\n\"7\"\n}", "SEK")
                .unwrap();
        assert_eq!((reply.lines, working), (vec![69, 74], "a \"b\" # 5".into()));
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
