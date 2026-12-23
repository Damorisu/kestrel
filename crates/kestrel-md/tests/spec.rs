#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use kestrel_base::{hex, sha256};
use kestrel_json::{Value, parse as parse_json};
use kestrel_md::{Block, Document, Inline, Kind, Span, parse};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

const OFFICIAL_SPEC: &str = "d431b29d97b6f73e69d547109cf5081578fac931e72afe95639ebe766c1b2a20";
const UNSUPPORTED: &[(u32, &str)] = &[
    (21, "html"),
    (25, "entity"),
    (31, "html"),
    (64, "tag"),
    (96, "front"),
    (98, "front"),
    (148, "html"),
    (149, "html"),
    (150, "html"),
    (151, "html"),
    (152, "html"),
    (153, "html"),
    (154, "html"),
    (155, "html"),
    (156, "html"),
    (157, "html"),
    (158, "html"),
    (159, "html"),
    (160, "html"),
    (161, "html"),
    (162, "html"),
    (163, "html"),
    (164, "html"),
    (165, "html"),
    (166, "html"),
    (167, "html"),
    (168, "html"),
    (169, "html"),
    (170, "html"),
    (171, "html"),
    (172, "html"),
    (173, "html"),
    (174, "html"),
    (175, "html"),
    (176, "html"),
    (177, "html"),
    (178, "html"),
    (179, "html"),
    (180, "html"),
    (181, "html"),
    (182, "html"),
    (183, "html"),
    (184, "html"),
    (185, "html"),
    (186, "html"),
    (187, "html"),
    (188, "html"),
    (189, "html"),
    (190, "html"),
    (191, "html"),
    (201, "html"),
    (308, "html"),
    (309, "html"),
    (344, "html"),
    (475, "html"),
    (476, "html"),
    (477, "html"),
    (491, "html"),
    (494, "html"),
    (524, "html"),
    (536, "html"),
    (548, "wiki"),
    (559, "wiki"),
    (590, "wiki"),
    (602, "bare"),
    (608, "bare"),
    (611, "bare"),
    (613, "html"),
    (614, "html"),
    (615, "html"),
    (616, "html"),
    (617, "html"),
    (623, "html"),
    (625, "html"),
    (626, "html"),
    (627, "html"),
    (628, "html"),
    (629, "html"),
    (630, "html"),
    (631, "html"),
    (642, "html"),
    (643, "html"),
];

fn files(dir: &Path) -> BTreeSet<String> {
    fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect()
}

fn escape_html(s: &str, out: &mut String) {
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
}

fn encode_uri(s: &str, out: &mut String) {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'%'
            && i + 2 < bytes.len()
            && bytes[i + 1].is_ascii_hexdigit()
            && bytes[i + 2].is_ascii_hexdigit()
        {
            out.push('%');
            out.push(char::from(bytes[i + 1]));
            out.push(char::from(bytes[i + 2]));
            i += 3;
            continue;
        }
        if b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'-' | b'_'
                    | b'.'
                    | b'!'
                    | b'~'
                    | b'*'
                    | b'\''
                    | b'('
                    | b')'
                    | b';'
                    | b'/'
                    | b'?'
                    | b':'
                    | b'@'
                    | b'&'
                    | b'='
                    | b'+'
                    | b'$'
                    | b','
                    | b'#'
            )
        {
            if b == b'&' {
                out.push_str("&amp;");
            } else {
                out.push(char::from(b));
            }
        } else {
            let hex_digits = b"0123456789ABCDEF";
            out.push('%');
            out.push(char::from(hex_digits[usize::from(b >> 4)]));
            out.push(char::from(hex_digits[usize::from(b & 0x0F)]));
        }
        i += 1;
    }
}

fn render_alt(inlines: &[Inline], out: &mut String) {
    for inl in inlines {
        match &inl.span {
            Span::Text(s) | Span::Code(s) => escape_html(s, out),
            Span::Emphasis(v)
            | Span::Strong(v)
            | Span::Strike(v)
            | Span::Highlight(v)
            | Span::Link { text: v, .. }
            | Span::Image { alt: v, .. } => render_alt(v, out),
            Span::Wiki {
                note, place, alias, ..
            } => {
                if let Some(a) = alias {
                    escape_html(a, out);
                } else {
                    escape_html(note, out);
                    if let Some(p) = place {
                        out.push('#');
                        escape_html(p, out);
                    }
                }
            }
            Span::Tag(t) => {
                out.push('#');
                escape_html(t, out);
            }
            Span::Soft | Span::Break => out.push('\n'),
        }
    }
}

fn render_inlines(inlines: &[Inline], out: &mut String) {
    for inl in inlines {
        match &inl.span {
            Span::Text(s) => escape_html(s, out),
            Span::Code(s) => {
                out.push_str("<code>");
                escape_html(s, out);
                out.push_str("</code>");
            }
            Span::Emphasis(v) => {
                out.push_str("<em>");
                render_inlines(v, out);
                out.push_str("</em>");
            }
            Span::Strong(v) => {
                out.push_str("<strong>");
                render_inlines(v, out);
                out.push_str("</strong>");
            }
            Span::Strike(v) => {
                out.push_str("<del>");
                render_inlines(v, out);
                out.push_str("</del>");
            }
            Span::Highlight(v) => {
                out.push_str("<mark>");
                render_inlines(v, out);
                out.push_str("</mark>");
            }
            Span::Link {
                target,
                title,
                text,
            } => {
                out.push_str("<a href=\"");
                encode_uri(target, out);
                out.push('"');
                if !title.is_empty() {
                    out.push_str(" title=\"");
                    escape_html(title, out);
                    out.push('"');
                }
                out.push('>');
                render_inlines(text, out);
                out.push_str("</a>");
            }
            Span::Image { target, title, alt } => {
                out.push_str("<img src=\"");
                encode_uri(target, out);
                out.push_str("\" alt=\"");
                render_alt(alt, out);
                out.push('"');
                if !title.is_empty() {
                    out.push_str(" title=\"");
                    escape_html(title, out);
                    out.push('"');
                }
                out.push_str(" />");
            }
            Span::Wiki {
                note,
                place,
                alias,
                embed,
            } => {
                out.push_str("<wiki");
                if *embed {
                    out.push_str(" embed=\"true\"");
                }
                out.push_str(" note=\"");
                escape_html(note, out);
                out.push('"');
                if let Some(p) = place {
                    out.push_str(" place=\"");
                    escape_html(p, out);
                    out.push('"');
                }
                if let Some(a) = alias {
                    out.push_str(" alias=\"");
                    escape_html(a, out);
                    out.push('"');
                }
                out.push_str(" />");
            }
            Span::Tag(t) => {
                out.push_str("<tag>");
                escape_html(t, out);
                out.push_str("</tag>");
            }
            Span::Soft => out.push('\n'),
            Span::Break => out.push_str("<br />\n"),
        }
    }
}

fn render_blocks(blocks: &[Block], out: &mut String, tight: bool) {
    for (idx, block) in blocks.iter().enumerate() {
        match &block.kind {
            Kind::Paragraph(inlines) => {
                if tight {
                    render_inlines(inlines, out);
                    if idx + 1 < blocks.len() {
                        out.push('\n');
                    }
                } else {
                    out.push_str("<p>");
                    render_inlines(inlines, out);
                    out.push_str("</p>\n");
                }
            }
            Kind::Heading { level, text } => {
                out.push_str(&format!("<h{level}>"));
                render_inlines(text, out);
                out.push_str(&format!("</h{level}>\n"));
            }
            Kind::Code { info, text } => {
                let lang = info.split([' ', '\t']).next().unwrap_or("");
                if lang.is_empty() {
                    out.push_str("<pre><code>");
                } else {
                    out.push_str("<pre><code class=\"language-");
                    escape_html(lang, out);
                    out.push_str("\">");
                }
                escape_html(text, out);
                out.push_str("</code></pre>\n");
            }
            Kind::Quote(children) => {
                out.push_str("<blockquote>\n");
                render_blocks(children, out, false);
                out.push_str("</blockquote>\n");
            }
            Kind::Callout {
                name, title, body, ..
            } => {
                out.push_str("<callout name=\"");
                escape_html(name, out);
                out.push_str("\">");
                render_inlines(title, out);
                render_blocks(body, out, false);
                out.push_str("</callout>\n");
            }
            Kind::List {
                start,
                tight: is_tight,
                items,
            } => {
                match start {
                    None => out.push_str("<ul>\n"),
                    Some(1) => out.push_str("<ol>\n"),
                    Some(n) => out.push_str(&format!("<ol start=\"{n}\">\n")),
                }
                for item in items {
                    if item.blocks.is_empty() {
                        out.push_str("<li></li>\n");
                        continue;
                    }
                    let first_para = matches!(item.blocks[0].kind, Kind::Paragraph(_));
                    if *is_tight && first_para {
                        out.push_str("<li>");
                    } else {
                        out.push_str("<li>\n");
                    }
                    render_blocks(&item.blocks, out, *is_tight);
                    out.push_str("</li>\n");
                }
                if start.is_some() {
                    out.push_str("</ol>\n");
                } else {
                    out.push_str("</ul>\n");
                }
            }
            Kind::Table { .. } => out.push_str("<table></table>\n"),
            Kind::Rule => out.push_str("<hr />\n"),
        }
    }
}

fn render_doc(doc: &Document) -> String {
    let mut out = String::new();
    render_blocks(&doc.blocks, &mut out, false);
    out
}

#[test]
fn commonmark_spec_and_hashes() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/data/commonmark-0.31.2");
    assert_eq!(
        files(&root),
        BTreeSet::from(["LICENSE".into(), "SHA256SUMS".into(), "spec.json".into()])
    );
    let mut expected_files = BTreeSet::from(["LICENSE".to_owned(), "spec.json".to_owned()]);
    for line in fs::read_to_string(root.join("SHA256SUMS")).unwrap().lines() {
        let (hash, path) = line.split_once("  ").unwrap();
        assert!(expected_files.remove(path), "unexpected file {path}");
        let bytes = fs::read(root.join(path)).unwrap();
        assert_eq!(hex::encode(&sha256::digest(&bytes)), hash, "{path}");
    }
    assert!(expected_files.is_empty());

    let raw = fs::read_to_string(root.join("spec.json")).unwrap();
    let official = raw.replace("\\u0040", "@");
    let official = hex::encode(&sha256::digest(official.as_bytes()));
    assert_eq!(official, OFFICIAL_SPEC);
    let json = parse_json(raw.as_bytes()).unwrap();
    let examples = json.as_array().unwrap();
    assert_eq!(examples.len(), 652);

    let unsupported: BTreeMap<u32, &str> = UNSUPPORTED.iter().copied().collect();
    assert_eq!(unsupported.len(), UNSUPPORTED.len());

    let mut unexpected_fail = Vec::new();
    let mut unexpected_pass = Vec::new();
    for item in examples {
        let num = match item.get("example").unwrap() {
            Value::Number(n) => n.as_u64().unwrap() as u32,
            _ => panic!("example number"),
        };
        let md = item.get("markdown").unwrap().as_str().unwrap();
        let want = item.get("html").unwrap().as_str().unwrap();
        let section = item.get("section").unwrap().as_str().unwrap();
        let doc = parse(md).unwrap();
        let got = render_doc(&doc);
        let matches = got == want;
        match (unsupported.get(&num), matches) {
            (None, true) => {}
            (None, false) => {
                unexpected_fail.push((num, section.to_owned(), md.to_owned(), want.to_owned(), got))
            }
            (Some(reason), true) => unexpected_pass.push((num, *reason)),
            (Some(_), false) => {}
        }
    }

    if !unexpected_fail.is_empty() || !unexpected_pass.is_empty() {
        eprintln!("unexpected failures: {}", unexpected_fail.len());
        for (num, sec, md, want, got) in &unexpected_fail {
            eprintln!("FAIL #{num} [{sec}]\n  md:   {md:?}\n  want: {want:?}\n  got:  {got:?}");
        }
        eprintln!("unexpected passes: {}", unexpected_pass.len());
        for (num, reason) in &unexpected_pass {
            eprintln!("PASS #{num} ({reason})");
        }
        panic!(
            "{} unexpected failures, {} unexpected passes",
            unexpected_fail.len(),
            unexpected_pass.len()
        );
    }
}
