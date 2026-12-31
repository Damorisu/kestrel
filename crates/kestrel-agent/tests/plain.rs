#![cfg(test)]

use kestrel_agent::*;
use kestrel_json::Value;
use kestrel_proto::{Act, MAX_WRITING, Provider};

fn given(command: &str, text: &str) -> Option<(String, Vec<String>, Option<String>)> {
    let errand = errand(command, text)?;
    let words = errand.arguments.iter();
    let words = words.map(|word| word.to_str().unwrap().to_owned());
    Some((errand.program, words.collect(), errand.input))
}

fn seen(pieces: &[&[u8]]) -> String {
    let mut screen = Screen::default();
    let mut told = String::new();
    for piece in pieces {
        screen.put(piece);
        told.push_str(&screen.take());
    }
    told + &screen.rest()
}

#[test]
fn a_command_becomes_words_without_a_shell() {
    let words = |command: &str| given(command, "해 줘").map(|(program, words, _)| (program, words));
    for (command, program, expected) in [
        ("도구", "도구", &[][..]),
        ("  도구\t-p  ", "도구", &["-p"][..]),
        ("'/합성/내 도구' --a=b", "/합성/내 도구", &["--a=b"][..]),
        (
            r#"도구 "a b" 'c "d"' e\ f"#,
            "도구",
            &["a b", "c \"d\"", "e f"][..],
        ),
        (r#"도구 "a\"b\\c\d""#, "도구", &["a\"b\\c\\d"][..]),
        (r#"도구 '' "" a''b"#, "도구", &["", "", "ab"][..]),
        ("도구 a~b a#b {x,y}", "도구", &["a~b", "a#b", "{x,y}"][..]),
        ("도구 '$(id)' '*'", "도구", &["$(id)", "*"][..]),
    ] {
        let (found, given) = words(command).unwrap();
        assert_eq!(
            (&*found, given),
            (program, expected.iter().map(|w| w.to_string()).collect())
        );
    }
}

#[test]
fn what_only_a_shell_understands_is_refused() {
    for command in [
        "",
        " ",
        "''",
        "A=b 도구",
        "도구 | cat",
        "도구 && rm",
        "도구; ls",
        "도구 > /a",
        "도구 < /a",
        "도구 $HOME",
        "도구 \"$HOME\"",
        "도구 `id`",
        "도구 \"`id`\"",
        "도구 $(id)",
        "도구 (a)",
        "도구 *.md",
        "도구 a?",
        "도구 [ab]",
        "도구 ~/a",
        "~/도구",
        "도구 # 말",
        "도구 'a",
        "도구 \"a",
        "도구 \\",
        "도구 \"a\\",
    ] {
        assert_eq!(given(command, "해 줘"), None, "{command}");
    }
}

#[test]
fn the_instruction_stays_one_word_or_goes_in_by_itself() {
    let text = "a b\n'c' \"$(id)\" ; {지시}";
    let (program, words, input) = given("도구 -p {지시} --말='<{지시}>'", text).unwrap();
    assert_eq!(program, "도구");
    assert_eq!(words, ["-p", text, &format!("--말=<{text}>")]);
    assert_eq!(input, None);
    let (_, words, input) = given("도구 -", text).unwrap();
    assert_eq!(words, ["-"]);
    assert_eq!(input, Some(format!("{text}\n")));
    let (program, _, input) = given("{지시} -p", "rm").unwrap();
    assert_eq!((&*program, input.as_deref()), ("{지시}", Some("rm\n")));
}

#[test]
fn a_screen_shows_what_is_left_to_read() {
    for (bytes, shown) in [
        ("하나\r\n둘\n셋", "하나\n둘\n셋"),
        ("10%\r50%\r완료\n", "완료\n"),
        ("10%\r", "10%"),
        ("가나\u{8}다", "가다"),
        ("\u{1b}[1;31m빨강\u{1b}[0m \u{1b}[2K끝", "빨강 끝"),
        ("\u{1b}]0;제목\u{7}말", "말"),
        (
            "\u{1b}]8;;https://a.b\u{1b}\\링크\u{1b}]8;;\u{1b}\\",
            "링크",
        ),
        ("\u{1b}(B글\u{1b}7\u{1b}=자", "글자"),
        ("\u{1b}Pq\u{1b}\\나\u{0}\u{7}\u{7f}라\t마", "나라\t마"),
        ("\u{1b}]0;끝없는\n다음 줄", "\n다음 줄"),
        ("\u{1b}[3\n다음 줄", "\n다음 줄"),
        ("남은\u{1b}", "남은"),
    ] {
        assert_eq!(seen(&[bytes.as_bytes()]), shown, "{bytes:?}");
        let pieces: Vec<_> = bytes.as_bytes().chunks(1).collect();
        assert_eq!(seen(&pieces), shown, "{bytes:?}");
    }
    assert_eq!(seen(&[b"a\xffb\xea\xb0"]), "a\u{fffd}b\u{fffd}");
    assert_eq!(seen(&[b"\xea\xb0", b"\x80"]), "가");
}

#[test]
fn a_line_waits_until_it_is_whole_and_never_grows_without_end() {
    let mut screen = Screen::default();
    screen.put("첫 줄\n생각하는 중".as_bytes());
    assert_eq!(screen.take(), "첫 줄\n");
    screen.put("\r둘째 줄\n".as_bytes());
    assert_eq!(
        (screen.take().as_str(), screen.is_full()),
        ("둘째 줄\n", false)
    );
    for (fill, next, kept) in [
        ("a", "b", MAX_WRITING),
        ("a", "가", MAX_WRITING),
        ("\t", "\t", MAX_WRITING),
        ("가", "나", MAX_WRITING - MAX_WRITING % 3),
    ] {
        let mut screen = Screen::default();
        screen.put(fill.repeat(kept / fill.len()).as_bytes());
        assert!(!screen.is_full());
        screen.put(next.as_bytes());
        assert!(screen.take().is_empty());
        let rest = screen.rest();
        assert!(rest.len() <= MAX_WRITING && rest.ends_with("… 줄임 …"));
        if fill != "\t" {
            assert_eq!(rest, "… 줄임 …");
        }
    }
}

#[test]
fn a_long_line_is_never_cut_inside_a_word_or_the_edge_of_a_key() {
    let [begins, ends] =
        ["BEGIN OPENSSH", "END"].map(|edge| format!("-----{edge} PRIVATE KEY-----"));
    let word = "ghp_0123456789abcdef";
    for held in [begins.as_str(), &ends, word] {
        for before in [" ", "\"", "= "] {
            for at in 0..=held.len() {
                let fill = "가 ".repeat(MAX_WRITING / 4);
                let room = MAX_WRITING - at - before.len();
                let start = format!("{}{before}", &fill[..fill.floor_char_boundary(room)]);
                let pad = "x".repeat(MAX_WRITING - at - start.len());
                let line = format!("{pad}{start}{held} 끝");
                let mut screen = Screen::default();
                screen.put(line.as_bytes());
                assert!(screen.take().is_empty());
                let rest = screen.rest();
                assert!(rest.contains("줄임") && !rest.contains("끝"));
                if held == word {
                    assert!(!rest.contains("ghp_"));
                } else {
                    assert!(
                        rest.contains("PRIVATE KEY")
                            && rest.contains(if held == ends { "END" } else { "BEGIN" })
                    );
                }
            }
        }
    }
    let mut screen = Screen::default();
    screen.put("-".repeat(MAX_WRITING * 3).as_bytes());
    assert_eq!(screen.rest(), "… 줄임 …");
}

#[test]
fn it_only_speaks() {
    let mut plain = adapter(Provider::Plain, 0, None);
    let mut hear = |message: Value| plain.hear(&message, 0, &|_| Verdict::Pass).unwrap();
    let said = Heard::Act(Act::Said("말".into()));
    assert_eq!(hear(Value::String("말".into())), [said]);
    assert_eq!(hear(Value::Null), []);
    assert_eq!(plain.settle(0, true, ""), None);
    assert!(!plain.has_background());
    assert!(arguments(Provider::Plain, None).is_empty());
    assert!(!Provider::ALL.contains(&Provider::Plain));
}

#[test]
#[ignore]
fn fuzz_plain() {
    let seeds = [
        "도구 -p {지시} 'a b' \"c\\\"d\" e\\ f".as_bytes(),
        "\u{1b}[1;31m빨강\u{1b}[0m\r50%\r\n\u{1b}]0;제목\u{7}가\u{8}나".as_bytes(),
    ];
    kestrel_base::fuzz::run("plain", &seeds, |bytes| {
        let whole = seen(&[bytes]);
        let (left, right) = bytes.split_at(bytes.len() / 3);
        assert_eq!(seen(&[left, right]), whole);
        let plain = |c: char| !c.is_control() || matches!(c, '\n' | '\t');
        assert!(whole.chars().all(plain));
        assert!(whole.len() <= bytes.len() * 3);
        if let Ok(command) = std::str::from_utf8(bytes)
            && let Some(first) = errand(command, "하나")
        {
            let second = errand(command, "둘\n'셋' $(id)").unwrap();
            assert_eq!(first.program, second.program);
            assert_eq!(first.arguments.len(), second.arguments.len());
            assert_eq!(first.input.is_some(), second.input.is_some());
        }
        Ok(())
    })
    .unwrap();
}

#[test]
fn a_cut_keeps_everything_up_to_the_last_boundary() {
    for (text, kept) in [
        ("가 나,다라", "가 "),
        ("가;나다라", ""),
        ("가나다라마", ""),
        ("가 나", "가 나"),
    ] {
        assert_eq!(kestrel_agent::prefix(text, 12), kept, "{text}");
    }
}

#[test]
fn a_key_body_never_outlives_its_end_marker() {
    for gap in ["\n", "\r", "\r\n"] {
        let text =
            format!("앞{gap}MIIabc{gap}\u{1b}[32mdefXYZ\u{1b}[0m {gap}-----END PRIVATE KEY-----");
        for n in 0..text.len() {
            let head = prefix(&text, n);
            assert!(
                !head.contains("MIIabc") && !head.contains("defXYZ"),
                "{n} {head:?}"
            );
        }
        assert_eq!(prefix(&text, text.len()), text);
    }
    let body = format!(
        "MIIabc\n{}-----END PRIVATE KEY-----",
        " ".repeat(MAX_WRITING)
    );
    let output = seen(&[body.as_bytes()]);
    assert!(
        output
            .lines()
            .nth(1)
            .unwrap()
            .contains("-----END PRIVATE KEY-----")
    );
}
