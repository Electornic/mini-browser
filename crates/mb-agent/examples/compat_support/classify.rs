// Script-error classification (docs/compat-round4.md step 0 P4): the
// `Uncaught` lines of a saved `console.txt`, judged by the frozen rules
// against `scripts/compat-js-apis.tsv`. Post-processing only — the probe
// runs it on the console it just wrote, `compat_probe --classify DIR` on an
// old label's (no engine rerun when the list changes).
//
//   missing-api  `not a function (near "a.b")` → b, or `X is not defined`
//                → X, is an `api` in the list; or (round 5 P4 — the
//                property-read kind) `cannot read property 'b' of
//                undefined/null (near "a.X.b")` → X, a `prop` in the list
//   cascade      `X is not defined`, X a `cascade` name, after a
//                missing-api line in the same run
//   page-bug     everything else (`… of undefined` without such a `near`
//                included — old labels' lines are judged by hand)
//
// Lines are deduplicated by their whole text (message + location) first.
//
// Round 5 (docs/compat-round5.md D9 ④): rows with `r5` in a fourth field
// are the round-5 additions. `ApiList::parse` reads the rows up to round 5
// (the `js_api_*5` columns); `ApiList::parse_round4` leaves them out (the
// frozen round-4 columns). Round 6 (docs/compat-round6.md D9 ④, step 0
// P4): `r6` rows, read only by `ApiList::parse_round6` (the `*6` columns).

use std::collections::BTreeSet;

/// The list file, parsed.
#[derive(Debug, Default)]
pub struct ApiList {
    apis: BTreeSet<String>,
    props: BTreeSet<String>,
    cascades: BTreeSet<String>,
}

impl ApiList {
    /// `name<TAB>kind<TAB>note[<TAB>r5|r6]` lines; `#` comments and blanks
    /// skipped. Round 5's list: the rows without a round field and `r5`.
    pub fn parse(tsv: &str) -> Self {
        Self::parse_rows(tsv, 5)
    }

    /// The frozen round-4 list: rows without a round field.
    pub fn parse_round4(tsv: &str) -> Self {
        Self::parse_rows(tsv, 4)
    }

    /// Round 6's list: every row.
    pub fn parse_round6(tsv: &str) -> Self {
        Self::parse_rows(tsv, 6)
    }

    fn parse_rows(tsv: &str, max_round: u32) -> Self {
        let mut list = Self::default();
        for line in tsv.lines() {
            if line.starts_with('#') || line.trim().is_empty() {
                continue;
            }
            let mut fields = line.split('\t');
            let (Some(name), Some(kind)) = (fields.next(), fields.next()) else {
                continue;
            };
            let added_in = fields
                .nth(1)
                .and_then(|since| since.trim().strip_prefix('r')?.parse::<u32>().ok())
                .unwrap_or(4);
            if added_in > max_round {
                continue;
            }
            let name = name.trim().to_string();
            match kind.trim() {
                "api" => list.apis.insert(name),
                "prop" => list.props.insert(name),
                "cascade" => list.cascades.insert(name),
                _ => false,
            };
        }
        list
    }

    pub fn len(&self) -> usize {
        self.apis.len() + self.props.len() + self.cascades.len()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorKind {
    MissingApi(String),
    Cascade(String),
    PageBug,
}

/// The P4 columns for one console.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JsVerdict {
    /// The first `Uncaught` line's message: context prefix and location
    /// removed, 60 characters.
    pub first_error: Option<String>,
    /// The first line's kind (round 5 P3).
    pub first_kind: Option<ErrorKind>,
    /// The first line's API when it is a missing-api.
    pub first_missing_api: Option<String>,
    /// Every missing-api name, first-seen order, once each.
    pub any_missing_api: Vec<String>,
    pub missing_api: usize,
    pub page_bug: usize,
    pub cascade: usize,
    /// `Uncaught` lines after deduplication.
    pub uncaught_dedup: usize,
}

impl JsVerdict {
    /// Round 5 P3 `js_first_blocker`: the first `Uncaught` line's kind
    /// and API — `missing-api:NAME`, `cascade:NAME`, `page-bug`; empty
    /// without one.
    pub fn first_blocker(&self) -> String {
        match &self.first_kind {
            None => String::new(),
            Some(ErrorKind::MissingApi(name)) => format!("missing-api:{name}"),
            Some(ErrorKind::Cascade(name)) => format!("cascade:{name}"),
            Some(ErrorKind::PageBug) => "page-bug".into(),
        }
    }

    /// `missing-api:N,page-bug:N,cascade:N`.
    pub fn kinds(&self) -> String {
        format!(
            "missing-api:{},page-bug:{},cascade:{}",
            self.missing_api, self.page_bug, self.cascade
        )
    }
}

/// `console.txt` (`level<TAB>text` per line, as the probe writes it).
pub fn classify_console(console: &str, list: &ApiList) -> JsVerdict {
    let lines: Vec<&str> = console
        .lines()
        .filter_map(|line| line.split_once('\t').map(|(_, text)| text))
        .collect();
    classify_lines(&lines, list)
}

/// Console texts in console order (only `Uncaught …` ones count).
pub fn classify_lines(lines: &[&str], list: &ApiList) -> JsVerdict {
    let mut seen = BTreeSet::new();
    let mut verdict = JsVerdict::default();
    for text in lines.iter().filter(|t| t.starts_with("Uncaught")) {
        if !seen.insert(*text) {
            continue;
        }
        verdict.uncaught_dedup += 1;
        let message = message_of(text);
        let kind = kind_of(&message, list, verdict.missing_api > 0);
        if verdict.first_error.is_none() {
            verdict.first_error = Some(clip(&message, 60));
            verdict.first_kind = Some(kind.clone());
            if let ErrorKind::MissingApi(name) = &kind {
                verdict.first_missing_api = Some(name.clone());
            }
        }
        match kind {
            ErrorKind::MissingApi(name) => {
                verdict.missing_api += 1;
                if !verdict.any_missing_api.contains(&name) {
                    verdict.any_missing_api.push(name);
                }
            }
            ErrorKind::Cascade(_) => verdict.cascade += 1,
            ErrorKind::PageBug => verdict.page_bug += 1,
        }
    }
    verdict
}

/// `Uncaught in script: TypeError: x (near "a") at URL:1:2` → `TypeError: x (near "a")`.
pub fn message_of(text: &str) -> String {
    let body = match text.strip_prefix("Uncaught") {
        Some(rest) => match rest.split_once(": ") {
            Some((context, message))
                if context.trim_start().starts_with("in ") || context.is_empty() =>
            {
                message
            }
            _ => rest.trim_start_matches(':').trim_start(),
        },
        None => text,
    };
    // The location is the last ` at ` (URLs have no spaces; messages may
    // contain " at " themselves).
    match body.rsplit_once(" at ") {
        Some((message, location)) if !location.contains(' ') && location.contains(':') => {
            message.to_string()
        }
        _ => body.to_string(),
    }
}

pub fn kind_of(message: &str, list: &ApiList, after_missing_api: bool) -> ErrorKind {
    if message.contains("not a function") || message.contains("not a constructor") {
        if let Some(callee) = near(message) {
            let name = callee
                .trim_start_matches("new ")
                .rsplit('.')
                .next()
                .unwrap_or(callee)
                .trim();
            if list.apis.contains(name) {
                return ErrorKind::MissingApi(name.to_string());
            }
        }
        return ErrorKind::PageBug;
    }
    if message.contains("cannot read property") {
        // `a.X.b`: the read of `b` failed, so `X` was undefined / null.
        if let Some(name) = near(message).and_then(undefined_member)
            && list.props.contains(name)
        {
            return ErrorKind::MissingApi(name.to_string());
        }
        return ErrorKind::PageBug;
    }
    if let Some(name) = not_defined(message) {
        if list.apis.contains(name) {
            return ErrorKind::MissingApi(name.to_string());
        }
        if after_missing_api && list.cascades.contains(name) {
            return ErrorKind::Cascade(name.to_string());
        }
    }
    ErrorKind::PageBug
}

/// The `near "…"` callee.
fn near(message: &str) -> Option<&str> {
    let start = message.find("(near \"")? + "(near \"".len();
    let rest = &message[start..];
    Some(&rest[..rest.find('"')?])
}

/// `X` of a `near` excerpt `….X.b` (at least `a.X.b` — a bare `X.b` has
/// no member that was read).
fn undefined_member(near: &str) -> Option<&str> {
    let mut parts = near.rsplit('.');
    let _read = parts.next()?;
    let member = parts.next()?;
    parts.next()?;
    (!member.is_empty()).then_some(member)
}

/// `X` of `[ReferenceError: ]X is not defined`.
fn not_defined(message: &str) -> Option<&str> {
    let head = message.split(" is not defined").next()?;
    if head.len() == message.len() {
        return None;
    }
    let name = head.rsplit([' ', '\'', '"']).next()?;
    (!name.is_empty()).then_some(name)
}

fn clip(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((cut, _)) => text[..cut].to_string(),
        None => text.to_string(),
    }
}
