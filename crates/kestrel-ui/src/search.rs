use crate::Row;
use kestrel_text::hangul::{initials_query, matches_initials, to_nfc};

pub fn search(rows: &[Row], query: &str) -> Vec<Row> {
    let query = to_nfc(query.trim()).to_ascii_lowercase();
    let initials = initials_query(&query);
    let matches = |title: &str| {
        let title = to_nfc(title);
        initials.as_ref().map_or_else(
            || title.to_ascii_lowercase().contains(&query),
            |initials| matches_initials(&title, initials),
        )
    };
    rows.iter()
        .filter(|row| row.enabled && matches(&row.title))
        .cloned()
        .collect()
}
