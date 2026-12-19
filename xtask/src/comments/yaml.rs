use super::{Finding, Kind, shell};

pub fn comments(src: &str, workflow: bool) -> Vec<Finding> {
    let mut scanner = Scanner {
        workflow,
        flow: 0,
        findings: Vec::new(),
        quote: None,
        block: None,
        plain_run: None,
    };
    let src = src.strip_prefix('\u{feff}').unwrap_or(src);
    let lines = src
        .replace("\r\n", "\n")
        .replace(['\r', '\u{85}', '\u{2028}', '\u{2029}'], "\n");
    for (index, line) in lines.split('\n').enumerate() {
        scanner.line(index + 1, line);
    }
    scanner.close_block();
    scanner.findings.sort_by_key(|f| (f.line, f.column));
    scanner.findings
}

struct RunLine {
    number: usize,
    text: String,
}

struct Block {
    owner: usize,
    content: Option<usize>,
    run: Option<Vec<RunLine>>,
}

impl Block {
    fn holds(&mut self, line: &str) -> bool {
        if line.trim().is_empty() {
            return true;
        }
        let indent = indentation(line);
        match self.content {
            Some(content) => indent >= content,
            None if indent > self.owner => {
                self.content = Some(indent);
                true
            }
            None => false,
        }
    }
}

struct Scanner {
    workflow: bool,
    flow: usize,
    findings: Vec<Finding>,
    quote: Option<char>,
    block: Option<Block>,
    plain_run: Option<usize>,
}

impl Scanner {
    fn report(&mut self, line: usize, column: usize, kind: Kind) {
        self.findings.push(Finding { line, column, kind });
    }

    fn line(&mut self, number: usize, line: &str) {
        if let Some(block) = &mut self.block {
            if block.holds(line) {
                if let Some(run) = &mut block.run {
                    run.push(RunLine {
                        number,
                        text: line.to_string(),
                    });
                }
                return;
            }
            self.close_block();
        }
        if let Some(owner) = self.plain_run.take() {
            let indent = indentation(line);
            let rest = line.get(indent..).unwrap_or("");
            if rest.trim().is_empty() {
                self.plain_run = Some(owner);
            } else if indent > owner && !rest.starts_with('#') {
                self.report(number, indent + 1, Kind::WorkflowForm);
            }
        }
        self.scan(number, line);
    }

    fn close_block(&mut self) {
        if let Some(Block {
            content,
            run: Some(lines),
            ..
        }) = self.block.take()
        {
            self.check_run_block(content.unwrap_or(0), &lines);
        }
    }

    fn check_run_block(&mut self, indent: usize, lines: &[RunLine]) {
        let text: String = lines
            .iter()
            .map(|line| {
                line.text
                    .chars()
                    .skip(indent)
                    .chain(['\n'])
                    .collect::<String>()
            })
            .collect();
        for finding in shell::comments(&text, false) {
            if let Some(source) = finding.line.checked_sub(1).and_then(|i| lines.get(i)) {
                self.report(source.number, finding.column + indent, finding.kind);
            }
        }
    }

    fn scan(&mut self, number: usize, line: &str) {
        let chars: Vec<char> = line.chars().collect();
        let mut index = 0;
        let mut node_start = true;
        let mut after_space = true;
        let mut after_quote = false;
        let mut owner = indentation(line);
        let mut scalar_start = None;
        let mut run_key = None;
        let mut run_value = None;
        let mut value_end = chars.len();
        let mut flow = self.flow;
        while let Some(&c) = chars.get(index) {
            if let Some(quote) = self.quote {
                if quote == '"' && c == '\\' {
                    index += 2;
                    continue;
                }
                if c == quote {
                    if quote == '\'' && chars.get(index + 1) == Some(&'\'') {
                        index += 2;
                        continue;
                    }
                    self.quote = None;
                    after_quote = true;
                }
                index += 1;
                after_space = false;
                continue;
            }
            if c == '#' && after_space {
                self.report(number, index + 1, Kind::YamlComment);
                value_end = index;
                break;
            }
            if c == ' ' || c == '\t' {
                after_space = true;
                index += 1;
                continue;
            }
            after_space = false;
            let rest = chars.get(index + 1..).unwrap_or(&[]);
            let next_blank = rest.first().is_none_or(|n| *n == ' ' || *n == '\t');
            if node_start {
                let header = matches!(c, '|' | '>').then(|| block_header(rest)).flatten();
                let run_block = match (run_key.take(), c, header) {
                    (Some(_), '|', Some(_)) => true,
                    (
                        Some(_),
                        '|' | '>' | '\'' | '"' | '[' | '{' | '!' | '&' | '*' | '%' | '@' | '`',
                        _,
                    ) => {
                        self.report(number, index + 1, Kind::WorkflowForm);
                        false
                    }
                    (Some(_), _, _) => {
                        run_value = Some(index);
                        false
                    }
                    (None, '!' | '&' | '*', _) if self.workflow => {
                        self.report(number, index + 1, Kind::WorkflowForm);
                        false
                    }
                    (None, '?', _) if self.workflow && next_blank => {
                        self.report(number, index + 1, Kind::WorkflowForm);
                        false
                    }
                    (None, _, _) => false,
                };
                match c {
                    '-' | '?' if next_blank => {
                        owner = index;
                        index += 1;
                        continue;
                    }
                    '|' | '>' if header.is_some() => {
                        self.block = Some(Block {
                            owner,
                            content: header.flatten().map(|extra| owner + extra),
                            run: run_block.then(Vec::new),
                        });
                        node_start = false;
                        index += 1;
                        continue;
                    }
                    '[' | '{' => {
                        flow += 1;
                        index += 1;
                        continue;
                    }
                    '\'' | '"' => {
                        self.quote = Some(c);
                        scalar_start = Some(index);
                        node_start = false;
                        index += 1;
                        continue;
                    }
                    _ => {
                        scalar_start = Some(index);
                        node_start = false;
                    }
                }
            }
            match c {
                ':' if next_blank || flow > 0 || after_quote => {
                    let key: String = scalar_start
                        .and_then(|start| chars.get(start..index))
                        .unwrap_or(&[])
                        .iter()
                        .collect();
                    let key = key.trim();
                    if self.workflow {
                        if key.starts_with('"') && key.contains('\\') {
                            self.report(
                                number,
                                scalar_start.unwrap_or(index) + 1,
                                Kind::WorkflowForm,
                            );
                        }
                        if key.trim_matches(['"', '\'']) == "run" {
                            if flow > 0 {
                                self.report(
                                    number,
                                    scalar_start.unwrap_or(index) + 1,
                                    Kind::WorkflowForm,
                                );
                            } else {
                                run_key = scalar_start;
                            }
                        }
                    }
                    owner = scalar_start.unwrap_or(owner);
                    scalar_start = None;
                    run_value = None;
                    node_start = true;
                }
                ',' if flow > 0 => node_start = true,
                ']' | '}' if flow > 0 => flow -= 1,
                _ => {}
            }
            after_quote = false;
            index += 1;
        }
        self.flow = flow;
        if let Some(key) = run_key {
            self.report(number, key + 1, Kind::WorkflowForm);
        }
        if let Some(start) = run_value {
            let text: String = chars.get(start..value_end).unwrap_or(&[]).iter().collect();
            for finding in shell::comments(text.trim_end(), false) {
                self.report(number, start + finding.column, finding.kind);
            }
            self.plain_run = Some(owner);
        }
    }
}

fn indentation(line: &str) -> usize {
    line.chars().take_while(|c| *c == ' ').count()
}

fn block_header(rest: &[char]) -> Option<Option<usize>> {
    let indicators = rest
        .iter()
        .take_while(|c| c.is_ascii_digit() || **c == '+' || **c == '-')
        .count();
    let tail = rest.get(indicators..).unwrap_or(&[]);
    let valid = match tail.first() {
        None => true,
        Some(' ' | '\t') => tail
            .iter()
            .find(|c| **c != ' ' && **c != '\t')
            .is_none_or(|c| *c == '#'),
        Some(_) => false,
    };
    let extra = rest
        .get(..indicators)
        .unwrap_or(&[])
        .iter()
        .find_map(|c| c.to_digit(10))
        .and_then(|digit| usize::try_from(digit).ok());
    valid.then_some(extra)
}

#[cfg(test)]
mod tests {
    use super::comments;
    use crate::comments::Kind;

    fn found(src: &str, workflow: bool) -> Vec<(usize, usize, Kind)> {
        comments(src, workflow)
            .into_iter()
            .map(|f| (f.line, f.column, f.kind))
            .collect()
    }

    #[test]
    fn hash_at_line_start_or_after_space_is_a_comment() {
        assert_eq!(
            found("# top\nkey: value # tail\nurl: http://a#b\n", false),
            [(1, 1, Kind::YamlComment), (2, 12, Kind::YamlComment)]
        );
    }

    #[test]
    fn quoted_scalars_hide_hashes() {
        let src = "a: 'x # y'\nb: \"x # \\\" y\"\nc: 'it''s # z'\nd: \"multi\n  # line\"\ne: it's # real\n";
        assert_eq!(found(src, false), [(6, 9, Kind::YamlComment)]);
    }

    #[test]
    fn block_scalar_bodies_are_not_comments() {
        let src =
            "a: |\n  # x\nb: >\n  # y\nc: |-\n  # z\nd: >+\n  # w\ne: |2\n   # v\nnext: x # c\n";
        assert_eq!(found(src, false), [(11, 9, Kind::YamlComment)]);
    }

    #[test]
    fn block_bodies_end_below_their_indentation() {
        assert_eq!(
            found("k: |2\n  text\n # hidden\n", false),
            [(3, 2, Kind::YamlComment)]
        );
        assert_eq!(
            found("k: |\n    text\n  # hidden\n", false),
            [(3, 3, Kind::YamlComment)]
        );
    }

    #[test]
    fn block_ends_at_a_sibling_key() {
        let src = "- run: |\n    # body\n  name: y # c\n";
        assert_eq!(found(src, false), [(3, 11, Kind::YamlComment)]);
    }

    #[test]
    fn block_header_may_carry_a_comment() {
        assert_eq!(
            found("a: | # c\n  # body\n", false),
            [(1, 6, Kind::YamlComment)]
        );
    }

    #[test]
    fn workflow_run_values_are_checked_as_shell() {
        let src = concat!(
            "steps:\n",
            "  - run: |\n",
            "      echo a\n",
            "      # shell\n",
            "      echo b # tail\n",
            "  - run: echo c;#x\n",
            "  - run: |2\n",
            "      cat <<EOF\n",
            "      # body\n",
            "      EOF\n",
        );
        assert_eq!(
            found(src, true),
            [
                (4, 7, Kind::ShellComment),
                (5, 14, Kind::ShellComment),
                (6, 17, Kind::ShellComment),
            ]
        );
        assert!(found(src, false).is_empty());
    }

    #[test]
    fn workflow_run_values_must_be_plain_lines_or_literal_blocks() {
        let src = concat!(
            "- run: >\n",
            "    echo a\n",
            "- run: 'echo b'\n",
            "- run:\n",
            "    echo c\n",
            "- run: echo d\n",
            "    ;# more\n",
            "- {run: echo e}\n",
            "- \"run\":echo f;# g\n",
            "- run: *alias\n",
            "- &anchor name: x\n",
            "- ? run\n",
            "  : echo g\n",
            "- \"r\\u0075n\": x\n",
            "- run: \"echo ok\n",
            "    # hidden\"\n",
        );
        assert_eq!(
            found(src, true),
            [
                (1, 8, Kind::WorkflowForm),
                (3, 8, Kind::WorkflowForm),
                (4, 3, Kind::WorkflowForm),
                (7, 5, Kind::WorkflowForm),
                (8, 4, Kind::WorkflowForm),
                (9, 16, Kind::ShellComment),
                (10, 8, Kind::WorkflowForm),
                (11, 3, Kind::WorkflowForm),
                (12, 3, Kind::WorkflowForm),
                (14, 3, Kind::WorkflowForm),
                (15, 8, Kind::WorkflowForm),
            ]
        );
    }

    #[test]
    fn workflow_flow_depth_survives_line_breaks() {
        assert_eq!(
            found("steps: [{\n  run: echo ok\n}]\nrun: echo ok", true),
            [(2, 3, Kind::WorkflowForm)]
        );
        assert_eq!(
            found("\u{feff}run: echo;#x", true),
            [(1, 11, Kind::ShellComment)]
        );
    }

    #[test]
    fn every_yaml_line_break_ends_a_line() {
        assert_eq!(
            found("steps:\r  - run: \"echo ok\"\r", true),
            [(2, 10, Kind::WorkflowForm)]
        );
        assert_eq!(
            found("a: 1\r\nb: 2 # c\u{2028}c: 3 # d\n", false),
            [(2, 6, Kind::YamlComment), (3, 6, Kind::YamlComment)]
        );
    }

    #[test]
    fn flow_collections_separate_nodes() {
        assert_eq!(
            found("a: [x, 'y # z', w] # c\nb: {k: \"#\"}\n", false),
            [(1, 20, Kind::YamlComment)]
        );
    }
}
