//! Turns an Inline XBRL report into numbered lines of text, and remembers on which line each tagged number stands.
//! Specification: <https://www.xbrl.org/specification/inlinexbrl-part1/rec-2013-11-18/inlinexbrl-part1-rec-2013-11-18.html>
//!
//! The lines are what a model reads. The tags are where the right answers come from. A model never sees the tags.

use std::collections::HashMap;

use anyhow::{Context, Result};
use jiff::civil::Date;
use roxmltree::{Document, Node};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

const XBRLI: &str = "http://www.xbrl.org/2003/instance";
const ISO4217: &str = "http://www.xbrl.org/2003/iso4217";

const BLOCKS: [&str; 22] = [
    "address", "article", "body", "div", "dd", "dl", "dt", "footer", "h1", "h2", "h3", "h4", "h5", "h6",
    "header", "li", "ol", "p", "pre", "section", "tr", "ul",
];

/// A tagged number that a reader of the page can see.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fact {
    /// Identifier of the tag in the filed report.
    pub id: String,
    /// Name of the line in the taxonomy, without its prefix.
    pub concept: String,
    /// First day of the period, or `None` for a balance on a day.
    pub start: Option<Date>,
    /// Last day of the period, inclusive.
    pub end: Date,
    pub unit: String,
    pub value: Decimal,
    /// What the last printed digit stands for: 1000 for a number printed in thousands.
    pub step: Decimal,
    /// Number of the line on which it is printed, from 1.
    pub line: usize,
}

#[derive(Debug, Default)]
pub struct Page {
    pub lines: Vec<String>,
    pub facts: Vec<Fact>,
}

pub fn parse(page: &[u8]) -> Result<Document<'_>> {
    let text = std::str::from_utf8(page).context("the report is not UTF-8")?;
    Document::parse(text.trim_start_matches('\u{feff}')).context("the report is not valid XHTML")
}

pub fn read(doc: &Document) -> Page {
    let elements = || doc.descendants().filter(Node::is_element);
    let tags = Tags {
        periods: elements()
            .filter(|n| n.has_tag_name((XBRLI, "context")))
            .filter_map(|n| Some((n.attribute("id")?, period(n)?)))
            .collect(),
        units: elements()
            .filter(|n| n.has_tag_name((XBRLI, "unit")))
            .filter_map(|n| Some((n.attribute("id")?, unit(n)?)))
            .collect(),
    };
    let mut writer = Writer::new(&tags);
    writer.children(doc.root());
    writer.end_line();
    let mut page = writer.page;
    for name in names_of_people(doc) {
        for line in page.lines.iter_mut().filter(|l| l.contains(&name)) {
            *line = line.replace(&name, "[name]");
        }
    }
    page
}

struct Tags<'a> {
    periods: HashMap<&'a str, Period>,
    units: HashMap<&'a str, String>,
}

struct Writer<'a> {
    tags: &'a Tags<'a>,
    page: Page,
    line: String,
    /// Facts on the line that is being written.
    open: Vec<Fact>,
}

impl<'a> Writer<'a> {
    fn new(tags: &'a Tags<'a>) -> Self {
        Self { tags, page: Page::default(), line: String::new(), open: Vec::new() }
    }

    fn end_line(&mut self) {
        let text = squeeze(&std::mem::take(&mut self.line));
        let facts = std::mem::take(&mut self.open);
        self.push(text, facts);
    }

    fn push(&mut self, text: String, facts: Vec<Fact>) {
        if text.is_empty() {
            return;
        }
        self.page.lines.push(text);
        let line = self.page.lines.len();
        self.page.facts.extend(facts.into_iter().map(|f| Fact { line, ..f }));
    }

    fn children(&mut self, node: Node) {
        for child in node.children() {
            self.node(child);
        }
    }

    fn node(&mut self, node: Node) {
        if let Some(text) = node.text().filter(|_| node.is_text()) {
            self.line.push_str(text);
            return;
        }
        if !node.is_element() || is_hidden(&node) {
            return;
        }
        if is_name_of_person(&node) {
            self.line.push_str("[name]");
            return;
        }
        match node.tag_name().name() {
            "br" => self.end_line(),
            "table" if !node.descendants().skip(1).any(|n| is_html(&n, "table")) => {
                self.end_line();
                self.table(node);
            }
            name if BLOCKS.contains(&name) || matches!(name, "table" | "td" | "th") => {
                self.end_line();
                self.children(node);
                self.end_line();
            }
            _ => {
                self.children(node);
                self.open.extend(self.tags.fact(node));
            }
        }
    }

    /// One line per row. A column that is empty in every row only makes space on the page, so it is left out.
    fn table(&mut self, table: Node) {
        let mut rows: Vec<Vec<Page>> = Vec::new();
        for row in table.descendants().filter(|n| is_html(n, "tr") && !is_hidden(n)) {
            let mut cells = Vec::new();
            for cell in row.children().filter(|n| is_html(n, "td") || is_html(n, "th")) {
                let mut inner = Writer::new(self.tags);
                if !is_hidden(&cell) {
                    inner.children(cell);
                    inner.end_line();
                }
                cells.push(inner.page);
                let span = cell.attribute("colspan").and_then(|s| s.parse().ok()).unwrap_or(1);
                cells.extend((1..span.min(100)).map(|_| Page::default()));
            }
            rows.push(cells);
        }
        let width = rows.iter().map(Vec::len).max().unwrap_or(0);
        let used: Vec<bool> =
            (0..width).map(|c| rows.iter().any(|r| r.get(c).is_some_and(|p| !p.lines.is_empty()))).collect();
        for row in rows {
            let filled = row.iter().filter(|c| !c.lines.is_empty()).count();
            if filled == 1 {
                // A cell on its own holds text, so its lines stay lines. The bars keep it in its column.
                let (at, cell) = row
                    .into_iter()
                    .enumerate()
                    .find(|(_, c)| !c.lines.is_empty())
                    .expect("one cell is filled");
                let bars = "| ".repeat(used[..at].iter().filter(|u| **u).count());
                for (i, text) in cell.lines.into_iter().enumerate() {
                    let facts = cell.facts.iter().filter(|f| f.line == i + 1).cloned().collect();
                    self.push(format!("{bars}{text}"), facts);
                }
                continue;
            }
            let (mut texts, mut facts) = (Vec::new(), Vec::new());
            for (cell, _) in row.into_iter().zip(&used).filter(|(_, used)| **used) {
                texts.push(cell.lines.join(" "));
                facts.extend(cell.facts);
            }
            let text = texts.join(" | ");
            self.push(text.trim_end_matches([' ', '|']).to_owned(), facts);
        }
    }
}

impl Tags<'_> {
    /// `None` for anything but a number whose period, unit and value can be read. The text stays on the page.
    fn fact(&self, node: Node) -> Option<Fact> {
        if !is_inline(&node) || node.tag_name().name() != "nonFraction" || in_tuple(&node) {
            return None;
        }
        let &(start, end) = self.periods.get(node.attribute("contextRef")?)?;
        let (value, step) = amount(node)?;
        let name = node.attribute("name")?;
        Some(Fact {
            id: node.attribute("id").unwrap_or_default().to_owned(),
            concept: name.split_once(':').map_or(name, |(_, local)| local).to_owned(),
            start,
            end,
            unit: self.units.get(node.attribute("unitRef")?)?.clone(),
            value,
            step,
            line: 0,
        })
    }
}

fn squeeze(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_html(node: &Node, name: &str) -> bool {
    node.is_element() && node.tag_name().name() == name && !is_inline(node)
}

fn is_hidden(node: &Node) -> bool {
    let name = node.tag_name().name();
    (is_inline(node) && matches!(name, "header" | "hidden"))
        || (!is_inline(node) && matches!(name, "head" | "style" | "script" | "title"))
        || node.attribute("style").is_some_and(|s| s.replace(' ', "").contains("display:none"))
}

/// Reports name the board and the auditor. No question needs them, so no model gets them.
fn is_name_of_person(node: &Node) -> bool {
    is_tagged(node, "Tilltalsnamn") || is_tagged(node, "Efternamn")
}

fn is_tagged(node: &Node, ending: &str) -> bool {
    is_inline(node) && node.attribute("name").is_some_and(|n| n.ends_with(ending))
}

/// First and last names that are tagged somewhere, because the same people also appear in plain text.
fn names_of_people(doc: &Document) -> Vec<String> {
    let tagged = |ending| {
        doc.descendants()
            .filter(move |n| is_tagged(n, ending))
            .map(|n| {
                squeeze(&n.descendants().filter_map(|t| t.text().filter(|_| t.is_text())).collect::<String>())
            })
            .filter(|n| !n.is_empty())
    };
    let last: Vec<String> = tagged("Efternamn").collect();
    tagged("Tilltalsnamn").flat_map(|first| last.iter().map(move |last| format!("{first} {last}"))).collect()
}

/// Tuples hold the rows of notes, where one name is used for many different things.
fn in_tuple(node: &Node) -> bool {
    node.attribute("tupleRef").is_some()
        || node.ancestors().any(|a| is_inline(&a) && a.tag_name().name() == "tuple")
}

fn is_inline(node: &Node) -> bool {
    node.tag_name().namespace().is_some_and(|uri| uri.ends_with("/inlineXBRL"))
}

type Period = (Option<Date>, Date);

/// `None` for a context with a breakdown dimension.
fn period(context: Node) -> Option<Period> {
    let find = |name| {
        let node = context.descendants().find(|n| n.has_tag_name((XBRLI, name)))?;
        node.text()?.trim().get(..10)?.parse::<Date>().ok()
    };
    if context
        .descendants()
        .any(|n| n.has_tag_name((XBRLI, "segment")) || n.has_tag_name((XBRLI, "scenario")))
    {
        return None;
    }
    if let Some(day) = find("instant") {
        return Some((None, day));
    }
    let (start, end) = (find("startDate")?, find("endDate")?);
    (start <= end).then_some((Some(start), end))
}

/// The currency, such as "SEK", or "pure" for a plain number.
fn unit(unit: Node) -> Option<String> {
    if unit.descendants().any(|n| n.has_tag_name((XBRLI, "divide"))) {
        return None;
    }
    let measure = unit.descendants().find(|n| n.has_tag_name((XBRLI, "measure")))?;
    let (prefix, name) = measure.text()?.trim().split_once(':')?;
    match measure.lookup_namespace_uri(Some(prefix))? {
        ISO4217 => Some(name.to_owned()),
        _ => Some("pure".to_owned()),
    }
}

/// The printed number, read with the declared format, scale and sign, and what its last digit stands for.
fn amount(node: Node) -> Option<(Decimal, Decimal)> {
    let format = node.attribute("format").map(|f| f.split_once(':').map_or(f, |(_, name)| name));
    let mark = match format {
        None | Some("numcommadot" | "numdotdecimal" | "numspacedot" | "num-dot-decimal") => '.',
        Some("numdotcomma" | "numcommadecimal" | "numcomma" | "numspacecomma" | "num-comma-decimal") => ',',
        // A dash is a zero, and questions about zeros are not asked.
        Some(_) => return None,
    };
    let mut digits = String::new();
    for c in node.descendants().filter(Node::is_text).flat_map(|n| n.text().unwrap_or("").chars()) {
        match c {
            '0'..='9' => digits.push(c),
            c if c == mark => digits.push('.'),
            '.' | ',' | '\'' | '’' => {}
            c if c.is_whitespace() => {}
            _ => return None,
        }
    }
    let printed: Decimal = digits.parse().ok()?;
    let scale: i32 = node.attribute("scale").map_or(Some(0), |s| s.parse().ok())?;
    let ten = Decimal::from(10u64.checked_pow(scale.unsigned_abs())?);
    let scaled = |n: Decimal| {
        if scale < 0 { Some(n / ten) } else { n.checked_mul(ten) }
    };
    let value = scaled(printed)?.normalize();
    let sign = if node.attribute("sign") == Some("-") { -value } else { value };
    Some((sign, scaled(Decimal::new(1, printed.scale()))?.normalize()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(body: &str) -> Page {
        let text = format!(
            r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
  xmlns:x="http://www.xbrl.org/2003/instance" xmlns:cur="http://www.xbrl.org/2003/iso4217"><head><title>T</title></head>
<body><div style="display: none"><ix:header>
  <x:context id="year"><x:period><x:startDate>2025-01-01</x:startDate><x:endDate>2025-12-31</x:endDate></x:period></x:context>
  <x:context id="end"><x:period><x:instant>2025-12-31</x:instant></x:period></x:context>
  <x:context id="part"><x:period><x:instant>2025-12-31</x:instant></x:period><x:scenario><x:a/></x:scenario></x:context>
  <x:unit id="sek"><x:measure>cur:SEK</x:measure></x:unit>
</ix:header></div>{body}</body></html>"#
        );
        read(&parse(text.as_bytes()).unwrap())
    }

    fn tag(attributes: &str, text: &str) -> String {
        format!(
            r#"<ix:nonFraction name="t:A" unitRef="sek" format="ixt:numspacecomma" {attributes}>{text}</ix:nonFraction>"#
        )
    }

    #[test]
    fn a_table_row_is_a_line_and_keeps_its_columns() {
        let revenue = tag(r#"id="r" contextRef="year""#, "1\u{a0}234");
        let cash = tag(r#"contextRef="end" sign="-""#, "5");
        let p = page(&format!(
            "<h1>Resultat</h1><p>Text <b>i</b>\n flera delar</p><table>\
             <tr><td></td><td></td><td>2025</td><td>2024</td></tr>\
             <tr><td>Omsättning</td><td></td><td>{revenue}</td><td>999</td></tr>\
             <tr><td>Kassa</td><td></td><td></td><td>-{cash}</td></tr>\
             <tr><td></td><td></td><td></td><td></td></tr></table>"
        ));
        assert_eq!(
            p.lines,
            ["Resultat", "Text i flera delar", " | 2025 | 2024", "Omsättning | 1 234 | 999", "Kassa |  | -5"]
        );
        assert_eq!((p.facts[0].id.as_str(), p.facts[0].line), ("r", 4));
        assert_eq!((p.facts[1].value, p.facts[1].line), (Decimal::from(-5), 5));
    }

    #[test]
    fn tables_inside_tables_are_read_from_the_inside() {
        let p = page(&format!(
            "<table><tr><td><table><tr><td>A</td><td>{}</td></tr></table></td></tr></table>",
            tag(r#"contextRef="end" scale="3""#, "1,5")
        ));
        assert_eq!(p.lines, ["A | 1,5"]);
        assert_eq!((p.facts[0].value, p.facts[0].step), (1500.into(), 100.into()));
    }

    #[test]
    fn leaves_out_what_a_reader_cannot_see_and_names() {
        let p = page(&format!(
            r#"<p style="display:none">{}</p><p>{}</p>
            <p><ix:nonNumeric name="s:UnderskriftHandlingTilltalsnamn" contextRef="year">Eva</ix:nonNumeric>
            <ix:nonNumeric name="s:UnderskriftHandlingEfternamn" contextRef="year">Exempel</ix:nonNumeric></p>
            <p>Eva Exempel, ordförande i Exempel AB</p>"#,
            tag(r#"contextRef="end""#, "1"),
            tag(r#"contextRef="part""#, "2"),
        ));
        assert_eq!(p.lines, ["2", "[name] [name]", "[name], ordförande i Exempel AB"]);
        assert_eq!(p.facts, []);
        assert!(parse(b"<html>").is_err());
    }
}
