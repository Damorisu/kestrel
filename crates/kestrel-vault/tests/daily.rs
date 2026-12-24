#![allow(clippy::unwrap_used)]

use kestrel_base::time::Date;
use kestrel_vault::{Error, MAX_NOTE_BYTES, day_folder, day_template, fill, listing, templates};

fn today() -> Date {
    Date::new(2026, 12, 23).unwrap()
}

#[test]
fn marks_become_the_day_and_the_title_once() {
    let cases = [
        ("", ""),
        (
            "# {{title}}\n날짜: {{date}}\n",
            "# 첫 모임\n날짜: 2026-12-23\n",
        ),
        ("{{date}}{{date}}", "2026-12-232026-12-23"),
        ("{{{date}}}", "{2026-12-23}"),
        ("{{{{title}}", "{{첫 모임"),
    ];
    for (template, expected) in cases {
        assert_eq!(fill(template, "첫 모임", today()).unwrap(), expected);
    }
    for same in [
        "{{time}} {{date:YYYY}} {{ date }} {{Title}}",
        "{{date} {date}} {{",
        "가{",
    ] {
        assert_eq!(fill(same, "첫 모임", today()).unwrap(), same);
    }
    let odd = fill("{{title}} {{date}}", "{{date}}", today()).unwrap();
    assert_eq!(odd, "{{date}} 2026-12-23");
}

#[test]
fn a_template_that_grows_past_a_note_is_refused() {
    let template = "{{title}}".repeat(MAX_NOTE_BYTES / 9);
    let grown = fill(&template, &"가".repeat(66), today());
    assert!(matches!(grown, Err(Error::Limit("note bytes"))));
    let braces = "{".repeat(MAX_NOTE_BYTES);
    assert_eq!(fill(&braces, "", today()).unwrap(), braces);
    let over = fill(&format!("{braces}가"), "", today());
    assert!(matches!(over, Err(Error::Limit("note bytes"))));
}

#[test]
fn a_day_goes_where_the_day_before_it_is() {
    let cases: [(&[&str], &str); 6] = [
        (&[], "데일리"),
        (
            &[
                "2026-12-22 모임.md",
                "일지/2026-02-30.md",
                "일지/2026-1-2.md",
            ],
            "데일리",
        ),
        (&["2026-12-22/자료.md"], "데일리"),
        (
            &[
                "옛것/2026-11-30.md",
                "일지/올해/2026-12-20.md",
                "계획/2027-01-01.md",
            ],
            "일지/올해",
        ),
        (&["2026-12-22.md", "일지/2026-12-20.md"], ""),
        (&["계획/2026-12-24.md", "일지/2025-12-31.md"], "일지"),
    ];
    for (paths, folder) in cases {
        let entries = listing(paths.iter().copied());
        assert_eq!(day_folder(&entries, today()), folder, "{paths:?}");
    }
}

#[test]
fn templates_are_the_notes_of_one_folder_at_the_top() {
    let decomposed =
        "\u{1110}\u{1166}\u{11B7}\u{1111}\u{1173}\u{11AF}\u{1105}\u{1175}\u{11BA}/글.md";
    let paths = [
        "Templates/Daily.md",
        decomposed,
        "자료/템플릿/아님.md",
        "템플릿/데일리.md",
        "템플릿/작은 것/할 일.md",
        "템플릿.md",
    ];
    let entries = listing(paths);
    let found: Vec<_> = templates(&entries).map(|e| e.title.as_str()).collect();
    assert_eq!(found.len(), 4, "{found:?}");
    assert!(!found.contains(&"아님") && !found.contains(&"템플릿"));
    let day = |paths: &[&str]| {
        let entries = listing(paths.iter().copied());
        day_template(&entries).map(|entry| entry.path.clone())
    };
    assert_eq!(
        day(&["TEMPLATES/DAILY.md", "자료.md"]).unwrap(),
        "TEMPLATES/DAILY.md"
    );
    assert_eq!(day(&["템플릿/회의.md", "데일리.md"]), None);
}
