use kestrel_diagram::read;
use kestrel_ui::{Builder, Fixed, Mode, Theme};
use std::{
    fmt::Write,
    time::{Duration, Instant},
};
#[test]
#[ignore = "speed"]
fn speed_flow_layout_and_draw() {
    for (n, m, limit) in [(200, 300, 50), (500, 1000, 200)] {
        let mut s = String::from("flowchart LR\n");
        for i in 0..n {
            writeln!(s, "N{i}[항목 {i}]").unwrap()
        }
        for k in 0..m {
            let i = k % (n - 20);
            let j = i + 1 + ((k * 17 + k / (n - 20) * 7) % 20);
            if k % 5 == 0 {
                writeln!(s, "N{i} -->|조건 {k}| N{j}").unwrap()
            } else {
                writeln!(s, "N{i} --> N{j}").unwrap()
            }
        }
        let mut samples = vec![];
        for _ in 0..20 {
            let start = Instant::now();
            let p = read(&s).unwrap().lay_out(800., &Fixed).unwrap();
            let mut b = Builder::new(p.size()).unwrap();
            p.draw(
                p.size().rect(),
                p.size().rect(),
                Theme::new(Mode::Light),
                &Fixed,
                &mut b,
            )
            .unwrap();
            std::hint::black_box(b.finish().unwrap());
            samples.push(start.elapsed());
        }
        samples.sort();
        assert!(kestrel_base::speed::is_within(
            &format!("diagram {n}/{m} p95"),
            samples[18],
            Duration::from_millis(limit)
        ));
    }
}
