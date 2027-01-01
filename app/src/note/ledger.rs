use kestrel_base::{hex, sha256};
use kestrel_md::{Kind, cells, parse};
use kestrel_proto::{Verdict, clean_item};
use kestrel_vault::fold;
use std::ops::Range;

const TYPE: &str = "ledger";
const COLUMNS: [&str; 5] = ["번호", "원문", "판정 기준", "상태", "증거"];
const MAX_ITEMS: usize = 1_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Item {
    pub(crate) name: String,
    pub(crate) told: String,
    pub(crate) standard: String,
    pub(crate) verdict: Verdict,
    pub(crate) evidence: String,
    pub(crate) line: Range<usize>,
    written: String,
}

fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut slashes = 0;
    for ch in text.chars() {
        if ch == '|' && slashes % 2 == 0 {
            out.push('\\');
        }
        slashes = if ch == '\\' { slashes + 1 } else { 0 };
        out.push(ch);
    }
    if slashes % 2 == 1 {
        out.push('\\');
    }
    out
}

fn raw(source: &str, line: Range<usize>) -> Vec<&str> {
    let cells = cells(source, line).into_iter();
    cells
        .map(|cell| source.get(cell).unwrap_or_default().trim())
        .collect()
}

fn item(source: &str, line: Range<usize>) -> Option<Item> {
    let mut cells = raw(source, line.clone()).into_iter();
    let mut next = || cells.next().unwrap_or_default().to_owned();
    Some(Item {
        name: clean_item(&next())?.to_owned(),
        told: next(),
        standard: next(),
        verdict: Verdict::named(&next()).unwrap_or(Verdict::Unverified),
        evidence: next(),
        written: source.get(line.clone())?.to_owned(),
        line,
    })
}

fn rows(source: &str, table: Range<usize>) -> Option<Vec<Item>> {
    let mut at = table.start;
    let lines = source.get(table)?.split_inclusive('\n');
    let mut lines = lines.map(|line| {
        let start = at;
        at += line.len();
        start..start + line.trim_end_matches(['\r', '\n']).len()
    });
    if raw(source, lines.next()?) != COLUMNS {
        return None;
    }
    lines.next()?;
    let items = lines.filter_map(|line| item(source, line));
    Some(items.take(MAX_ITEMS).collect())
}

pub(crate) fn read(source: &str) -> Option<Vec<Item>> {
    let document = parse(source).ok()?;
    let properties = document.properties(source);
    let mut kinds = properties.iter().filter(|one| one.name == "type");
    if !kinds.any(|one| fold(&one.value.to_string()) == TYPE) {
        return None;
    }
    let tables = document.blocks.iter();
    let mut tables = tables.filter(|block| matches!(block.kind, Kind::Table { .. }));
    tables.find_map(|table| rows(source, table.source.clone()))
}

impl Item {
    pub(crate) fn digest(&self) -> String {
        let Self {
            name,
            told,
            standard,
            evidence,
            ..
        } = self;
        let parts = [name, told, standard, self.verdict.name(), evidence];
        hex::encode(&sha256::digest(parts.join("\0").as_bytes()))
    }

    pub(crate) fn judged(
        &self,
        source: &str,
        verdict: Verdict,
        evidence: &str,
    ) -> Option<(String, Self)> {
        let evidence = escaped(evidence);
        let parts = raw(source, self.line.clone());
        let cell = |at: usize| parts.get(at).copied().unwrap_or_default();
        let own = [cell(0), cell(1), cell(2), verdict.name(), &evidence];
        let more = parts.get(own.len()..).unwrap_or_default();
        let parts = [&own[..], more].concat();
        let row = format!("| {} |", parts.join(" | "));
        let (before, after) = (source.get(..self.line.start)?, source.get(self.line.end..)?);
        let text = [before, &row, after].concat();
        let mut items = read(&text)?.into_iter();
        let made = items.find(|one| one.line.start == self.line.start)?;
        let same = made.name == self.name && made.told == self.told;
        let same = same && made.standard == self.standard && made.verdict == verdict;
        (same && made.evidence == evidence).then_some((row, made))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kestrel_base::rng::Rng;

    const HEAD: &str = "---\ntype: Ledger\n---\n\n# 원장\n\n| 번호 | 원문 | 판정 기준 | 상태 | 증거 |\n|---|---|---|---|---|\n";

    fn seen(source: &str) -> Vec<(String, Verdict, String)> {
        let items = read(source).unwrap().into_iter();
        items
            .map(|one| (one.name, one.verdict, one.evidence))
            .collect()
    }

    #[test]
    fn items_are_read_from_the_first_table_with_the_right_columns() {
        let other = "| a | b |\n|---|---|\n| K9 | x |\n\n";
        let source = HEAD.replace("| 번호", &format!("{other}| 번호"))
            + "| K1 | 표를 \\| 그려 | 보인다 | pass | 사진 |\n| K2 | 둘 |\n|  | 이름 없음 | | PASS | |\n| K3 | 셋 | 된다 | 글쎄 | |\n\n| 번호 | 원문 | 판정 기준 | 상태 | 증거 |\n|---|---|---|---|---|\n| K4 | | | | |\n";
        let none = String::new();
        assert_eq!(
            seen(&source),
            [
                ("K1".into(), Verdict::Pass, "사진".into()),
                ("K2".into(), Verdict::Unverified, none.clone()),
                ("K3".into(), Verdict::Unverified, none),
            ]
        );
        for plain in [
            source.replace("type: Ledger", "type: note"),
            source.replace("---\ntype: Ledger\n---\n", ""),
            source.replace("판정 기준", "기준"),
        ] {
            assert_eq!(read(&plain), None);
        }
    }

    #[test]
    fn a_verdict_changes_only_its_own_row() {
        let source = HEAD.to_owned()
            + "|K1|하나|된다|FAIL|옛것|\n| K2 | 둘 |\n|K3|셋|된다|FAIL||메모|`a\\|b`|\n\n끝\n";
        let items = read(&source).unwrap();
        let (row, made) = items[0]
            .judged(&source, Verdict::Pass, "a|b \\| c\\")
            .unwrap();
        assert_eq!(row, "| K1 | 하나 | 된다 | PASS | a\\|b \\| c\\\\ |");
        assert_ne!(made.digest(), items[0].digest());
        let (row, _) = items[1].judged(&source, Verdict::Blocked, "").unwrap();
        assert_eq!(row, "| K2 | 둘 |  | BLOCKED |  |");
        let (row, _) = items[2].judged(&source, Verdict::Pass, "봄").unwrap();
        assert_eq!(row, "| K3 | 셋 | 된다 | PASS | 봄 | 메모 | `a\\|b` |");
    }

    #[test]
    fn any_evidence_stays_inside_its_cell() {
        let mut rng = Rng::from_seed(7);
        let parts = ["|", "\\", "a", " ", "`", "[[", "]]", "가", "*", "<", "--"];
        for _ in 0..4_000 {
            let mut word = |most: u64| -> String {
                let count = rng.below(most);
                let parts = (0..count).map(|_| parts[rng.below(parts.len() as u64) as usize]);
                parts.collect::<String>().trim().to_owned()
            };
            let row =
                |name: &str, told: &str| format!("| {name} | {} | 된다 | | |\n", escaped(told));
            let source = [HEAD, &row("K1", &word(6)), &row("K2", &word(6))].concat();
            let items = read(&source).unwrap();
            let evidence = word(9);
            let (row, made) = items[0].judged(&source, Verdict::Fail, &evidence).unwrap();
            let mut text = source.clone();
            text.replace_range(items[0].line.clone(), &row);
            let after = read(&text).unwrap();
            assert_eq!(after[0], made, "{evidence:?}");
            assert_eq!(after[1].digest(), items[1].digest(), "{evidence:?}");
        }
    }
}
