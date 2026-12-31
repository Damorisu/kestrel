use kestrel_diagram::{Why, read};
use kestrel_ui::{Fixed, Mode, Theme};
#[test]
#[ignore]
fn fuzz_diagram() {
    kestrel_base::fuzz::run(
        "diagram",
        &[
            b"graph LR;A[<bad>&amp;]-->B;B-->A",
            b"flowchart\nsubgraph g\nA & B --> C\nend\nD-->A",
            b"sequenceDiagram\nparticipant A\nalt a\nA-->>B: <test>\nend",
            b"timeline\nsection s\n12:30 : go\n: <a>",
            b"mindmap\n root((x))\n  y\n  z",
            b"-->B\n",
            b"\nA-.->C\n",
            b"\nNote over A,B: hello",
            b"\n  ))abc((",
            b"\n: time",
        ],
        |bytes| {
            let text = String::from_utf8_lossy(bytes);
            if let Ok(d) = read(&text) {
                match d.lay_out(400., &Fixed) {
                    Ok(p) => {
                        let svg = p.svg(Theme::new(Mode::Light));
                        for tag in svg.split('<').skip(1) {
                            if ![
                                "svg ",
                                "rect ",
                                "polygon ",
                                "polyline ",
                                "text ",
                                "tspan ",
                                "/tspan>",
                                "/text>",
                                "/svg>",
                            ]
                            .iter()
                            .any(|t| tag.starts_with(t))
                            {
                                return Err("unescaped tag".into());
                            }
                        }
                    }
                    Err(e) if e.why == Why::Tangled => (),
                    Err(e) => return Err(e.to_string()),
                }
            }
            Ok(())
        },
    )
    .unwrap();
}
