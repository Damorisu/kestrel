#![allow(clippy::panic)]

use kestrel_md::{Align, Block, Error, Kind, MAX_SOURCE_BYTES, Span, Task, parse, plain};

fn para_inlines(block: &Block) -> &[kestrel_md::Inline] {
    match &block.kind {
        Kind::Paragraph(v) => v,
        other => panic!("expected paragraph, got {other:?}"),
    }
}

#[test]
fn plain_text_extraction_and_error_display() {
    let doc = parse("**굵게** *기울* ~~취소~~ ==형광== `코드` [링크](https://example.com) ![그림](a.png) [[노트]] [[노트|별칭]] [[노트#제목]] [[#자리]] #태그\n둘째\\\n셋째").unwrap();
    let p = plain(para_inlines(&doc.blocks[0]));
    assert_eq!(
        p,
        "굵게 기울 취소 형광 코드 링크 그림 노트 별칭 노트#제목 #자리 #태그 둘째 셋째"
    );
    assert_eq!(
        Error::Limit("source bytes").to_string(),
        "source bytes limit exceeded"
    );
}

#[test]
fn frontmatter_valid_and_invalid() {
    let src = "---  \ntitle: 노트\ntags: [a]\n---\n본문\n";
    let doc = parse(src).unwrap();
    let front = doc.front.unwrap();
    assert_eq!(&src[front], "title: 노트\ntags: [a]\n");
    assert_eq!(doc.blocks.len(), 1);
    assert_eq!(plain(para_inlines(&doc.blocks[0])), "본문");

    let dots = "---\nk: v\n...  \n다음\n";
    let doc_dots = parse(dots).unwrap();
    assert_eq!(&dots[doc_dots.front.unwrap()], "k: v\n");
    assert_eq!(plain(para_inlines(&doc_dots.blocks[0])), "다음");

    let bom = "\u{FEFF}---\na: 1\n---\n본문";
    let doc_bom = parse(bom).unwrap();
    assert_eq!(&bom[doc_bom.front.unwrap()], "a: 1\n");
    assert_eq!(plain(para_inlines(&doc_bom.blocks[0])), "본문");

    let crlf = "---\r\na: 1\r\n---\r\nhi";
    let doc_crlf = parse(crlf).unwrap();
    assert_eq!(&crlf[doc_crlf.front.unwrap()], "a: 1\r\n");

    let empty = "---\n---\n본문";
    let doc_empty = parse(empty).unwrap();
    assert_eq!(&empty[doc_empty.front.unwrap()], "");
    assert_eq!(plain(para_inlines(&doc_empty.blocks[0])), "본문");

    let unclosed = "---\ntitle: x\n";
    let doc_unclosed = parse(unclosed).unwrap();
    assert_eq!(doc_unclosed.front, None);
    assert!(matches!(doc_unclosed.blocks[0].kind, Kind::Rule));

    let four = "----\na: 1\n---\n";
    let doc_four = parse(four).unwrap();
    assert_eq!(doc_four.front, None);

    let indented = " ---\na: 1\n---\n";
    let doc_indented = parse(indented).unwrap();
    assert_eq!(doc_indented.front, None);

    let not_first = "\n---\na: 1\n---\n";
    let doc_not_first = parse(not_first).unwrap();
    assert_eq!(doc_not_first.front, None);
}

#[test]
fn tables_valid_and_invalid() {
    let src = "| 이름 | 값 | 메모 | 정렬 |\n| --- | :--- | :---: | ---: |\n| a | `x\\|y` | [[노트\\|별칭]] | 1 | 버림 |\n| 부족 |\n";
    let doc = parse(src).unwrap();
    assert_eq!(doc.blocks.len(), 1);
    let Kind::Table { align, head, rows } = &doc.blocks[0].kind else {
        panic!("expected table");
    };
    assert_eq!(
        align,
        &vec![Align::None, Align::Left, Align::Center, Align::Right]
    );
    assert_eq!(head.len(), 4);
    assert_eq!(plain(&head[0]), "이름");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].len(), 4);
    assert_eq!(rows[0][1][0].span, Span::Code("x|y".to_owned()));
    assert_eq!(
        rows[0][2][0].span,
        Span::Wiki {
            note: "노트".to_owned(),
            place: None,
            alias: Some("별칭".to_owned()),
            embed: false,
        }
    );
    assert_eq!(plain(&rows[0][3]), "1");
    assert_eq!(rows[1].len(), 4);
    assert_eq!(plain(&rows[1][0]), "부족");
    assert!(rows[1][1].is_empty());
    assert!(rows[1][2].is_empty());
    assert!(rows[1][3].is_empty());

    let no_outer = "h1 | h2\n--- | ---\n1 | 2\n";
    let doc2 = parse(no_outer).unwrap();
    assert!(matches!(doc2.blocks[0].kind, Kind::Table { .. }));

    let escaped_slash = "| a\\\\|b |\n| --- | --- |\n| 1 | 2 |\n";
    let doc_esc = parse(escaped_slash).unwrap();
    let Kind::Table { head: h, .. } = &doc_esc.blocks[0].kind else {
        panic!("expected 2-col table");
    };
    assert_eq!(h.len(), 2);

    let mismatch = "| a | b |\n| --- |\n| 1 | 2 |\n";
    let doc_bad1 = parse(mismatch).unwrap();
    assert!(matches!(doc_bad1.blocks[0].kind, Kind::Paragraph(_)));

    let bad_delim = "| a | b |\n| : | --- |\n";
    let doc_bad2 = parse(bad_delim).unwrap();
    assert!(matches!(doc_bad2.blocks[0].kind, Kind::Paragraph(_)));

    let setext = "제목\n---\n";
    let doc_setext = parse(setext).unwrap();
    assert!(matches!(
        doc_setext.blocks[0].kind,
        Kind::Heading { level: 2, .. }
    ));
}

#[test]
fn a_table_right_below_a_paragraph_takes_only_the_last_line() {
    for (src, above, table) in [
        ("비교\n| a | b |\n|---|---|\n| 1 | 2 |", 0..6, 7..36),
        ("- 첫\n  둘\n  a | b\n  ---|---\n  1 | 2", 2..11, 14..37),
        ("> [a]: 주소\n> a | b\n> ---|---", 0..0, 16..31),
    ] {
        let doc = parse(src).unwrap();
        let blocks = match &doc.blocks[0].kind {
            Kind::List { items, .. } => &items[0].blocks,
            Kind::Quote(blocks) => blocks,
            _ => &doc.blocks,
        };
        let (last, before) = blocks.split_last().unwrap();
        assert_eq!(last.source, table, "{src:?}");
        assert!(matches!(&last.kind, Kind::Table { head, .. } if head.len() == 2));
        let before: Vec<_> = before.iter().map(|block| block.source.clone()).collect();
        let expected = if above.is_empty() {
            Vec::new()
        } else {
            vec![above]
        };
        assert_eq!(before, expected, "{src:?}");
    }
}

#[test]
fn task_lists_valid_and_invalid() {
    let src = "- [ ] 할 일\n- [x] 끝\n- [X]\t대문자\n- [ ]no space\n- [y] wrong\n- \\[ ] escaped\n- [x]\n";
    let doc = parse(src).unwrap();
    let Kind::List { items, .. } = &doc.blocks[0].kind else {
        panic!("expected list");
    };
    assert_eq!(items.len(), 7);
    assert_eq!(items[0].task, Some(Task { done: false, at: 3 }));
    assert_eq!(
        &src[items[0].task.unwrap().at..items[0].task.unwrap().at + 1],
        " "
    );
    assert_eq!(plain(para_inlines(&items[0].blocks[0])), "할 일");

    let t1 = items[1].task.unwrap();
    assert!(t1.done);
    assert_eq!(&src[t1.at..t1.at + 1], "x");
    assert_eq!(plain(para_inlines(&items[1].blocks[0])), "끝");

    let t2 = items[2].task.unwrap();
    assert!(t2.done);
    assert_eq!(&src[t2.at..t2.at + 1], "X");
    assert_eq!(plain(para_inlines(&items[2].blocks[0])), "대문자");

    assert_eq!(items[3].task, None);
    assert_eq!(items[4].task, None);
    assert_eq!(items[5].task, None);
    assert_eq!(items[6].task, None);

    let non_para = "- # [ ] 제목\n- > [x] 인용\n";
    let doc2 = parse(non_para).unwrap();
    let Kind::List { items: items2, .. } = &doc2.blocks[0].kind else {
        panic!("expected list");
    };
    assert_eq!(items2[0].task, None);
    assert_eq!(items2[1].task, None);

    let ordered = "1. [x] 번호\n";
    let doc3 = parse(ordered).unwrap();
    let Kind::List {
        start,
        items: items3,
        ..
    } = &doc3.blocks[0].kind
    else {
        panic!("expected ordered list");
    };
    assert_eq!(*start, Some(1));
    assert!(items3[0].task.unwrap().done);
}

#[test]
fn callouts_valid_and_invalid() {
    let src = "> [!NOTE]\n> 본문\n\n> [!Warning]+ 제목 *강조*\n> 줄1\n> - 항목\n\n> [!TIP]-\n> 접힘\n\n> [!info] 한 줄만\n";
    let doc = parse(src).unwrap();
    assert_eq!(doc.blocks.len(), 4);
    match &doc.blocks[0].kind {
        Kind::Callout {
            name,
            title,
            folded,
            body,
        } => {
            assert_eq!(name, "note");
            assert!(title.is_empty());
            assert_eq!(*folded, None);
            assert_eq!(body.len(), 1);
        }
        other => panic!("expected callout, got {other:?}"),
    }
    match &doc.blocks[1].kind {
        Kind::Callout {
            name,
            title,
            folded,
            body,
        } => {
            assert_eq!(name, "warning");
            assert_eq!(plain(title), "제목 강조");
            assert_eq!(*folded, Some(false));
            assert_eq!(body.len(), 2);
        }
        other => panic!("expected callout, got {other:?}"),
    }
    match &doc.blocks[2].kind {
        Kind::Callout {
            name,
            title,
            folded,
            ..
        } => {
            assert_eq!(name, "tip");
            assert!(title.is_empty());
            assert_eq!(*folded, Some(true));
        }
        other => panic!("expected callout, got {other:?}"),
    }
    match &doc.blocks[3].kind {
        Kind::Callout {
            name, title, body, ..
        } => {
            assert_eq!(name, "info");
            assert_eq!(plain(title), "한 줄만");
            assert!(body.is_empty());
        }
        other => panic!("expected callout, got {other:?}"),
    }

    for non_callout in [
        "> [!]\n> x\n",
        "> [!a b] title\n",
        "> [!note]붙음\n",
        ">     [!note]\n",
        "> 첫 줄\n> [!note]\n",
    ] {
        let d = parse(non_callout).unwrap();
        assert!(matches!(d.blocks[0].kind, Kind::Quote(_)), "{non_callout}");
    }
}

#[test]
fn block_anchors_valid_and_invalid() {
    let src = "문단 ^p-1\n\n# 제목 ^h-1 ##\n\n세텍스트 ^s-1\n---\n\n- [x] 작업 ^t-1\n\n```rust\nfn a() {}\n```\n\n^code-1\n";
    let doc = parse(src).unwrap();
    assert_eq!(doc.blocks.len(), 5);
    assert_eq!(doc.blocks[0].anchor.as_deref(), Some("p-1"));
    assert_eq!(plain(para_inlines(&doc.blocks[0])), "문단");
    assert_eq!(doc.blocks[1].anchor.as_deref(), Some("h-1"));
    if let Kind::Heading { text, .. } = &doc.blocks[1].kind {
        assert_eq!(plain(text), "제목");
    } else {
        panic!("expected heading");
    }
    assert_eq!(doc.blocks[2].anchor.as_deref(), Some("s-1"));
    if let Kind::List { items, .. } = &doc.blocks[3].kind {
        assert_eq!(items[0].blocks[0].anchor.as_deref(), Some("t-1"));
        assert_eq!(plain(para_inlines(&items[0].blocks[0])), "작업");
    } else {
        panic!("expected list");
    }
    assert_eq!(doc.blocks[4].anchor.as_deref(), Some("code-1"));
    assert!(matches!(doc.blocks[4].kind, Kind::Code { .. }));

    let no_prev = "^alone\n";
    let d1 = parse(no_prev).unwrap();
    assert_eq!(d1.blocks.len(), 1);
    assert_eq!(d1.blocks[0].anchor, None);
    assert_eq!(plain(para_inlines(&d1.blocks[0])), "^alone");

    for invalid in [
        "붙음^id",
        "한글 ^한글",
        "밑줄 ^a_b",
        "빈 ^",
        "이스케이프 \\^id",
        "# ^only",
    ] {
        let d = parse(invalid).unwrap();
        assert_eq!(d.blocks[0].anchor, None, "{invalid}");
    }
}

#[test]
fn hidden_comments_block_and_inline() {
    let src = "앞\n%%\n비밀1\n비밀2\n%%\n뒤\n\n가 %%숨김%% 나\n\n**굵 %%숨%% 음**\n";
    let doc = parse(src).unwrap();
    assert_eq!(doc.blocks.len(), 4);
    assert_eq!(plain(para_inlines(&doc.blocks[0])), "앞");
    assert_eq!(plain(para_inlines(&doc.blocks[1])), "뒤");
    assert_eq!(plain(para_inlines(&doc.blocks[2])), "가  나");
    assert_eq!(plain(para_inlines(&doc.blocks[3])), "굵  음");

    let unclosed_block = "앞\n%%\n안 닫힘\n";
    let d1 = parse(unclosed_block).unwrap();
    assert_eq!(d1.blocks.len(), 1);
    assert!(plain(para_inlines(&d1.blocks[0])).contains("%%"));

    let in_code = "```\n%%\n보임\n%%\n```\n\n    %%\n    보임\n    %%\n";
    let d2 = parse(in_code).unwrap();
    assert_eq!(d2.blocks.len(), 2);
    if let Kind::Code { text, .. } = &d2.blocks[0].kind {
        assert!(text.contains("보임"));
    } else {
        panic!("expected code");
    }
    if let Kind::Code { text, .. } = &d2.blocks[1].kind {
        assert!(text.contains("보임"));
    } else {
        panic!("expected code");
    }

    let inline_neg = "미닫힘 %%끝\n\n`%%코드%%` \\%%이스케이프%% %하나%\n\n앞 %%문단\n\n넘김%%\n";
    let d3 = parse(inline_neg).unwrap();
    assert_eq!(plain(para_inlines(&d3.blocks[0])), "미닫힘 %%끝");
    assert_eq!(
        plain(para_inlines(&d3.blocks[1])),
        "%%코드%% %%이스케이프%% %하나%"
    );
    assert_eq!(plain(para_inlines(&d3.blocks[2])), "앞 %%문단");
    assert_eq!(plain(para_inlines(&d3.blocks[3])), "넘김%%");
}

#[test]
fn entities_allowlist_and_numeric() {
    let allowed = "&amp;&lt;&gt;&quot;&apos;&nbsp;&copy;&reg;&trade;&hellip;&mdash;&ndash;&lsquo;&rsquo;&ldquo;&rdquo;&laquo;&raquo;&times;&divide;&deg;&plusmn;&frac12;&frac14;&frac34;&middot;&bull;&larr;&rarr;&uarr;&darr;&harr;&sect;&para;&euro;&pound;&yen;&cent;&ouml;&auml;&uuml;&Ouml;&Auml;&Uuml;&szlig;";
    let doc = parse(allowed).unwrap();
    assert_eq!(
        plain(para_inlines(&doc.blocks[0])),
        "&<>\"'\u{00A0}©®™…—–‘’“”«»×÷°±½¼¾·•←→↑↓↔§¶€£¥¢öäüÖÄÜß"
    );

    let numeric = "&#44032; &#xAC00; &#X21; &#0; &#xD800; &#x110000;";
    let d_num = parse(numeric).unwrap();
    assert_eq!(
        plain(para_inlines(&d_num.blocks[0])),
        "가 가 ! \u{FFFD} \u{FFFD} \u{FFFD}"
    );

    let unsupported = "&AElig; &alpha; &notreal; &amp &#; &#x; &#12345678;";
    let d_bad = parse(unsupported).unwrap();
    assert_eq!(plain(para_inlines(&d_bad.blocks[0])), unsupported);
}

#[test]
fn cjk_emphasis_and_strike_highlight() {
    let d1 = parse("**값(단위)**은").unwrap();
    let inl = para_inlines(&d1.blocks[0]);
    assert_eq!(inl.len(), 2);
    assert!(matches!(&inl[0].span, Span::Strong(v) if plain(v) == "값(단위)"));
    assert_eq!(inl[1].span, Span::Text("은".to_owned()));

    let d2 =
        parse("은**(단위)**은 漢字**(注)**字 これは**(注)**です テスト**(注)**テスト 은_(단위)_은")
            .unwrap();
    let inl2 = para_inlines(&d2.blocks[0]);
    assert!(inl2.iter().any(|i| matches!(i.span, Span::Strong(_))));
    assert!(inl2.iter().any(|i| matches!(i.span, Span::Emphasis(_))));

    let d_ascii = parse("a**(b)**c 한글_내부_밑줄").unwrap();
    assert!(
        para_inlines(&d_ascii.blocks[0])
            .iter()
            .all(|i| matches!(i.span, Span::Text(_)))
    );

    let d_sh = parse(
        "~~취소~~ ==형광== 1~2시간 a=b=c ~~~셋~~~ ===셋=== ~~ 공백~~ ~~공백 ~~ == 공백== ==공백 ==",
    )
    .unwrap();
    let inl_sh = para_inlines(&d_sh.blocks[0]);
    assert!(matches!(&inl_sh[0].span, Span::Strike(v) if plain(v) == "취소"));
    assert!(matches!(&inl_sh[2].span, Span::Highlight(v) if plain(v) == "형광"));
    assert_eq!(
        plain(inl_sh),
        "취소 형광 1~2시간 a=b=c ~~~셋~~~ ===셋=== ~~ 공백~~ ~~공백 ~~ == 공백== ==공백 =="
    );
}

#[test]
fn wikilinks_tags_and_bare_urls() {
    let wiki_ok =
        "[[노트]] [[노트| 별칭 ]] [[노트#제목]] [[노트#^블록]] [[#제목]] ![[그림.png|설명]]";
    let d = parse(wiki_ok).unwrap();
    let inl = para_inlines(&d.blocks[0]);
    let wikis: Vec<&Span> = inl
        .iter()
        .map(|i| &i.span)
        .filter(|s| matches!(s, Span::Wiki { .. }))
        .collect();
    assert_eq!(wikis.len(), 6);
    assert_eq!(
        *wikis[0],
        Span::Wiki {
            note: "노트".to_owned(),
            place: None,
            alias: None,
            embed: false,
        }
    );
    assert_eq!(
        *wikis[1],
        Span::Wiki {
            note: "노트".to_owned(),
            place: None,
            alias: Some("별칭".to_owned()),
            embed: false,
        }
    );
    assert_eq!(
        *wikis[2],
        Span::Wiki {
            note: "노트".to_owned(),
            place: Some("제목".to_owned()),
            alias: None,
            embed: false,
        }
    );
    assert_eq!(
        *wikis[3],
        Span::Wiki {
            note: "노트".to_owned(),
            place: Some("^블록".to_owned()),
            alias: None,
            embed: false,
        }
    );
    assert_eq!(
        *wikis[4],
        Span::Wiki {
            note: String::new(),
            place: Some("제목".to_owned()),
            alias: None,
            embed: false,
        }
    );
    assert_eq!(
        *wikis[5],
        Span::Wiki {
            note: "그림.png".to_owned(),
            place: None,
            alias: Some("설명".to_owned()),
            embed: true,
        }
    );

    for bad_wiki in [
        "[[]]",
        "[[   ]]",
        "[[#]]",
        "[[|별칭]]",
        "[[줄\n바꿈]]",
        "[[안[괄호]]",
        "\\[[이스케이프]]",
    ] {
        let db = parse(bad_wiki).unwrap();
        assert!(
            para_inlines(&db.blocks[0])
                .iter()
                .all(|i| !matches!(i.span, Span::Wiki { .. })),
            "{bad_wiki}"
        );
    }

    let tag_src = "#첫줄 (#괄호) [#대] {#중} #한글/경로_1-2 #123 #0 foo#no 한글#no \\#esc";
    let dt = parse(tag_src).unwrap();
    let tags: Vec<&str> = para_inlines(&dt.blocks[0])
        .iter()
        .filter_map(|i| match &i.span {
            Span::Tag(t) => Some(t.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(tags, vec!["첫줄", "괄호", "대", "중", "한글/경로_1-2"]);

    let url_src = "보기 (https://example.com/a_(1).) 끝 http://example.org/x?!.,:*_~'\"<br> foohttps://example.com https://";
    let du = parse(url_src).unwrap();
    let links: Vec<(&str, String)> = para_inlines(&du.blocks[0])
        .iter()
        .filter_map(|i| match &i.span {
            Span::Link { target, text, .. } => Some((target.as_str(), plain(text))),
            _ => None,
        })
        .collect();
    assert_eq!(
        links,
        vec![
            (
                "https://example.com/a_(1)",
                "https://example.com/a_(1)".to_owned()
            ),
            ("http://example.org/x", "http://example.org/x".to_owned()),
        ]
    );
}

#[test]
fn an_address_inside_a_link_is_its_text() {
    for (src, target, shown) in [
        (
            "[https://a.b/c](https://a.b/c)",
            "https://a.b/c",
            "https://a.b/c",
        ),
        ("[글 **https://a.b** 끝](주소)", "주소", "글 https://a.b 끝"),
        ("[[1] http://a.b]", "http://a.b", "http://a.b"),
        (
            "http://[::1]:80/a",
            "http://[::1]:80/a",
            "http://[::1]:80/a",
        ),
    ] {
        let doc = parse(src).unwrap();
        let links: Vec<_> = para_inlines(&doc.blocks[0])
            .iter()
            .filter_map(|i| match &i.span {
                Span::Link { target, text, .. } => Some((target.as_str(), plain(text))),
                _ => None,
            })
            .collect();
        assert_eq!(links, [(target, shown.to_owned())], "{src:?}");
    }
    let doc = parse("![https://a.b](https://a.b)").unwrap();
    let Span::Image { alt, .. } = &para_inlines(&doc.blocks[0])[0].span else {
        panic!("expected image");
    };
    assert_eq!(alt[0].span, Span::Text("https://a.b".to_owned()));
}

#[test]
fn footnotes_stay_visible_as_text() {
    let doc = parse("본문[^1]\n\n[^1]: 참고\n").unwrap();
    let shown: Vec<_> = doc
        .blocks
        .iter()
        .map(|block| plain(para_inlines(block)))
        .collect();
    assert_eq!(shown, ["본문[^1]", "[^1]: 참고"]);
}

#[test]
fn raw_html_kept_literal_and_size_limit_checked() {
    let d = parse("<div>*강조*</div>\n\n<!-- 숨김아님 -->").unwrap();
    assert_eq!(plain(para_inlines(&d.blocks[0])), "<div>강조</div>");
    assert_eq!(plain(para_inlines(&d.blocks[1])), "<!-- 숨김아님 -->");

    let over = "a".repeat(MAX_SOURCE_BYTES + 1);
    assert_eq!(parse(&over), Err(Error::Limit("source bytes")));
}
