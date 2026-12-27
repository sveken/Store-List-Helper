use mail_parser::{MessageParser, PartType};
use regex::Regex;

use super::{Line, ParsedOrder};

pub(super) fn parse_eml(bytes: &[u8]) -> Result<ParsedOrder, String> {
    let message = MessageParser::default()
        .parse(bytes)
        .ok_or("Could not read this email. Try pasting the order text.")?;

    // An HTML alternative can repeat the order or lose row boundaries when converted.
    if message.text_body_count() > 1 {
        return Err("This email has multiple message bodies. Paste just one order.".into());
    }
    let Some(part) = message.text_part(0) else {
        return Err("No email body found. Try pasting the order text.".into());
    };
    let PartType::Text(text) = &part.body else {
        return Err("No plain text version found. Try pasting the order text.".into());
    };
    if part.is_encoding_problem {
        return Err("Could not decode the email body. Try pasting the order text.".into());
    }
    parse_text(text)
}

pub(super) fn parse_text(text: &str) -> Result<ParsedOrder, String> {
    let item = Regex::new(r"^([+-]?[0-9][0-9.,]*)\s*[xX×]\s*(.*)$").unwrap();
    let bad_quantity = Regex::new(r"^(?:\S+\s+)?[xX×](?:\s|$)").unwrap();
    let details = Regex::new(r"^(.*?)\s*\(([^,()]*),(.*)\)$").unwrap();
    let mut order = ParsedOrder::default();
    let mut footer = None;
    for (index, raw) in text.lines().enumerate() {
        let number = index + 1;
        let line = raw
            .trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '>' | '\u{feff}'))
            .trim_end();
        if let Some((label, value)) = line.split_once(':')
            && label.trim().eq_ignore_ascii_case("total")
        {
            if footer.is_some() {
                return Err("Found multiple order totals. Paste just one order.".into());
            }
            footer = Some(value.trim());
            continue;
        }
        let Some(row) = item.captures(line) else {
            if bad_quantity.is_match(line) {
                return Err(format!("Check the quantity before the x on line {number}."));
            }
            continue;
        };
        if footer.is_some() {
            return Err(format!(
                "Found an item after the total on line {number}. Paste just one order."
            ));
        }
        let quantity = row[1]
            .parse::<u32>()
            .ok()
            .filter(|q| *q <= 9999)
            .ok_or_else(|| format!("Line {number} needs a whole quantity from 0 to 9999."))?;
        let description = row[2].trim();
        if description.matches('(').count() != description.matches(')').count() {
            return Err(format!("Check the parentheses on line {number}."));
        }
        let (name, code, size) = match details.captures(description) {
            Some(fields) => (
                fields[1].trim().to_owned(),
                fields[2].trim().to_owned(),
                fields[3].trim().to_owned(),
            ),
            None => (description.to_owned(), String::new(), String::new()),
        };
        if name.is_empty() {
            return Err(format!("Missing product name on line {number}."));
        }
        if quantity > 0 {
            order.lines.push(Line {
                name,
                code,
                size,
                quantity,
                special: false,
                location: format!("Line {number}"),
                ..Line::default()
            });
        }
    }
    if order.lines.is_empty() {
        return Err(
            "No positive order quantities found. Use one item per line, e.g. 2 x Rolls.".into(),
        );
    }
    if let Some(value) = footer {
        check_total(value, &mut order);
    }
    let days = delivery_days(text);
    if days.len() > 1 {
        order.warnings.push(format!(
            "The email mentions {} for delivery. Confirm the day before applying.",
            days.join(" and ")
        ));
    }
    Ok(order)
}

fn check_total(value: &str, order: &mut ParsedOrder) {
    let totals = Regex::new(r"(?i)^([0-9]+)\s*lines?\s*,\s*([0-9]+)\s*packs?$").unwrap();
    let expected = totals.captures(value).and_then(|fields| {
        Some((
            fields[1].parse::<usize>().ok()?,
            fields[2].parse::<u64>().ok()?,
        ))
    });
    let Some((lines, packs)) = expected else {
        order
            .warnings
            .push("Could not read the email total. Check quantities.".into());
        return;
    };
    let count = order.lines.len();
    let sum: u64 = order
        .lines
        .iter()
        .map(|line| u64::from(line.quantity))
        .sum();
    if (count, sum) != (lines, packs) {
        order.warnings.push(format!(
            "The email total is {lines} lines, {packs} packs. Read {count} lines, {sum} packs. Check the order."
        ));
    }
}

fn delivery_days(text: &str) -> Vec<&'static str> {
    let weekdays = Regex::new(
        r"\b(?:mon(?:day)?|tue(?:sday)?|wed(?:nesday)?|thu(?:rsday)?|fri(?:day)?|sat(?:urday)?|sun(?:day)?)\b",
    ).unwrap();
    let lower = text.to_ascii_lowercase();
    let mut days = Vec::new();
    for line in lower.lines().filter(|line| line.contains("deliver")) {
        for weekday in weekdays.find_iter(line) {
            let day = match &weekday.as_str()[..3] {
                "mon" => "Monday",
                "tue" => "Tuesday",
                "wed" => "Wednesday",
                "thu" => "Thursday",
                "fri" => "Friday",
                "sat" => "Saturday",
                "sun" => "Sunday",
                _ => continue,
            };
            if !days.contains(&day) {
                days.push(day);
            }
        }
    }
    days
}

#[cfg(test)]
mod tests;
