//! Minimal, RFC 5545-conformant iCalendar writer (all-day VEVENTs).

use crate::util::date::Date;

/// One all-day event.
#[derive(Debug, Clone, PartialEq)]
pub struct IcsEvent {
    pub uid: String,
    pub date: Date,
    pub summary: String,
    pub description: String,
    pub url: Option<String>,
}

/// Escape a TEXT value per RFC 5545 §3.3.11.
pub fn escape_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            other => out.push(other),
        }
    }
    out
}

/// Fold a content line to at most 75 octets per line (RFC 5545 §3.1).
/// Continuation lines start with a single space and never split a UTF-8 character.
pub fn fold_line(line: &str) -> String {
    if line.len() <= 75 {
        return line.to_string();
    }
    let mut out = String::new();
    let mut current = String::new();
    let mut current_len = 0usize;
    let mut first = true;
    for ch in line.chars() {
        let ch_len = ch.len_utf8();
        let limit = if first { 75 } else { 74 };
        if current_len + ch_len > limit {
            out.push_str(&current);
            out.push_str("\r\n ");
            current.clear();
            current_len = 0;
            first = false;
        }
        current.push(ch);
        current_len += ch_len;
    }
    out.push_str(&current);
    out
}

/// Build a complete VCALENDAR with CRLF line endings.
pub fn build_calendar(
    prodid: &str,
    cal_name: &str,
    dtstamp_utc: &str,
    events: &[IcsEvent],
) -> String {
    let mut lines: Vec<String> = vec![
        "BEGIN:VCALENDAR".to_string(),
        "VERSION:2.0".to_string(),
        format!("PRODID:{prodid}"),
        "CALSCALE:GREGORIAN".to_string(),
        "METHOD:PUBLISH".to_string(),
        format!("X-WR-CALNAME:{}", escape_text(cal_name)),
    ];
    for ev in events {
        let next = ev.date.add_days(1);
        lines.push("BEGIN:VEVENT".to_string());
        lines.push(format!("UID:{}", escape_text(&ev.uid)));
        lines.push(format!("DTSTAMP:{dtstamp_utc}"));
        lines.push(format!("DTSTART;VALUE=DATE:{}", ev.date.to_compact()));
        lines.push(format!("DTEND;VALUE=DATE:{}", next.to_compact()));
        lines.push(format!("SUMMARY:{}", escape_text(&ev.summary)));
        if !ev.description.is_empty() {
            lines.push(format!("DESCRIPTION:{}", escape_text(&ev.description)));
        }
        if let Some(url) = &ev.url {
            lines.push(format!("URL:{url}"));
        }
        lines.push("TRANSP:TRANSPARENT".to_string());
        lines.push("END:VEVENT".to_string());
    }
    lines.push("END:VCALENDAR".to_string());
    let mut out = String::new();
    for line in lines {
        out.push_str(&fold_line(&line));
        out.push_str("\r\n");
    }
    out
}

/// Deterministic UID: date + short ascii slug.
pub fn make_uid(date: Date, slug: &str, domain: &str) -> String {
    format!("{}-{}@{}", date.to_compact(), slug, domain)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_events() -> Vec<IcsEvent> {
        vec![
            IcsEvent {
                uid: make_uid(
                    Date::new(2027, 1, 5).unwrap(),
                    "move-in-report",
                    "korea-moving-mcp",
                ),
                date: Date::new(2027, 1, 5).unwrap(),
                summary: "전입신고 (기한 2027-01-19)".to_string(),
                description:
                    "주민센터 또는 정부24. 준비물: 신분증, 임대차계약서\n기한: 전입일부터 14일 이내"
                        .to_string(),
                url: Some("https://www.gov.kr/portal/onestopSvc/transferReport".to_string()),
            },
            IcsEvent {
                uid: make_uid(
                    Date::new(2027, 1, 19).unwrap(),
                    "move-in-deadline",
                    "korea-moving-mcp",
                ),
                date: Date::new(2027, 1, 19).unwrap(),
                summary: "전입신고 기한; 세미콜론, 쉼표 테스트".to_string(),
                description: String::new(),
                url: None,
            },
        ]
    }

    #[test]
    fn calendar_has_required_structure_and_crlf() {
        let ics = build_calendar(
            "-//korea-moving-mcp//korea-moving-mcp 0.1.0//KO",
            "이사 체크리스트",
            "20261231T000000Z",
            &sample_events(),
        );
        assert!(ics.starts_with("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n"));
        assert!(ics.ends_with("END:VCALENDAR\r\n"));
        assert_eq!(ics.matches("BEGIN:VEVENT").count(), 2);
        assert_eq!(ics.matches("END:VEVENT").count(), 2);
        assert!(ics.contains("DTSTART;VALUE=DATE:20270105\r\n"));
        assert!(ics.contains("DTEND;VALUE=DATE:20270106\r\n"));
        assert!(ics.contains("DTSTAMP:20261231T000000Z\r\n"));
        assert!(ics.contains("UID:20270105-move-in-report@korea-moving-mcp\r\n"));
        // no bare LF / CR
        for line in ics.split("\r\n") {
            assert!(!line.contains('\n') && !line.contains('\r'), "line: {line}");
        }
    }

    #[test]
    fn text_is_escaped() {
        let ics = build_calendar("p", "n", "20261231T000000Z", &sample_events());
        assert!(ics.contains("SUMMARY:전입신고 기한\\; 세미콜론\\, 쉼표 테스트"));
        assert!(
            ics.contains("기한: 전입일부터 14일 이내")
                || ics.contains("기한: 전입일부터 14일 이내")
        );
        // newline became literal \n and the line continued with a folding space.
        assert!(ics.contains("\\n"));
    }

    #[test]
    fn long_lines_fold_at_75_octets_without_splitting_utf8() {
        let long = format!("SUMMARY:{}", "가나다라마바사아자차".repeat(10)); // 10 * 30 bytes + 8
        let folded = fold_line(&long);
        for (i, part) in folded.split("\r\n").enumerate() {
            assert!(part.len() <= 75, "line {i} is {} bytes", part.len());
            if i > 0 {
                assert!(part.starts_with(' '));
            }
        }
        let unfolded: String = folded
            .split("\r\n")
            .map(|p| p.strip_prefix(' ').unwrap_or(p))
            .collect::<Vec<_>>()
            .join("");
        // The first line keeps its prefix; continuation lines lose exactly one folding space.
        assert!(unfolded.ends_with(&"가나다라마바사아자차".repeat(10)));
        assert!(fold_line("SHORT:ok") == "SHORT:ok");
    }

    #[test]
    fn escape_handles_backslash_semicolon_comma_newline() {
        assert_eq!(escape_text("a\\b;c,d\ne"), "a\\\\b\\;c\\,d\\ne");
    }
}
