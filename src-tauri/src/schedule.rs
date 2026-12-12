//! Prescription parsing: Indian shorthand (1-0-1, OD, BD, TDS ...) and OCR text.
//!
//! Nothing here is ever saved on its own. Every parse result is shown to the
//! user, who must check and confirm it before a schedule becomes active.

use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};

/// Named times of day. The actual clock time for each comes from Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Slot {
    Morning,
    Afternoon,
    Evening,
    Night,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SlotDose {
    pub slot: Slot,
    /// Quantity per dose as written, e.g. "1", "1/2", "2".
    pub qty: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct NotationResult {
    pub slots: Vec<SlotDose>,
    /// SOS / PRN: take only when needed, so nothing is scheduled.
    pub as_needed: bool,
    /// "before", "after" or "" when the notation says nothing about food.
    pub meal: String,
    /// Plain-language meaning, shown to the user for checking.
    pub meaning: String,
    pub recognised: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Suggestion {
    pub form: String,
    pub name: String,
    pub strength: String,
    pub notation: String,
    pub meal: String,
    pub days: Option<u32>,
    /// The original line, so the user can compare against the paper.
    pub source_line: String,
}

static DIGIT_PATTERN: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"^\s*(\d+(?:\.\d+)?|½|1/2)(?:\s*[-–]\s*(\d+(?:\.\d+)?|½|1/2)){2,3}\s*$").unwrap()
});
static DIGIT_ANYWHERE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?:^|[\s(])((?:\d(?:\.\d)?|½|1/2)(?:\s*[-–]\s*(?:\d(?:\.\d)?|½|1/2)){2,3})(?:$|[\s)])").unwrap()
});
static PART: Lazy<Regex> = Lazy::new(|| Regex::new(r"\d+(?:\.\d+)?|½|1/2").unwrap());
static FREQ_WORD: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\b(OD|QD|BD|BID|TDS|TID|QID|QDS|HS|SOS|PRN|ONCE DAILY|TWICE DAILY|THRICE DAILY)\b").unwrap()
});
static FORM: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)^\s*(?:\d+[.)]\s*)?(TAB(?:LET)?S?|CAP(?:SULE)?S?|SYP|SYR(?:UP)?|INJ|DROPS?|OINT(?:MENT)?)\.?\s+").unwrap()
});
static STRENGTH: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\b(\d+(?:\.\d+)?\s*(?:mg|mcg|g|ml|iu|%))\b").unwrap()
});
static DAYS: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)(?:[x×*]\s*(\d{1,3})\s*(?:days?|d)\b|\bfor\s+(\d{1,3})\s*days?\b|\b(\d{1,3})\s*days?\b)").unwrap()
});
static BEFORE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)\b(AC|before\s+(?:food|meals?|breakfast|lunch|dinner)|empty\s+stomach)\b").unwrap());
static AFTER: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)\b(PC|after\s+(?:food|meals?|breakfast|lunch|dinner))\b").unwrap());

fn qty_text(raw: &str) -> String {
    match raw {
        "½" | "1/2" | "0.5" => "1/2".to_string(),
        other => other.to_string(),
    }
}

fn slot_name(s: Slot) -> &'static str {
    match s {
        Slot::Morning => "morning",
        Slot::Afternoon => "afternoon",
        Slot::Evening => "evening",
        Slot::Night => "night",
    }
}

fn describe(slots: &[SlotDose], as_needed: bool, meal: &str) -> String {
    if as_needed {
        return "Only when needed (no fixed time)".into();
    }
    if slots.is_empty() {
        return String::new();
    }
    let parts: Vec<String> = slots
        .iter()
        .map(|s| format!("{} in the {}", s.qty, slot_name(s.slot)))
        .collect();
    let mut text = parts.join(", ");
    match meal {
        "before" => text.push_str(", before food"),
        "after" => text.push_str(", after food"),
        _ => {}
    }
    text
}

/// Parse a dosing notation such as "1-0-1", "BD", "TDS PC", "1-1-1-1", "HS".
pub fn parse_notation(input: &str) -> NotationResult {
    let text = input.trim();
    let upper = text.to_uppercase();
    let mut meal = String::new();
    if BEFORE.is_match(text) {
        meal = "before".into();
    } else if AFTER.is_match(text) {
        meal = "after".into();
    }

    let one = |slot| SlotDose { slot, qty: "1".into() };
    let mut slots: Vec<SlotDose> = Vec::new();
    let mut as_needed = false;
    let mut recognised = true;

    // Strip food words so "1-0-1 PC" still matches the digit pattern.
    let core = BEFORE.replace_all(&AFTER.replace_all(text, ""), "").trim().to_string();

    if DIGIT_PATTERN.is_match(&core) {
        let parts: Vec<String> = PART.find_iter(&core).map(|m| qty_text(m.as_str())).collect();
        let order: &[Slot] = if parts.len() == 4 {
            &[Slot::Morning, Slot::Afternoon, Slot::Evening, Slot::Night]
        } else {
            &[Slot::Morning, Slot::Afternoon, Slot::Night]
        };
        for (qty, slot) in parts.iter().zip(order.iter()) {
            if qty != "0" && qty != "0.0" {
                slots.push(SlotDose { slot: *slot, qty: qty.clone() });
            }
        }
    } else if let Some(m) = FREQ_WORD.find(&upper) {
        match m.as_str() {
            "OD" | "QD" | "ONCE DAILY" => slots.push(one(Slot::Morning)),
            "BD" | "BID" | "TWICE DAILY" => {
                slots.push(one(Slot::Morning));
                slots.push(one(Slot::Night));
            }
            "TDS" | "TID" | "THRICE DAILY" => {
                slots.push(one(Slot::Morning));
                slots.push(one(Slot::Afternoon));
                slots.push(one(Slot::Night));
            }
            "QID" | "QDS" => {
                slots.push(one(Slot::Morning));
                slots.push(one(Slot::Afternoon));
                slots.push(one(Slot::Evening));
                slots.push(one(Slot::Night));
            }
            "HS" => slots.push(one(Slot::Night)),
            "SOS" | "PRN" => as_needed = true,
            _ => recognised = false,
        }
    } else {
        recognised = false;
    }

    let meaning = if recognised { describe(&slots, as_needed, &meal) } else { String::new() };
    NotationResult { slots, as_needed, meal, meaning, recognised }
}

fn normalise_form(raw: &str) -> String {
    let u = raw.to_uppercase();
    if u.starts_with("TAB") {
        "Tablet"
    } else if u.starts_with("CAP") {
        "Capsule"
    } else if u.starts_with("SY") {
        "Syrup"
    } else if u.starts_with("INJ") {
        "Injection"
    } else if u.starts_with("DROP") {
        "Drops"
    } else if u.starts_with("OINT") {
        "Ointment"
    } else {
        "Tablet"
    }
    .to_string()
}

/// Turn OCR text from a prescription into editable suggestions, one per
/// medicine line. Lines that look like neither a medicine nor a dosing
/// instruction are skipped.
pub fn parse_prescription(text: &str) -> Vec<Suggestion> {
    // Common OCR slip: "ml" read as "mI" or "m1".
    static ML_FIX: Lazy<Regex> = Lazy::new(|| Regex::new(r"(\d)\s*m[I1|]\b").unwrap());
    let text = ML_FIX.replace_all(text, "${1} ml");
    let mut out = Vec::new();
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.len() < 3 {
            continue;
        }
        let form_match = FORM.captures(line);
        let digit = DIGIT_ANYWHERE.captures(line).map(|c| c.get(1).unwrap());
        let word = FREQ_WORD.find(line);
        if form_match.is_none() && digit.is_none() && word.is_none() {
            continue;
        }

        let mut s = Suggestion { source_line: line.to_string(), ..Default::default() };
        let mut rest_start = 0;
        if let Some(c) = &form_match {
            s.form = normalise_form(c.get(1).unwrap().as_str());
            rest_start = c.get(0).unwrap().end();
        } else {
            s.form = "Tablet".into();
        }

        // Name runs from after the form word to the first strength/notation/day token.
        let rest = &line[rest_start..];
        let mut cut = rest.len();
        for pos in [
            STRENGTH.find(rest).map(|m| m.start()),
            DIGIT_ANYWHERE.captures(rest).map(|c| c.get(1).unwrap().start()),
            FREQ_WORD.find(rest).map(|m| m.start()),
            DAYS.find(rest).map(|m| m.start()),
            BEFORE.find(rest).map(|m| m.start()),
            AFTER.find(rest).map(|m| m.start()),
        ]
        .into_iter()
        .flatten()
        {
            cut = cut.min(pos);
        }
        s.name = rest[..cut]
            .trim()
            .trim_matches(|c: char| c == '-' || c == ',' || c == ':' || c == '.')
            .trim()
            .to_string();
        if s.name.is_empty() && form_match.is_none() {
            // A bare instruction line with no medicine name: skip it.
            continue;
        }
        if let Some(m) = STRENGTH.find(rest) {
            s.strength = m.as_str().to_string();
        }
        if let Some(d) = digit {
            s.notation = d.as_str().replace('–', "-").replace(' ', "");
        } else if let Some(w) = word {
            s.notation = w.as_str().to_uppercase();
        }
        if BEFORE.is_match(line) {
            s.meal = "before".into();
        } else if AFTER.is_match(line) {
            s.meal = "after".into();
        }
        if let Some(c) = DAYS.captures(line) {
            let n = c.get(1).or(c.get(2)).or(c.get(3)).unwrap().as_str();
            s.days = n.parse().ok();
        }
        out.push(s);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slots(r: &NotationResult) -> Vec<(Slot, String)> {
        r.slots.iter().map(|s| (s.slot, s.qty.clone())).collect()
    }

    #[test]
    fn digit_notation_three_part() {
        let r = parse_notation("1-0-1");
        assert!(r.recognised);
        assert_eq!(slots(&r), vec![(Slot::Morning, "1".into()), (Slot::Night, "1".into())]);
    }

    #[test]
    fn digit_notation_half_and_four_part() {
        let r = parse_notation("½-0-½");
        assert_eq!(slots(&r), vec![(Slot::Morning, "1/2".into()), (Slot::Night, "1/2".into())]);
        let r = parse_notation("1-1-1-1");
        assert_eq!(r.slots.len(), 4);
        assert_eq!(r.slots[2].slot, Slot::Evening);
    }

    #[test]
    fn abbreviations() {
        assert_eq!(parse_notation("OD").slots.len(), 1);
        assert_eq!(parse_notation("bd").slots.len(), 2);
        let tds = parse_notation("TDS PC");
        assert_eq!(tds.slots.len(), 3);
        assert_eq!(tds.meal, "after");
        assert_eq!(parse_notation("HS").slots[0].slot, Slot::Night);
        let sos = parse_notation("SOS");
        assert!(sos.as_needed && sos.slots.is_empty());
    }

    #[test]
    fn food_words_with_digits() {
        let r = parse_notation("1-0-1 before food");
        assert_eq!(r.meal, "before");
        assert_eq!(r.slots.len(), 2);
        assert!(r.meaning.contains("before food"));
    }

    #[test]
    fn unknown_notation() {
        assert!(!parse_notation("whenever").recognised);
    }

    #[test]
    fn prescription_lines() {
        let text = "Dr. Sharma Clinic\n\
                    1. Tab Metformin 500 mg 1-0-1 PC x 30 days\n\
                    2) Cap Omeprazole 20mg OD AC for 14 days\n\
                    Syp Cough-Ex 10 mI TDS\n\
                    Review after 2 weeks";
        let s = parse_prescription(text);
        assert_eq!(s.len(), 3, "{s:#?}");
        assert_eq!(s[0].form, "Tablet");
        assert_eq!(s[0].name, "Metformin");
        assert_eq!(s[0].strength, "500 mg");
        assert_eq!(s[0].notation, "1-0-1");
        assert_eq!(s[0].meal, "after");
        assert_eq!(s[0].days, Some(30));
        assert_eq!(s[1].form, "Capsule");
        assert_eq!(s[1].name, "Omeprazole");
        assert_eq!(s[1].notation, "OD");
        assert_eq!(s[1].meal, "before");
        assert_eq!(s[1].days, Some(14));
        assert_eq!(s[2].form, "Syrup");
        assert_eq!(s[2].name, "Cough-Ex");
        assert_eq!(s[2].notation, "TDS");
        assert_eq!(s[2].strength, "10 ml");
    }
}
