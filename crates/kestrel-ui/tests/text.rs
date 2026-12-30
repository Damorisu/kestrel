use kestrel_ui::{exposed, is_hidden};

#[test]
fn what_nobody_could_see_is_spelled_out() {
    let plain = "rm -rf ./합성 && echo \"é 🦅 ❤\u{FE0F} 👩\u{200D}💻 👩🏽\u{200D}💻\"\n\t끝";
    assert_eq!(exposed(plain), plain);
    for (text, shown) in [
        ("a\u{200B}b", "a<U+200B>b"),
        ("a\u{00A0}b", "a<U+00A0>b"),
        ("a\r\nb", "a<U+000D>\nb"),
        ("\u{3164}=1", "<U+3164>=1"),
        ("a\u{FE0F}", "a<U+FE0F>"),
        ("❤\u{FE0F}\u{FE0F}", "❤\u{FE0F}<U+FE0F>"),
        ("🦅\u{200D}/bin", "🦅<U+200D>/bin"),
        ("a\u{200D}🦅", "a<U+200D>🦅"),
        ("a\u{FE0F}\u{200D}🦅", "a<U+FE0F><U+200D>🦅"),
        ("❤\u{FE0F}\u{200D}🔥", "❤\u{FE0F}\u{200D}🔥"),
        ("\u{E0041}", "<U+E0041>"),
        ("\u{2800}\u{FFA0}\u{115F}", "<U+2800><U+FFA0><U+115F>"),
    ] {
        assert_eq!(exposed(text), shown, "{text:?}");
    }
    let blank = |ch: &char| ch.is_whitespace() || ch.is_control();
    for ch in ('\0'..=char::MAX).filter(blank) {
        let shown = exposed(&ch.to_string());
        let told = shown.starts_with("<U+") || is_hidden(ch);
        assert!(told || matches!(ch, ' ' | '\n' | '\t'), "{ch:?}");
    }
}
