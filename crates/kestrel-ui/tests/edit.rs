use kestrel_ui::{
    Edit, EditState, Error, Event, Key, KeyEvent, KeyState, MAX_TEXT_BYTES, Modifiers, Motion,
    NamedKey, Point, PointerButton, PointerEvent, PointerKind, Result, ScrollPhase, ScrollUnit,
    WheelEvent, word_edge,
};

use std::ops::Range;

fn range(start: usize, end: usize) -> Range<usize> {
    start..end
}

fn is_spec_hidden(ch: char) -> bool {
    let code = u32::from(ch);
    code <= 0x001F
        || (0x007F..=0x009F).contains(&code)
        || code == 0x061C
        || code == 0x200E
        || code == 0x200F
        || (0x2028..=0x202E).contains(&code)
        || (0x2066..=0x2069).contains(&code)
}

#[test]
fn ime_hangul_compose_update_and_commit_single_syllable() -> Result<()> {
    let mut state = EditState::new("")?;
    assert_eq!(state.text(), "");
    assert_eq!(state.selection(), 0..0);
    assert_eq!(state.marked(), None);

    state.apply(Edit::Mark {
        text: "ㅎ".to_string(),
        selected: 3..3,
        replace: None,
    })?;
    assert_eq!(state.text(), "ㅎ");
    assert_eq!(state.selection(), 3..3);
    assert_eq!(state.marked(), Some(0..3));

    state.apply(Edit::Mark {
        text: "하".to_string(),
        selected: 3..3,
        replace: None,
    })?;
    assert_eq!(state.text(), "하");
    assert_eq!(state.selection(), 3..3);
    assert_eq!(state.marked(), Some(0..3));

    state.apply(Edit::Mark {
        text: "한".to_string(),
        selected: 3..3,
        replace: None,
    })?;
    assert_eq!(state.text(), "한");
    assert_eq!(state.selection(), 3..3);
    assert_eq!(state.marked(), Some(0..3));

    state.apply(Edit::Insert {
        text: "한".to_string(),
        replace: None,
    })?;
    assert_eq!(state.text(), "한");
    assert_eq!(state.selection(), 3..3);
    assert_eq!(state.marked(), None);

    let mut unmark_state = EditState::new("가다")?;
    assert_eq!(unmark_state.selection(), 6..6);
    unmark_state.apply(Edit::Select(3..3))?;
    for syllable in ["ㅎ", "하", "한"] {
        unmark_state.apply(Edit::Mark {
            text: syllable.to_string(),
            selected: 0..3,
            replace: None,
        })?;
        assert_eq!(unmark_state.selection(), 3..6);
        assert_eq!(unmark_state.marked(), Some(3..6));
    }
    unmark_state.apply(Edit::Unmark)?;
    assert_eq!(unmark_state.text(), "가한다");
    assert_eq!(unmark_state.selection(), 3..6);
    assert_eq!(unmark_state.marked(), None);

    let mut relative = EditState::new("ab")?;
    relative.apply(Edit::Select(1..1))?;
    relative.apply(Edit::Mark {
        text: "한글".to_string(),
        selected: 0..3,
        replace: None,
    })?;
    assert_eq!(relative.text(), "a한글b");
    assert_eq!(relative.marked(), Some(1..7));
    assert_eq!(relative.selection(), 1..4);
    Ok(())
}

#[test]
fn ime_replace_selection_then_cancel_restores_original() -> Result<()> {
    let mut state = EditState::new("hello world")?;
    state.apply(Edit::Select(6..11))?;
    assert_eq!(state.selection(), 6..11);

    state.apply(Edit::Mark {
        text: "ㅎ".to_string(),
        selected: 3..3,
        replace: None,
    })?;
    assert_eq!(state.text(), "hello ㅎ");
    assert_eq!(state.marked(), Some(6..9));
    assert_eq!(state.selection(), 9..9);

    state.apply(Edit::Mark {
        text: "하".to_string(),
        selected: 3..3,
        replace: None,
    })?;
    state.apply(Edit::Mark {
        text: "한".to_string(),
        selected: 3..3,
        replace: None,
    })?;
    assert_eq!(state.text(), "hello 한");

    state.apply(Edit::Cancel)?;
    assert_eq!(state.text(), "hello world");
    assert_eq!(state.selection(), 6..11);
    assert_eq!(state.marked(), None);

    let mut backward = EditState::new("abcd")?;
    backward.apply(Edit::Left { shift: true })?;
    backward.apply(Edit::Left { shift: true })?;
    assert_eq!(backward.selection(), 2..4);
    backward.apply(Edit::Mark {
        text: "ㅎ".to_string(),
        selected: 3..3,
        replace: None,
    })?;
    backward.apply(Edit::Cancel)?;
    assert_eq!(backward.text(), "abcd");
    assert_eq!(backward.selection(), 2..4);
    backward.apply(Edit::Left { shift: true })?;
    assert_eq!(backward.selection(), 1..4);

    let snapshot = backward.clone();
    backward.apply(Edit::Cancel)?;
    assert_eq!(backward, snapshot);
    backward.apply(Edit::Unmark)?;
    assert_eq!(backward, snapshot);
    Ok(())
}

#[test]
fn ime_empty_mark_clears_marked_and_saved_state() -> Result<()> {
    let mut state = EditState::new("가")?;
    state.apply(Edit::Mark {
        text: "ㅎ".to_string(),
        selected: 3..3,
        replace: None,
    })?;
    assert_eq!(state.marked(), Some(3..6));

    state.apply(Edit::Mark {
        text: String::new(),
        selected: 0..0,
        replace: None,
    })?;
    assert_eq!(state.text(), "가");
    assert_eq!(state.selection(), 3..3);
    assert_eq!(state.marked(), None);

    let after_empty_mark = state.clone();
    state.apply(Edit::Cancel)?;
    assert_eq!(state, after_empty_mark);

    let mut selected = EditState::new("hello world")?;
    selected.apply(Edit::Select(5..11))?;
    selected.apply(Edit::Mark {
        text: String::new(),
        selected: 0..0,
        replace: None,
    })?;
    assert_eq!(selected.text(), "hello");
    assert_eq!(selected.selection(), 5..5);
    assert_eq!(selected.marked(), None);

    let before_cancel = selected.clone();
    selected.apply(Edit::Cancel)?;
    assert_eq!(selected, before_cancel);

    let before_bad = selected.clone();
    assert!(matches!(
        selected.apply(Edit::Mark {
            text: String::new(),
            selected: 0..1,
            replace: None,
        }),
        Err(Error::Invalid(_))
    ));
    assert_eq!(selected, before_bad);
    Ok(())
}

#[test]
fn ime_explicit_replace_precedence_over_marked_and_selection() -> Result<()> {
    let mut state = EditState::new("abcdef")?;
    state.apply(Edit::Select(4..6))?;
    state.apply(Edit::Mark {
        text: "ㅎ".to_string(),
        selected: 3..3,
        replace: None,
    })?;
    assert_eq!(state.text(), "abcdㅎ");
    assert_eq!(state.marked(), Some(4..7));

    state.apply(Edit::Mark {
        text: "한".to_string(),
        selected: 0..3,
        replace: Some(1..3),
    })?;
    assert_eq!(state.text(), "a한dㅎ");
    assert_eq!(state.marked(), Some(1..4));
    assert_eq!(state.selection(), 1..4);

    let mut cancel_branch = state.clone();
    cancel_branch.apply(Edit::Cancel)?;
    assert_eq!(cancel_branch.text(), "abcdef");
    assert_eq!(cancel_branch.selection(), 4..6);
    assert_eq!(cancel_branch.marked(), None);

    state.apply(Edit::Insert {
        text: "Z".to_string(),
        replace: Some(4..5),
    })?;
    assert_eq!(state.text(), "a한Zㅎ");
    assert_eq!(state.selection(), 5..5);
    assert_eq!(state.marked(), None);

    let mut sel_replace = EditState::new("1234")?;
    sel_replace.apply(Edit::Select(1..3))?;
    sel_replace.apply(Edit::Insert {
        text: "xy".to_string(),
        replace: None,
    })?;
    assert_eq!(sel_replace.text(), "1xy4");
    assert_eq!(sel_replace.selection(), 3..3);
    Ok(())
}

#[test]
fn delete_nfd_zwj_combining_and_flags_by_grapheme() -> Result<()> {
    let nfd = "\u{1100}\u{1161}\u{11A8}";
    let zwj = "\u{1F469}\u{200D}\u{1F4BB}";
    let accent = "e\u{0301}";
    let flag = "\u{1F1F0}\u{1F1F7}";
    let sample = format!("{nfd}{zwj}{accent}{flag}");

    let mut back = EditState::new(&sample)?;
    back.apply(Edit::Backspace)?;
    assert_eq!(back.text(), format!("{nfd}{zwj}{accent}"));
    back.apply(Edit::Backspace)?;
    assert_eq!(back.text(), format!("{nfd}{zwj}"));
    back.apply(Edit::Backspace)?;
    assert_eq!(back.text(), nfd);
    back.apply(Edit::Backspace)?;
    assert_eq!(back.text(), "");
    assert_eq!(back.selection(), 0..0);
    back.apply(Edit::Backspace)?;
    assert_eq!(back.text(), "");
    assert_eq!(back.selection(), 0..0);

    let mut fwd = EditState::new(&sample)?;
    fwd.apply(Edit::Select(0..0))?;
    fwd.apply(Edit::Delete)?;
    assert_eq!(fwd.text(), format!("{zwj}{accent}{flag}"));
    assert_eq!(fwd.selection(), 0..0);
    fwd.apply(Edit::Delete)?;
    assert_eq!(fwd.text(), format!("{accent}{flag}"));
    fwd.apply(Edit::Delete)?;
    assert_eq!(fwd.text(), flag);
    fwd.apply(Edit::Delete)?;
    assert_eq!(fwd.text(), "");
    assert_eq!(fwd.selection(), 0..0);
    fwd.apply(Edit::Delete)?;
    assert_eq!(fwd.text(), "");

    let mut sel_del = EditState::new(&sample)?;
    let nfd_end = nfd.len();
    let zwj_end = nfd_end + zwj.len();
    sel_del.apply(Edit::Select(nfd_end..zwj_end))?;
    sel_del.apply(Edit::Backspace)?;
    assert_eq!(sel_del.text(), format!("{nfd}{accent}{flag}"));
    assert_eq!(sel_del.selection(), nfd_end..nfd_end);

    sel_del.apply(Edit::Select(nfd_end..nfd_end + accent.len()))?;
    sel_del.apply(Edit::Delete)?;
    assert_eq!(sel_del.text(), format!("{nfd}{flag}"));
    assert_eq!(sel_del.selection(), nfd_end..nfd_end);

    let mut composing_del = EditState::new("ab")?;
    composing_del.apply(Edit::Mark {
        text: "한".to_string(),
        selected: 3..3,
        replace: None,
    })?;
    composing_del.apply(Edit::Backspace)?;
    assert_eq!(composing_del.text(), "ab");
    assert_eq!(composing_del.marked(), None);
    assert_eq!(composing_del.selection(), 2..2);

    let mut composing_edge = EditState::new("a")?;
    composing_edge.apply(Edit::Select(0..0))?;
    composing_edge.apply(Edit::Mark {
        text: "ㅎ".to_string(),
        selected: 0..0,
        replace: None,
    })?;
    composing_edge.apply(Edit::Backspace)?;
    assert_eq!(composing_edge.text(), "ㅎa");
    assert_eq!(composing_edge.marked(), None);
    assert_eq!(composing_edge.selection(), 0..0);

    let mut composing_end = EditState::new("a")?;
    composing_end.apply(Edit::Mark {
        text: "ㅎ".to_string(),
        selected: 3..3,
        replace: None,
    })?;
    composing_end.apply(Edit::Delete)?;
    assert_eq!(composing_end.text(), "aㅎ");
    assert_eq!(composing_end.marked(), None);
    assert_eq!(composing_end.selection(), 4..4);

    for fused in [
        "\u{1100}x\u{1161}",
        "\u{1F1F0}x\u{1F1F7}",
        "a\u{200B}\u{0301}",
    ] {
        let mut s = EditState::new(fused)?;
        let mid_start = fused.char_indices().nth(1).map(|(i, _)| i).unwrap();
        let mid_end = fused.char_indices().nth(2).map(|(i, _)| i).unwrap();
        s.apply(Edit::Select(mid_end..mid_end))?;
        let before = s.clone();
        assert!(matches!(s.apply(Edit::Backspace), Err(Error::Invalid(_))));
        assert_eq!(s, before);

        s.apply(Edit::Select(mid_start..mid_start))?;
        let before = s.clone();
        assert!(matches!(s.apply(Edit::Delete), Err(Error::Invalid(_))));
        assert_eq!(s, before);

        s.apply(Edit::Select(mid_start..mid_end))?;
        let before = s.clone();
        assert!(matches!(s.apply(Edit::Backspace), Err(Error::Invalid(_))));
        assert_eq!(s, before);
        assert!(matches!(s.apply(Edit::Delete), Err(Error::Invalid(_))));
        assert_eq!(s, before);
    }
    Ok(())
}

#[test]
fn move_and_shift_selection_preserve_anchor_and_commit() -> Result<()> {
    let nfd = "\u{1100}\u{1161}\u{11A8}";
    let accent = "e\u{0301}";
    let zwj = "\u{1F469}\u{200D}\u{1F4BB}";
    let sample = format!("{nfd}{accent}{zwj}");
    let p1 = nfd.len();
    let p2 = p1 + accent.len();
    let p3 = sample.len();

    let mut state = EditState::new(&sample)?;
    assert_eq!(state.selection(), p3..p3);

    state.apply(Edit::Right { shift: false })?;
    assert_eq!(state.selection(), p3..p3);

    state.apply(Edit::Left { shift: true })?;
    assert_eq!(state.selection(), p2..p3);
    state.apply(Edit::Left { shift: true })?;
    assert_eq!(state.selection(), p1..p3);
    state.apply(Edit::Left { shift: true })?;
    assert_eq!(state.selection(), 0..p3);
    state.apply(Edit::Left { shift: true })?;
    assert_eq!(state.selection(), 0..p3);

    state.apply(Edit::Right { shift: true })?;
    assert_eq!(state.selection(), p1..p3);
    state.apply(Edit::Right { shift: true })?;
    assert_eq!(state.selection(), p2..p3);
    state.apply(Edit::Right { shift: true })?;
    assert_eq!(state.selection(), p3..p3);

    state.apply(Edit::Select(p1..p1))?;
    state.apply(Edit::Right { shift: true })?;
    assert_eq!(state.selection(), p1..p2);
    state.apply(Edit::Left { shift: true })?;
    assert_eq!(state.selection(), p1..p1);
    state.apply(Edit::Left { shift: true })?;
    assert_eq!(state.selection(), 0..p1);

    state.apply(Edit::Left { shift: false })?;
    assert_eq!(state.selection(), 0..0);
    state.apply(Edit::Left { shift: false })?;
    assert_eq!(state.selection(), 0..0);

    state.apply(Edit::Select(0..p2))?;
    state.apply(Edit::Right { shift: false })?;
    assert_eq!(state.selection(), p2..p2);
    state.apply(Edit::Right { shift: false })?;
    assert_eq!(state.selection(), p3..p3);

    state.apply(Edit::Mark {
        text: "ㅎ".to_string(),
        selected: 3..3,
        replace: None,
    })?;
    assert_eq!(state.marked(), Some(p3..p3 + 3));
    state.apply(Edit::Left { shift: false })?;
    assert_eq!(state.marked(), None);
    assert_eq!(state.selection(), p3..p3);

    state.apply(Edit::Mark {
        text: "한".to_string(),
        selected: 0..3,
        replace: None,
    })?;
    let before_bad_select = state.clone();
    assert!(matches!(
        state.apply(Edit::Select(0..1)),
        Err(Error::Invalid(_))
    ));
    assert_eq!(state, before_bad_select);
    assert_eq!(state.marked(), Some(p3..p3 + 3));

    state.apply(Edit::Select(0..p1))?;
    assert_eq!(state.marked(), None);
    assert_eq!(state.selection(), 0..p1);
    Ok(())
}

#[test]
fn invalid_relative_selection_and_grapheme_boundaries_preserve_state() -> Result<()> {
    let mut state = EditState::new("가")?;
    state.apply(Edit::Mark {
        text: "ㅎ".to_string(),
        selected: 3..3,
        replace: None,
    })?;

    let before = state.clone();
    for bad in [
        range(4, 4),
        range(0, 4),
        range(3, 0),
        range(0, 1),
        range(1, 3),
        range(1, 2),
        range(usize::MAX, usize::MAX),
    ] {
        assert!(matches!(
            state.apply(Edit::Mark {
                text: "한".to_string(),
                selected: bad,
                replace: None,
            }),
            Err(Error::Invalid(_))
        ));
        assert_eq!(state, before);
    }

    let nfd = "\u{1100}\u{1161}\u{11A8}";
    for interior in 1..nfd.len() {
        assert!(matches!(
            state.apply(Edit::Mark {
                text: nfd.to_string(),
                selected: 0..interior,
                replace: None,
            }),
            Err(Error::Invalid(_))
        ));
        assert_eq!(state, before);
        assert!(matches!(
            state.apply(Edit::Mark {
                text: nfd.to_string(),
                selected: interior..nfd.len(),
                replace: None,
            }),
            Err(Error::Invalid(_))
        ));
        assert_eq!(state, before);
    }

    let zwj = "\u{1F469}\u{200D}\u{1F4BB}";
    for interior in [4, 7] {
        assert!(matches!(
            state.apply(Edit::Mark {
                text: zwj.to_string(),
                selected: 0..interior,
                replace: None,
            }),
            Err(Error::Invalid(_))
        ));
        assert_eq!(state, before);
    }

    let mut cluster = EditState::new("e\u{0301}한")?;
    let before_cluster = cluster.clone();
    for bad_replace in [
        range(0, 1),
        range(1, 3),
        range(0, 4),
        range(3, 4),
        range(6, 3),
        range(0, 7),
        range(10, 10),
    ] {
        assert!(matches!(
            cluster.apply(Edit::Insert {
                text: "x".to_string(),
                replace: Some(bad_replace.clone()),
            }),
            Err(Error::Invalid(_))
        ));
        assert_eq!(cluster, before_cluster);
        assert!(matches!(
            cluster.apply(Edit::Mark {
                text: "x".to_string(),
                selected: 1..1,
                replace: Some(bad_replace.clone()),
            }),
            Err(Error::Invalid(_))
        ));
        assert_eq!(cluster, before_cluster);
        assert!(matches!(
            cluster.apply(Edit::Select(bad_replace)),
            Err(Error::Invalid(_))
        ));
        assert_eq!(cluster, before_cluster);
    }

    let mut base = EditState::new("a")?;
    let before_base = base.clone();
    assert!(matches!(
        base.apply(Edit::Mark {
            text: "\u{0301}".to_string(),
            selected: 0..2,
            replace: None,
        }),
        Err(Error::Invalid(_))
    ));
    assert_eq!(base, before_base);

    base.apply(Edit::Insert {
        text: "\u{0301}".to_string(),
        replace: None,
    })?;
    assert_eq!(base.text(), "a\u{0301}");
    assert_eq!(base.selection(), 3..3);

    let mut jamo = EditState::new("\u{1161}")?;
    jamo.apply(Edit::Select(0..0))?;
    let before_jamo = jamo.clone();
    assert!(matches!(
        jamo.apply(Edit::Insert {
            text: "\u{1100}".to_string(),
            replace: None,
        }),
        Err(Error::Invalid(_))
    ));
    assert_eq!(jamo, before_jamo);

    let mut ri = EditState::new("\u{1F1F0}")?;
    let before_ri = ri.clone();
    assert!(matches!(
        ri.apply(Edit::Mark {
            text: "\u{1F1F7}\u{1F1FA}\u{1F1F8}".to_string(),
            selected: 8..12,
            replace: None,
        }),
        Err(Error::Invalid(_))
    ));
    assert_eq!(ri, before_ri);

    let mut splice_fuse = EditState::new("\u{1100}x\u{1161}")?;
    let before_fuse = splice_fuse.clone();
    assert!(matches!(
        splice_fuse.apply(Edit::Insert {
            text: String::new(),
            replace: Some(3..4),
        }),
        Err(Error::Invalid(_))
    ));
    assert_eq!(splice_fuse, before_fuse);
    Ok(())
}

#[test]
fn limit_64kib_bounds_before_exact_over_preserve_state() -> Result<()> {
    assert_eq!(MAX_TEXT_BYTES, 65_536);

    let before_limit = "a".repeat(MAX_TEXT_BYTES - 1);
    let exact_limit = "a".repeat(MAX_TEXT_BYTES);
    let over_limit = "a".repeat(MAX_TEXT_BYTES + 1);

    let s_before = EditState::new(&before_limit)?;
    assert_eq!(s_before.text().len(), MAX_TEXT_BYTES - 1);
    assert_eq!(
        s_before.selection(),
        (MAX_TEXT_BYTES - 1)..(MAX_TEXT_BYTES - 1)
    );

    let s_exact = EditState::new(&exact_limit)?;
    assert_eq!(s_exact.text().len(), MAX_TEXT_BYTES);
    assert_eq!(s_exact.selection(), MAX_TEXT_BYTES..MAX_TEXT_BYTES);

    assert!(matches!(EditState::new(&over_limit), Err(Error::Limit(_))));

    let mut ins = EditState::new(&before_limit)?;
    ins.apply(Edit::Insert {
        text: "b".to_string(),
        replace: None,
    })?;
    assert_eq!(ins.text().len(), MAX_TEXT_BYTES);
    assert_eq!(ins.selection(), MAX_TEXT_BYTES..MAX_TEXT_BYTES);

    let snapshot = ins.clone();
    assert!(matches!(
        ins.apply(Edit::Insert {
            text: "c".to_string(),
            replace: None,
        }),
        Err(Error::Limit(_))
    ));
    assert_eq!(ins, snapshot);

    assert!(matches!(
        ins.apply(Edit::Insert {
            text: over_limit.clone(),
            replace: Some(0..MAX_TEXT_BYTES),
        }),
        Err(Error::Limit(_))
    ));
    assert_eq!(ins, snapshot);

    ins.apply(Edit::Insert {
        text: "한".to_string(),
        replace: Some(0..3),
    })?;
    assert_eq!(ins.text().len(), MAX_TEXT_BYTES);
    assert_eq!(ins.selection(), 3..3);

    let after_replace = ins.clone();
    assert!(matches!(
        ins.apply(Edit::Insert {
            text: "abcd".to_string(),
            replace: Some(0..3),
        }),
        Err(Error::Limit(_))
    ));
    assert_eq!(ins, after_replace);

    let mut mark_state = EditState::new(&"a".repeat(MAX_TEXT_BYTES - 3))?;
    mark_state.apply(Edit::Mark {
        text: "ㅎ".to_string(),
        selected: 3..3,
        replace: None,
    })?;
    assert_eq!(mark_state.text().len(), MAX_TEXT_BYTES);
    assert_eq!(
        mark_state.marked(),
        Some((MAX_TEXT_BYTES - 3)..MAX_TEXT_BYTES)
    );

    mark_state.apply(Edit::Mark {
        text: "한".to_string(),
        selected: 3..3,
        replace: None,
    })?;
    assert_eq!(mark_state.text().len(), MAX_TEXT_BYTES);

    let before_mark_over = mark_state.clone();
    assert!(matches!(
        mark_state.apply(Edit::Mark {
            text: "한a".to_string(),
            selected: 4..4,
            replace: None,
        }),
        Err(Error::Limit(_))
    ));
    assert_eq!(mark_state, before_mark_over);

    assert!(matches!(
        mark_state.apply(Edit::Mark {
            text: over_limit,
            selected: 0..0,
            replace: Some(0..MAX_TEXT_BYTES),
        }),
        Err(Error::Limit(_))
    ));
    assert_eq!(mark_state, before_mark_over);

    mark_state.apply(Edit::Cancel)?;
    assert_eq!(mark_state.text().len(), MAX_TEXT_BYTES - 3);
    assert_eq!(mark_state.marked(), None);
    Ok(())
}

#[test]
fn forbidden_chars_rejected_exhaustive_and_allowed_pass() -> Result<()> {
    let mut state = EditState::new("ok")?;
    let mut forbidden_count = 0usize;
    let mut batch = String::new();

    for code in 0u32..=0x10_FFFF {
        let Some(ch) = char::from_u32(code) else {
            continue;
        };
        let mut buf = [0u8; 4];
        let s = ch.encode_utf8(&mut buf);
        if is_spec_hidden(ch) {
            forbidden_count += 1;
            assert!(matches!(EditState::new(s), Err(Error::Invalid(_))));
            let before = state.clone();
            assert!(matches!(
                state.apply(Edit::Insert {
                    text: s.to_string(),
                    replace: None,
                }),
                Err(Error::Invalid(_))
            ));
            assert_eq!(state, before);
            assert!(matches!(
                state.apply(Edit::Mark {
                    text: s.to_string(),
                    selected: 0..0,
                    replace: None,
                }),
                Err(Error::Invalid(_))
            ));
            assert_eq!(state, before);
        } else {
            if batch.len() + s.len() > MAX_TEXT_BYTES {
                let valid = EditState::new(&batch)?;
                assert_eq!(valid.text().len(), batch.len());
                batch.clear();
            }
            batch.push_str(s);
        }
    }
    if !batch.is_empty() {
        let valid = EditState::new(&batch)?;
        assert_eq!(valid.text().len(), batch.len());
    }
    assert_eq!(forbidden_count, 79);

    for bad in ["\u{2028}", "\u{2029}", "\0", "\t", "\n", "\r", "\u{202E}"] {
        assert!(matches!(EditState::new(bad), Err(Error::Invalid(_))));
    }

    let mut allowed = EditState::new(" ")?;
    allowed.apply(Edit::Mark {
        text: "한\u{1F469}\u{200D}\u{1F4BB}\u{200B}".to_string(),
        selected: 0..0,
        replace: None,
    })?;
    allowed.apply(Edit::Unmark)?;
    assert_eq!(allowed.text(), " 한\u{1F469}\u{200D}\u{1F4BB}\u{200B}");
    Ok(())
}

#[test]
fn events_modifiers_keys_pointer_wheel_valid_and_invalid() -> Result<()> {
    assert_eq!(Modifiers::default(), Modifiers::NONE);
    assert!(Modifiers::NONE.is_empty());
    assert_eq!(Modifiers::COMMAND.bits(), 1);
    assert_eq!(Modifiers::SHIFT.bits(), 2);
    assert_eq!(Modifiers::OPTION.bits(), 4);
    assert_eq!(Modifiers::CONTROL.bits(), 8);

    for bits in 0u8..=0x0F {
        let m = Modifiers::from_bits(bits)?;
        assert_eq!(m.bits(), bits);
        assert_eq!(m.command(), bits & 1 != 0);
        assert_eq!(m.shift(), bits & 2 != 0);
        assert_eq!(m.option(), bits & 4 != 0);
        assert_eq!(m.control(), bits & 8 != 0);
    }
    for bad in [0x10u8, 0x20, 0x40, 0x80, 0xFF] {
        assert!(matches!(Modifiers::from_bits(bad), Err(Error::Invalid(_))));
    }

    let mut combo = Modifiers::COMMAND | Modifiers::SHIFT;
    assert!(combo.contains(Modifiers::COMMAND));
    assert!(combo.contains(Modifiers::SHIFT));
    assert!(!combo.contains(Modifiers::OPTION));
    combo |= Modifiers::CONTROL;
    assert_eq!(
        combo.without(Modifiers::SHIFT),
        Modifiers::COMMAND | Modifiers::CONTROL
    );
    combo &= Modifiers::COMMAND | Modifiers::OPTION;
    assert_eq!(combo, Modifiers::COMMAND);

    let named = [
        NamedKey::Enter,
        NamedKey::Escape,
        NamedKey::Tab,
        NamedKey::Backspace,
        NamedKey::Delete,
        NamedKey::Left,
        NamedKey::Right,
        NamedKey::Up,
        NamedKey::Down,
        NamedKey::Home,
        NamedKey::End,
        NamedKey::PageUp,
        NamedKey::PageDown,
    ];
    for key in named {
        let down = KeyEvent::new(Key::Named(key), KeyState::Down, true, combo)?;
        assert_eq!(down.key(), Key::Named(key));
        assert_eq!(down.state(), KeyState::Down);
        assert!(down.repeat());
        assert_eq!(down.modifiers(), combo);
        let up = KeyEvent::new(Key::Named(key), KeyState::Up, false, Modifiers::NONE)?;
        assert_eq!(up.state(), KeyState::Up);
        assert!(!up.repeat());
        assert!(matches!(
            KeyEvent::new(Key::Named(key), KeyState::Up, true, Modifiers::NONE),
            Err(Error::Invalid(_))
        ));
    }
    for ch in [' ', 'k', '1', '한'] {
        let k = KeyEvent::new(Key::Char(ch), KeyState::Down, false, Modifiers::SHIFT)?;
        assert_eq!(k.key(), Key::Char(ch));
    }
    for bad_ch in ['\0', '\n', '\r', '\t', '\x1b', '\u{2028}', '\u{202E}'] {
        assert!(matches!(
            KeyEvent::new(Key::Char(bad_ch), KeyState::Down, false, Modifiers::NONE),
            Err(Error::Invalid(_))
        ));
    }

    let pos = Point::new(12.5, 24.0)?;
    for button in [
        PointerButton::Left,
        PointerButton::Right,
        PointerButton::Middle,
    ] {
        assert_eq!(
            PointerEvent::new(PointerKind::Down, pos, Some(button), 1)?.clicks(),
            1
        );
        let down = PointerEvent::new(PointerKind::Down, pos, Some(button), 2)?;
        assert_eq!(down.kind(), PointerKind::Down);
        assert_eq!(down.position(), pos);
        assert_eq!(down.button(), Some(button));
        assert_eq!(down.clicks(), 2);

        let drag = PointerEvent::new(PointerKind::Drag, pos, Some(button), 1)?;
        assert_eq!(drag.kind(), PointerKind::Drag);
        let up = PointerEvent::new(PointerKind::Up, pos, Some(button), 0)?;
        assert_eq!(up.kind(), PointerKind::Up);
    }
    let mv = PointerEvent::new(PointerKind::Move, pos, None, 0)?;
    assert_eq!(mv.button(), None);
    assert_eq!(mv.clicks(), 0);
    let cancel = PointerEvent::new(PointerKind::Cancel, pos, None, 0)?;
    assert_eq!(cancel.kind(), PointerKind::Cancel);

    assert!(matches!(
        PointerEvent::new(PointerKind::Down, pos, None, 1),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        PointerEvent::new(PointerKind::Down, pos, Some(PointerButton::Left), 0),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        PointerEvent::new(PointerKind::Drag, pos, None, 1),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        PointerEvent::new(PointerKind::Up, pos, None, 1),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        PointerEvent::new(PointerKind::Move, pos, Some(PointerButton::Left), 0),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        PointerEvent::new(PointerKind::Move, pos, None, 1),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        PointerEvent::new(PointerKind::Cancel, pos, Some(PointerButton::Left), 0),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        PointerEvent::new(PointerKind::Cancel, pos, None, 1),
        Err(Error::Invalid(_))
    ));

    let phases = [
        ScrollPhase::None,
        ScrollPhase::MayBegin,
        ScrollPhase::Began,
        ScrollPhase::Stationary,
        ScrollPhase::Changed,
        ScrollPhase::Ended,
        ScrollPhase::Cancelled,
    ];
    for unit in [ScrollUnit::Points, ScrollUnit::Lines] {
        for phase in phases {
            let wheel = WheelEvent::new(pos, -0.5, 1.0, unit, phase, ScrollPhase::Ended)?;
            assert_eq!(wheel.position(), pos);
            assert_eq!(wheel.dx(), -0.5);
            assert_eq!(wheel.dy(), 1.0);
            assert_eq!(wheel.unit(), unit);
            assert_eq!(wheel.phase(), phase);
            assert_eq!(wheel.momentum(), ScrollPhase::Ended);
        }
    }
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(matches!(
            WheelEvent::new(
                pos,
                bad,
                0.0,
                ScrollUnit::Points,
                ScrollPhase::None,
                ScrollPhase::None
            ),
            Err(Error::Invalid(_))
        ));
        assert!(matches!(
            WheelEvent::new(
                pos,
                0.0,
                bad,
                ScrollUnit::Lines,
                ScrollPhase::None,
                ScrollPhase::None
            ),
            Err(Error::Invalid(_))
        ));
    }

    let events = [
        Event::Key(KeyEvent::new(
            Key::Char('k'),
            KeyState::Down,
            false,
            Modifiers::COMMAND,
        )?),
        Event::Modifiers(Modifiers::SHIFT),
        Event::Pointer(mv),
        Event::Wheel(WheelEvent::new(
            pos,
            0.0,
            -1.0,
            ScrollUnit::Lines,
            ScrollPhase::None,
            ScrollPhase::None,
        )?),
        Event::Edit(Edit::Unmark),
        Event::Focus(true),
        Event::Command(42),
    ];
    for (i, event) in events.iter().enumerate() {
        for other in events.iter().skip(i + 1) {
            assert_ne!(event, other);
        }
    }
    assert!(!events.contains(&Event::Focus(false)));
    assert!(!events.contains(&Event::Command(43)));
    Ok(())
}

#[test]
fn rejected_delete_preserves_composition_and_reverse_selection() -> Result<()> {
    let mut state = EditState::new("\u{1100}y\u{1161}")?;
    state.apply(Edit::Left { shift: false })?;
    state.apply(Edit::Left { shift: true })?;
    let original = state.clone();
    state.apply(Edit::Unmark)?;
    state.apply(Edit::Cancel)?;
    assert_eq!(state, original);
    state.apply(Edit::Mark {
        text: "x".into(),
        selected: 0..1,
        replace: None,
    })?;
    let composing = state.clone();
    for edit in [Edit::Backspace, Edit::Delete] {
        assert!(matches!(state.apply(edit), Err(Error::Invalid(_))));
        assert_eq!(state, composing);
    }
    state.apply(Edit::Cancel)?;
    assert_eq!(state, original);
    Ok(())
}

#[test]
fn extending_keeps_the_anchor_and_refuses_broken_positions() -> Result<()> {
    let mut state = EditState::new("가나e\u{301}")?;
    state.apply(Edit::Select(3..3))?;
    for (to, selection) in [(9, 3..9), (0, 0..3), (3, 3..3), (6, 3..6)] {
        state.apply(Edit::Extend(to))?;
        assert_eq!((state.cursor(), state.selection()), (to, selection));
    }
    state.apply(Edit::Mark {
        text: "다".into(),
        selected: 0..3,
        replace: None,
    })?;
    let before = state.clone();
    for bad in [1, 7, 10] {
        let refused = state.apply(Edit::Extend(bad));
        assert_eq!(refused, Err(Error::Invalid("selection range")), "{bad}");
        assert_eq!(state, before);
    }
    state.apply(Edit::Extend(0))?;
    assert_eq!((state.selection(), state.marked()), (0..3, None));
    Ok(())
}

#[test]
fn motions_and_deletions_by_word_line_and_text() -> Result<()> {
    let text = "노트를 열어, read it";
    let edge = |from, forward| word_edge(text, from, forward);
    let read = text.find("read").unwrap();
    assert_eq!(edge(0, true), Some("노트를".len()));
    assert_eq!(edge("노트를".len(), true), Some("노트를 열어".len()));
    assert_eq!(edge("노트를 열어".len(), true), Some(read + 4));
    assert_eq!(edge(text.len(), true), None);
    assert_eq!(edge(text.len(), false), Some(read + 5));
    assert_eq!(edge(read, false), Some("노트를 ".len()));
    assert_eq!(edge(0, false), None);

    let mut state = EditState::new(text)?;
    state.apply(Edit::Move {
        to: Motion::WordLeft,
        shift: true,
    })?;
    assert_eq!(state.selection(), read + 5..text.len());
    state.apply(Edit::DeleteTo(Motion::WordLeft))?;
    assert_eq!(state.text(), "노트를 열어, read ");
    state.apply(Edit::DeleteTo(Motion::WordLeft))?;
    assert_eq!(state.text(), "노트를 열어, ");
    state.apply(Edit::Move {
        to: Motion::LineStart,
        shift: false,
    })?;
    state.apply(Edit::DeleteTo(Motion::WordRight))?;
    assert_eq!(state.text(), " 열어, ");
    state.apply(Edit::SelectAll)?;
    assert_eq!(state.selection(), 0..state.text().len());
    state.apply(Edit::Move {
        to: Motion::TextEnd,
        shift: false,
    })?;
    state.apply(Edit::DeleteTo(Motion::LineStart))?;
    assert_eq!(state.text(), "");
    state.apply(Edit::DeleteTo(Motion::TextEnd))?;
    assert_eq!(state.text(), "");
    Ok(())
}

#[test]
fn a_view_keeps_its_ranges_and_refuses_bad_ones() -> Result<()> {
    let state = EditState::view("한글".to_owned(), 6, 3, Some(0..3))?;
    assert_eq!((state.selection(), state.cursor()), (3..6, 3));
    assert_eq!(state.marked(), Some(0..3));
    assert_eq!(
        EditState::view("한".to_owned(), 0, 0, Some(0..0))?.marked(),
        None
    );
    assert!(EditState::view("한".to_owned(), 1, 0, None).is_err());
    assert!(EditState::view("한".to_owned(), 0, 4, None).is_err());
    assert!(EditState::view("한".to_owned(), 0, 0, Some(0..2)).is_err());
    assert!(EditState::view("a\tb".to_owned(), 0, 0, None).is_err());
    Ok(())
}
