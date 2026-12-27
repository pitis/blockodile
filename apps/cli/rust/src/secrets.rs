//! Finds secrets in text, and masks them. The engine's `JQ_REDACT` (`autopilot.sh`) has the same shapes.

use crate::js::{Re, re};
use std::sync::LazyLock;

/// A secret's type and where it is, in bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Secret {
    pub kind: &'static str,
    pub start: usize,
    pub end: usize,
}

// Table order is priority: on overlap the earlier pattern wins (anthropic before openai).
static PATTERNS: LazyLock<[(&str, Re); 9]> = LazyLock::new(|| {
    [
        // Whole block, header to footer; no footer means to the end of the text.
        (
            "private-key",
            r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----[\s\S]*?(?:-----END [A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----|$)",
        ),
        ("aws-access-key", r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b"),
        ("github-token", r"\b(?:gh[pousr]_[A-Za-z0-9]{36}|github_pat_[A-Za-z0-9_]{22,})\b"),
        ("stripe-live-key", r"\b(?:sk|rk)_live_[A-Za-z0-9]{16,}\b"),
        ("slack-token", r"\bxox[abprs]-[A-Za-z0-9-]{10,}"),
        ("anthropic-key", r"\bsk-ant-[A-Za-z0-9_-]{20,}"),
        ("openai-key", r"\bsk-(?:proj-|svcacct-)?[A-Za-z0-9_-]{20,}"),
        ("google-api-key", r"\bAIza[0-9A-Za-z_-]{35}\b"),
        // A match starts only where a run of [\w-] starts, or it would be quadratic; `skip` is what
        // comes before the secret in that run.
        (
            "jwt",
            r"(?<![\w-])(?=[\w-]*\.eyJ[\w-]{10,}\.[\w-]{10})(?<skip>(?:\w*-)*?)eyJ[\w-]{10,}\.eyJ[\w-]{10,}\.[\w-]{10,}",
        ),
    ]
    .map(|(kind, pattern)| (kind, Re::new(pattern, "")))
});

pub fn find_secrets(text: &str) -> Vec<Secret> {
    let mut kept: Vec<Secret> = Vec::new();
    for (kind, re) in PATTERNS.iter() {
        // Kept spans are sorted and disjoint, and matches come in ascending order: one sweep.
        let mut added = Vec::new();
        let mut k = 0;
        for m in re.all(text) {
            let start = m.range().start + m.named("skip").map_or(0, str::len);
            let end = m.range().end;
            while kept.get(k).is_some_and(|s| s.end <= start) {
                k += 1;
            }
            if kept.get(k).is_none_or(|s| end <= s.start) {
                added.push(Secret { kind, start, end });
            }
        }
        kept.append(&mut added);
        kept.sort_by_key(|s| s.start);
    }
    kept
}

fn mask(text: &str) -> String {
    let mut out = String::new();
    let mut at = 0;
    for m in find_secrets(text) {
        out.push_str(&text[at..m.start]);
        out.push_str(&format!("[REDACTED:{}]", m.kind));
        at = m.end;
    }
    out + &text[at..]
}

/// At most `max` characters (UTF-16 units, as JavaScript counts) around the first marker.
fn fit(text: String, max: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    if units.len() <= max {
        return text;
    }
    // Counted on from the last marker: a large paste can hold thousands.
    let (mut at, mut count) = (0, 0);
    let mut offset = |byte: usize| {
        count += text[at..byte].encode_utf16().count();
        at = byte;
        count
    };
    let markers: Vec<(usize, usize)> = re!(r"\[REDACTED:[a-z-]+\]")
        .all(&text)
        .map(|m| (offset(m.range().start), offset(m.range().end)))
        .collect();
    let first = markers.first();
    let from = first.map_or(0, |m| m.0.saturating_sub(max / 3));
    let mut to = units.len().min(from + max - usize::from(from > 0));
    if to < units.len() {
        to -= 1; // room for the trailing ellipsis
        if let Some(cut) = markers.iter().find(|(s, e)| *s < to && *e > to)
            && first.is_none_or(|f| cut.0 >= f.1)
        {
            to = cut.0;
        }
    }
    let ellipsis = |cut: bool| if cut { "…" } else { "" };
    format!(
        "{}{}{}",
        ellipsis(from > 0),
        String::from_utf16_lossy(units.get(from..to).unwrap_or_default()),
        ellipsis(to < units.len())
    )
}

/// `redact_within` as every message and log line uses it.
pub fn redact(text: &str) -> String {
    redact_within(text, 300, 10)
}

/// Masks every secret, fits the result into `max` characters, then checks again: a cut makes a word
/// edge, which can create a match the text did not have. What is still found after `passes` more
/// goes becomes `[REDACTED]`, all of it.
pub fn redact_within(text: &str, max: usize, passes: usize) -> String {
    let mut out = fit(mask(text), max);
    for _ in 0..passes {
        if find_secrets(&out).is_empty() {
            return out;
        }
        out = fit(mask(&out), max);
    }
    if find_secrets(&out).is_empty() {
        out
    } else {
        "[REDACTED]".into()
    }
}
