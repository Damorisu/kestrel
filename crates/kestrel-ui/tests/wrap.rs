#![cfg(test)]

use kestrel_base::rng::Rng;
use kestrel_ui::{
    Face, Fixed, Font, Measure, PieceKind, Span, Widths, WrappedRow, mark_label, wrap,
};

fn font(face: Face) -> Font {
    Font::new(face, 15.0).unwrap()
}

fn rows(text: &str, columns: usize) -> Vec<String> {
    let spans = [Span {
        text,
        font: font(Face::System),
    }];
    let wrapped = wrap(&spans, columns as f64 * 8.0, &Fixed, &mut Widths::default()).unwrap();
    wrapped.iter().map(|row| shown(&spans, row)).collect()
}

fn shown(spans: &[Span<'_>], row: &WrappedRow) -> String {
    let text = |span: usize| spans[span].text;
    let pieces = row.pieces.iter();
    pieces.map(|p| &text(p.span)[p.range.clone()]).collect()
}

#[test]
fn words_move_whole_and_spaces_hang() {
    assert_eq!(rows("one two three", 8), ["one two ", "three"]);
    assert_eq!(rows("one two   three", 7), ["one two   ", "three"]);
    assert_eq!(rows("노트를 열어 고친다", 6), ["노트를 열어 ", "고친다"]);
    assert_eq!(rows("", 8), [""]);
    assert_eq!(rows("a\nb\r\n", 8), ["a", "b", ""]);
}

#[test]
fn han_and_kana_break_anywhere_but_not_around_punctuation() {
    assert_eq!(rows("漢字漢字漢字", 4), ["漢字漢字", "漢字"]);
    assert_eq!(rows("漢字漢。字", 3), ["漢字", "漢。字"]);
    assert_eq!(rows("漢字（漢字）", 3), ["漢字", "（漢", "字）"]);
    assert_eq!(rows("漢字漢, 字", 3), ["漢字", "漢, ", "字"]);
    assert_eq!(rows("don't stop.", 6), ["don't ", "stop."]);
}

#[test]
fn long_words_are_cut_between_graphemes() {
    assert_eq!(rows("ab abcdefgh i", 4), ["ab ", "abcd", "efgh ", "i"]);
    assert_eq!(
        rows("e\u{301}e\u{301}e\u{301}", 2),
        ["e\u{301}e\u{301}", "e\u{301}"]
    );
    let long = "가".repeat(200);
    assert_eq!(
        rows(&long, 90),
        ["가".repeat(90), "가".repeat(90), "가".repeat(20)]
    );
}

#[test]
fn a_word_across_spans_stays_together() {
    let spans = [
        Span {
            text: "값은 ",
            font: font(Face::System),
        },
        Span {
            text: "굵은",
            font: font(Face::Emphasis),
        },
        Span {
            text: "글이다",
            font: font(Face::System),
        },
    ];
    let wrapped = wrap(&spans, 6.0 * 8.0, &Fixed, &mut Widths::default()).unwrap();
    let lines: Vec<_> = wrapped.iter().map(|row| shown(&spans, row)).collect();
    assert_eq!(lines, ["값은 ", "굵은글이다"]);
    assert_eq!(wrapped[1].pieces.len(), 2);
    assert_eq!(wrapped[1].pieces[1].x, 16.0);
    assert_eq!((wrapped[0].width, wrapped[1].width), (16.0, 40.0));
}

#[test]
fn tabs_stop_every_four_columns_and_marks_are_labelled() {
    let text = "a\tb\u{202E}c";
    let spans = [Span {
        text,
        font: font(Face::Mono),
    }];
    let row = wrap(&spans, 400.0, &Fixed, &mut Widths::default()).unwrap();
    let kinds: Vec<_> = row[0]
        .pieces
        .iter()
        .map(|p| (p.kind, p.x, p.width))
        .collect();
    let label = mark_label("\u{202E}").unwrap();
    assert_eq!(label, "<U+202E>");
    assert_eq!(
        kinds,
        [
            (PieceKind::Text, 0.0, 8.0),
            (PieceKind::Tab, 8.0, 24.0),
            (PieceKind::Text, 32.0, 8.0),
            (PieceKind::Mark, 40.0, 64.0),
            (PieceKind::Text, 104.0, 8.0),
        ]
    );
}

#[test]
fn oversized_graphemes_become_marks() {
    let text = format!("a{}b", "\u{301}".repeat(200_000));
    let spans = [Span {
        text: &text,
        font: font(Face::System),
    }];
    let rows = wrap(&spans, 400.0, &Fixed, &mut Widths::default()).unwrap();
    assert_eq!(rows[0].pieces[0].kind, PieceKind::Mark);
    let label = mark_label(&text[rows[0].pieces[0].range.clone()]).unwrap();
    assert_eq!(label, "<400001 bytes>");
}

#[test]
fn random_text_is_covered_once_and_fits() {
    let mut rng = Rng::from_seed(20_261_222);
    let alphabet = [
        "가",
        "나다",
        " ",
        "  ",
        "漢",
        "。",
        "（",
        "a",
        "word",
        ".",
        "\t",
        "\u{200E}",
        "e\u{301}",
        "\u{200B}",
        "👩\u{200D}💻",
        "\n",
        "カ",
        "ー",
    ];
    for _ in 0..3000 {
        let max = (1 + rng.below(20)) as f64 * 8.0;
        let texts: Vec<String> = (0..1 + rng.below(4))
            .map(|_| {
                let count = rng.below(30);
                (0..count)
                    .map(|_| alphabet[rng.below(alphabet.len() as u64) as usize])
                    .collect()
            })
            .collect();
        let faces = [Face::System, Face::Emphasis, Face::Mono, Face::System];
        let spans: Vec<_> = texts
            .iter()
            .zip(faces)
            .map(|(text, face)| Span {
                text,
                font: font(face),
            })
            .collect();
        let mut widths = Widths::default();
        let rows = wrap(&spans, max, &Fixed, &mut widths).unwrap();
        let joined: String = rows.iter().map(|row| shown(&spans, row)).collect();
        assert_eq!(joined, texts.concat().replace('\n', ""));
        for row in &rows {
            let mut x = 0.0;
            for piece in &row.pieces {
                assert_eq!(piece.x, x);
                x += piece.width;
                let text = &spans[piece.span].text[piece.range.clone()];
                if piece.kind == PieceKind::Text {
                    let width = Fixed.metrics(spans[piece.span].font, text).unwrap().width;
                    assert_eq!(piece.width, width);
                }
            }
            assert!(row.width <= x);
            assert!(row.width <= max || row.pieces.len() == 1 || row.width <= 8.0 * 8.0);
        }
    }
}
