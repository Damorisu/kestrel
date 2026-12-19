use super::cursor::Cursor;
use super::{Finding, Kind};

const SHELLS: &[&str] = &["sh", "bash", "zsh", "dash", "ksh"];
const OPERATORS: &str = ";&|<>()";
const OPERATOR_TOKENS: [&str; 13] = [
    ";;&", "&>>", ";;", ";&", "&&", "&>", "||", "|&", "<&", "<>", ">>", ">&", ">|",
];
const BASH4_OPERATORS: [&str; 4] = [";;&", "&>>", ";&", "|&"];
const DESCRIPTOR_DUPLICATIONS: [&str; 2] = ["<&", ">&"];
const MAX_NESTING: usize = 64;

pub fn has_shell_shebang(text: &str) -> bool {
    let Some(rest) = text.lines().next().and_then(|line| line.strip_prefix("#!")) else {
        return false;
    };
    let mut words = rest.split_whitespace();
    let program = words.next().unwrap_or("");
    let name = program.rsplit('/').next().unwrap_or(program);
    let name = if name == "env" {
        words
            .find(|word| !word.starts_with('-') && !word.contains('='))
            .and_then(|word| word.rsplit('/').next())
            .unwrap_or("")
    } else {
        name
    };
    SHELLS.contains(&name)
}

pub fn comments(src: &str, allow_shebang: bool) -> Vec<Finding> {
    let mut shell = Shell::new(src, 0);
    shell.flag_reserved_bytes(src);
    if allow_shebang && src.starts_with("#!") {
        shell.shebang();
    }
    shell.code(End::Eof);
    for heredoc in std::mem::take(&mut shell.heredocs) {
        shell.unclosed(heredoc.at);
    }
    shell.findings
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    Eof,
    Paren,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Regex {
    Off,
    Waiting,
    Word,
}

type Position = (usize, usize);

struct Heredoc {
    delimiter: String,
    strip_tabs: bool,
    quoted: bool,
    at: Position,
}

struct Shell<'a> {
    cursor: Cursor<'a>,
    findings: Vec<Finding>,
    heredocs: Vec<Heredoc>,
    nesting: usize,
    limit_reported: bool,
    refused: bool,
    grouped: usize,
    in_braces: usize,
}

fn is_blank(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n')
}

fn ends_word(c: Option<char>) -> bool {
    c.is_none_or(|c| is_blank(c) || OPERATORS.contains(c))
}

impl<'a> Shell<'a> {
    fn new(src: &'a str, nesting: usize) -> Self {
        let mut cursor = Cursor::new(src);
        cursor.joins_lines = true;
        Shell {
            cursor,
            findings: Vec::new(),
            heredocs: Vec::new(),
            nesting,
            limit_reported: false,
            refused: false,
            grouped: 0,
            in_braces: 0,
        }
    }

    fn position(&mut self) -> Position {
        self.cursor.skip_joins();
        (self.cursor.line, self.cursor.column)
    }

    fn flag(&mut self, kind: Kind) {
        let at = self.position();
        self.flag_at(at, kind);
    }

    fn flag_at(&mut self, (line, column): Position, kind: Kind) {
        self.refused |= kind != Kind::ShellComment;
        self.findings.push(Finding { line, column, kind });
    }

    fn unclosed(&mut self, at: Position) {
        if !self.refused {
            self.flag_at(at, Kind::ShellForm);
        }
    }

    fn flag_reserved_bytes(&mut self, src: &str) {
        for (index, line) in src.split('\n').enumerate() {
            for (column, c) in line.chars().enumerate() {
                if matches!(c, '\0' | '\u{1}' | '\u{7f}') {
                    self.flag_at((index + 1, column + 1), Kind::ShellForm);
                }
            }
        }
    }

    fn comment(&mut self) {
        self.flag(Kind::ShellComment);
        while self.cursor.peek_raw().is_some_and(|c| c != '\n') {
            self.cursor.bump_raw();
        }
    }

    fn shebang(&mut self) {
        self.cursor.bump_raw();
        self.cursor.bump_raw();
        while let Some(c) = self.cursor.peek_raw() {
            match c {
                '\n' => return,
                '#' => {
                    self.comment();
                    return;
                }
                _ => {
                    self.cursor.bump_raw();
                }
            }
        }
    }

    fn code(&mut self, end: End) -> bool {
        let mut word_start = true;
        let mut last = None;
        let mut depth = 0usize;
        let mut compound = None;
        let mut brackets = 0usize;
        let mut conditional = false;
        let mut regex = Regex::Off;
        while let Some(c) = self.cursor.peek(0) {
            let mut refused = brackets > 0 && ends_word(Some(c));
            if refused {
                brackets = 0;
            }
            refused |= c == '(' && matches!(last, Some('?' | '*' | '+' | '@' | '!'));
            refused |= self.closing_brace(c);
            refused |= conditional && c == '(' && self.cursor.starts_with("((");
            regex = match regex {
                Regex::Off => Regex::Off,
                _ if "(|<>".contains(c) => {
                    refused = true;
                    Regex::Off
                }
                Regex::Waiting if c == ' ' || c == '\t' => Regex::Waiting,
                _ if ends_word(Some(c)) => Regex::Off,
                _ => Regex::Word,
            };
            if refused {
                self.flag(Kind::ShellForm);
            }
            match c {
                '\n' => {
                    self.cursor.bump();
                    self.heredoc_bodies();
                    word_start = true;
                }
                ' ' | '\t' => {
                    self.cursor.bump();
                    word_start = true;
                }
                '#' if word_start => self.comment(),
                '\\' => {
                    self.unquoted_escape();
                    word_start = false;
                }
                '\'' => {
                    self.single_quoted();
                    word_start = false;
                }
                '"' => {
                    self.double_quoted();
                    word_start = false;
                }
                '`' => {
                    self.backtick();
                    word_start = false;
                }
                '$' => {
                    self.dollar(false);
                    word_start = false;
                }
                '=' if word_start
                    && self.cursor.peek(1) == Some('~')
                    && ends_word(self.cursor.peek(2)) =>
                {
                    self.cursor.bump_n(2);
                    regex = Regex::Waiting;
                    word_start = false;
                }
                '<' if self.cursor.starts_with("<<<") => {
                    self.cursor.bump_n(3);
                    word_start = true;
                }
                '<' if self.cursor.starts_with("<<") => {
                    if self.grouped > 0 {
                        self.flag(Kind::ShellForm);
                    }
                    let at = self.position();
                    self.cursor.bump_n(2);
                    self.heredoc_operator(at);
                    word_start = true;
                }
                '<' | '>' if self.cursor.peek(1) == Some('(') => {
                    self.process_substitution();
                    word_start = false;
                }
                '(' if !conditional && self.cursor.starts_with("((") => {
                    let at = self.position();
                    self.cursor.bump_n(2);
                    self.arithmetic(')', at);
                    word_start = true;
                }
                '(' => {
                    self.cursor.bump();
                    depth += 1;
                    if last == Some('=') {
                        compound = Some(depth);
                    }
                    word_start = true;
                }
                ')' if depth == 0 && end == End::Paren => {
                    self.cursor.bump();
                    return true;
                }
                ')' => {
                    self.cursor.bump();
                    if compound == Some(depth) {
                        compound = None;
                    }
                    depth = depth.saturating_sub(1);
                    word_start = true;
                }
                '[' => {
                    if word_start && compound.is_none() && self.keyword_ahead("[[") {
                        conditional = true;
                    }
                    let standalone = word_start && compound.is_none() && self.test_bracket();
                    self.cursor.bump();
                    if standalone {
                        if self.cursor.peek(0) == Some('[') {
                            self.cursor.bump();
                        }
                    } else {
                        brackets += 1;
                    }
                    word_start = false;
                }
                ']' => {
                    if conditional && word_start && self.keyword_ahead("]]") {
                        conditional = false;
                    }
                    self.cursor.bump();
                    brackets = brackets.saturating_sub(1);
                    word_start = false;
                }
                'c' if word_start && end == End::Paren && self.keyword_ahead("case") => {
                    self.flag(Kind::ShellForm);
                    self.cursor.bump();
                    word_start = false;
                }
                _ if OPERATORS.contains(c) => {
                    self.operator();
                    word_start = true;
                }
                _ => {
                    self.cursor.bump();
                    word_start = false;
                }
            }
            last = Some(c);
        }
        false
    }

    fn unquoted_escape(&mut self) {
        self.cursor.bump();
        let escaped = self.cursor.bump_raw();
        if self.grouped > 0
            && matches!(escaped, Some(' ' | '\t'))
            && self.cursor.peek(0) == Some('#')
        {
            self.flag(Kind::ShellForm);
        }
    }

    fn operator(&mut self) {
        match OPERATOR_TOKENS
            .into_iter()
            .find(|token| self.cursor.starts_with(token))
        {
            Some(token) => {
                if BASH4_OPERATORS.contains(&token) {
                    self.flag(Kind::ShellForm);
                }
                self.cursor.bump_n(token.len());
                if DESCRIPTOR_DUPLICATIONS.contains(&token) {
                    self.closing_dash();
                }
            }
            None => {
                self.cursor.bump();
            }
        }
    }

    fn closing_dash(&mut self) {
        self.cursor.bump_while(|c| c == ' ' || c == '\t');
        if self.cursor.peek(0) == Some('-') {
            self.cursor.bump();
        }
    }

    fn closing_brace(&self, c: char) -> bool {
        c == '}' && self.in_braces > 0
    }

    fn test_bracket(&self) -> bool {
        let blank_after = |ahead| self.cursor.peek(ahead).is_none_or(is_blank);
        blank_after(1) || (self.cursor.peek(1) == Some('[') && blank_after(2))
    }

    fn keyword_ahead(&self, word: &str) -> bool {
        self.cursor.starts_with(word) && ends_word(self.cursor.peek(word.chars().count()))
    }

    fn enter(&mut self) -> bool {
        if self.nesting < MAX_NESTING {
            self.nesting += 1;
            return true;
        }
        if !self.limit_reported {
            self.limit_reported = true;
            self.flag(Kind::NestingLimit);
        }
        false
    }

    fn leave(&mut self) {
        self.nesting -= 1;
    }

    fn dollar(&mut self, quoted: bool) {
        let at = self.position();
        self.cursor.bump();
        match self.cursor.peek(0) {
            Some('$') => {
                self.cursor.bump();
                if matches!(self.cursor.peek(0), Some('\'' | '(' | '{' | '[')) {
                    self.flag(Kind::ShellForm);
                }
            }
            Some('(' | '{' | '[') => {
                if self.enter() {
                    self.expansion(quoted, at);
                    self.leave();
                }
            }
            Some('\'') if !quoted => {
                self.cursor.bump();
                if !self.cursor.bump_escaped('\'') {
                    self.unclosed(at);
                }
            }
            _ => {}
        }
    }

    fn expansion(&mut self, quoted: bool, at: Position) {
        match self.cursor.peek(0) {
            Some('{') => {
                if matches!(self.cursor.peek(1), Some(' ' | '\t' | '\n' | '|')) {
                    self.flag(Kind::ShellForm);
                }
                self.cursor.bump();
                self.braced(quoted, at);
            }
            Some('(') if self.cursor.peek(1) == Some('(') => {
                self.cursor.bump_n(2);
                self.arithmetic(')', at);
            }
            Some('(') => {
                self.cursor.bump();
                self.substitution(at);
            }
            Some('[') => {
                self.flag(Kind::ShellForm);
                self.cursor.bump();
                self.arithmetic(']', at);
            }
            _ => {}
        }
    }

    fn process_substitution(&mut self) {
        let at = self.position();
        if !self
            .findings
            .last()
            .is_some_and(|f| (f.line, f.column, f.kind) == (at.0, at.1, Kind::ShellForm))
        {
            self.flag_at(at, Kind::ShellForm);
        }
        self.cursor.bump();
        if self.enter() {
            self.cursor.bump();
            self.substitution(at);
            self.leave();
        }
    }

    fn substitution(&mut self, at: Position) {
        let outer = std::mem::take(&mut self.heredocs);
        self.grouped += 1;
        let closed = self.code(End::Paren);
        self.grouped -= 1;
        self.heredocs = outer;
        if !closed {
            self.unclosed(at);
        }
    }

    fn backtick(&mut self) {
        self.flag(Kind::ShellForm);
        self.cursor.bump();
        while let Some(c) = self.cursor.bump() {
            match c {
                '\\' => {
                    self.cursor.bump_raw();
                }
                '`' => break,
                _ => {}
            }
        }
    }

    fn single_quoted(&mut self) {
        let at = self.position();
        self.cursor.bump();
        while let Some(c) = self.cursor.bump_raw() {
            if c == '\'' {
                return;
            }
        }
        self.unclosed(at);
    }

    fn arithmetic(&mut self, close: char, at: Position) {
        self.grouped += 1;
        let closed = self.arithmetic_body(close);
        self.grouped -= 1;
        if !closed {
            self.unclosed(at);
        }
    }

    fn arithmetic_body(&mut self, close: char) -> bool {
        let open = if close == ']' { '[' } else { '(' };
        let mut depth = 0usize;
        let mut word_start = true;
        while let Some(c) = self.cursor.peek(0) {
            if self.closing_brace(c) {
                self.flag(Kind::ShellForm);
            }
            match c {
                _ if c == close && depth == 0 => {
                    if close == ']' {
                        self.cursor.bump();
                    } else if self.cursor.peek(1) == Some(')') {
                        self.cursor.bump_n(2);
                    } else {
                        self.flag(Kind::ShellForm);
                    }
                    return true;
                }
                '#' if word_start => self.comment(),
                _ if c == open => {
                    self.cursor.bump();
                    depth += 1;
                    word_start = true;
                }
                _ if c == close => {
                    self.cursor.bump();
                    depth -= 1;
                    word_start = false;
                }
                '\\' => {
                    self.unquoted_escape();
                    word_start = false;
                }
                '\'' => {
                    self.single_quoted();
                    word_start = false;
                }
                '"' => {
                    self.double_quoted();
                    word_start = false;
                }
                '`' => {
                    self.backtick();
                    word_start = false;
                }
                '$' => {
                    self.dollar(false);
                    word_start = false;
                }
                _ => {
                    self.cursor.bump();
                    word_start = is_blank(c) || "+-*/%<>=!&|^~?:,;".contains(c);
                }
            }
        }
        false
    }

    fn braced(&mut self, quoted: bool, at: Position) {
        let strict = !quoted && self.grouped > 0;
        self.in_braces += 1;
        let mut after_blank = false;
        let mut single_refused = false;
        let mut closed = false;
        while let Some(c) = self.cursor.peek(0) {
            let single = quoted && (c == '\'' || (c == '$' && self.cursor.peek(1) == Some('\'')));
            if (single && !single_refused)
                || (strict && (matches!(c, '(' | ')') || (c == '#' && after_blank)))
            {
                self.flag(Kind::ShellForm);
            }
            single_refused |= single;
            after_blank = false;
            match c {
                '}' => {
                    self.cursor.bump();
                    closed = true;
                    break;
                }
                '\\' => {
                    self.cursor.bump();
                    after_blank = matches!(self.cursor.bump_raw(), Some(' ' | '\t'));
                }
                '\'' if !quoted => self.single_quoted(),
                '"' => self.double_quoted(),
                '`' => self.backtick(),
                '$' => self.dollar(quoted),
                '<' | '>' if !quoted && self.cursor.peek(1) == Some('(') => {
                    self.process_substitution();
                }
                _ => {
                    self.cursor.bump();
                    after_blank = is_blank(c);
                }
            }
        }
        self.in_braces -= 1;
        if !closed {
            self.unclosed(at);
        }
    }

    fn double_quoted(&mut self) {
        let at = self.position();
        self.cursor.bump();
        let outer = (self.grouped, self.in_braces);
        (self.grouped, self.in_braces) = (0, 0);
        let closed = self.expanded_text(Some('"'));
        (self.grouped, self.in_braces) = outer;
        if !closed {
            self.unclosed(at);
        }
    }

    fn expanded_text(&mut self, close: Option<char>) -> bool {
        while let Some(c) = self.cursor.peek(0) {
            match c {
                '\\' => {
                    self.cursor.bump();
                    self.cursor.bump_raw();
                }
                _ if Some(c) == close => {
                    self.cursor.bump();
                    return true;
                }
                '`' => self.backtick(),
                '$' => self.dollar(true),
                _ => {
                    self.cursor.bump();
                }
            }
        }
        false
    }

    fn heredoc_operator(&mut self, at: Position) {
        let strip_tabs = self.cursor.peek(0) == Some('-');
        if strip_tabs {
            self.cursor.bump();
        }
        self.cursor.bump_while(|c| c == ' ' || c == '\t');
        let mut delimiter = String::new();
        let mut quoted = false;
        let mut word = false;
        while let Some(c) = self.cursor.peek(0) {
            let substitution = matches!(c, '<' | '>') && self.cursor.peek(1) == Some('(');
            if substitution || matches!(c, '$' | '`' | '(') {
                self.flag(Kind::ShellForm);
            }
            if ends_word(Some(c)) {
                break;
            }
            word = true;
            self.cursor.bump();
            match c {
                '\'' => {
                    quoted = true;
                    while let Some(d) = self.cursor.bump_raw() {
                        if d == '\'' {
                            break;
                        }
                        delimiter.push(d);
                    }
                }
                '"' => {
                    quoted = true;
                    self.quoted_delimiter(&mut delimiter);
                }
                '\\' => {
                    quoted = true;
                    delimiter.extend(self.cursor.bump_raw());
                }
                _ => delimiter.push(c),
            }
        }
        if word {
            self.heredocs.push(Heredoc {
                delimiter,
                strip_tabs,
                quoted,
                at,
            });
        }
    }

    fn quoted_delimiter(&mut self, delimiter: &mut String) {
        while let Some(c) = self.cursor.peek(0) {
            if matches!(c, '$' | '`') {
                self.flag(Kind::ShellForm);
            }
            self.cursor.bump();
            match c {
                '"' => return,
                '\\' => match self.cursor.peek_raw() {
                    Some(next @ ('$' | '`' | '"' | '\\')) => {
                        self.cursor.bump_raw();
                        delimiter.push(next);
                    }
                    _ => delimiter.push('\\'),
                },
                _ => delimiter.push(c),
            }
        }
    }

    fn heredoc_bodies(&mut self) {
        for heredoc in std::mem::take(&mut self.heredocs) {
            let (start, first_line) = (self.cursor.offset(), self.cursor.line);
            let end = self.heredoc_end(&heredoc);
            if !heredoc.quoted {
                let body = self.cursor.slice(start, end);
                self.expand_body(body, first_line);
            }
        }
    }

    fn heredoc_end(&mut self, heredoc: &Heredoc) -> usize {
        loop {
            let before = self.cursor.offset();
            let Some(line) = self.cursor.take_line(!heredoc.quoted) else {
                self.unclosed(heredoc.at);
                return before;
            };
            let stripped = heredoc.strip_tabs && line.trim_start_matches('\t') == heredoc.delimiter;
            if line == heredoc.delimiter || stripped {
                return before;
            }
        }
    }

    fn expand_body(&mut self, body: &str, first_line: usize) {
        let mut inner = Shell::new(body, self.nesting);
        (inner.limit_reported, inner.refused) = (self.limit_reported, self.refused);
        inner.expanded_text(None);
        self.limit_reported = inner.limit_reported;
        self.refused |= inner.refused;
        self.findings
            .extend(inner.findings.into_iter().map(|finding| Finding {
                line: finding.line + first_line - 1,
                ..finding
            }));
    }
}

#[cfg(test)]
mod tests {
    use super::{comments, has_shell_shebang};
    use crate::comments::Kind;

    fn found(src: &str) -> Vec<(usize, usize)> {
        comments(src, true)
            .into_iter()
            .map(|f| (f.line, f.column))
            .collect()
    }

    fn kinds(src: &str) -> Vec<(usize, usize, Kind)> {
        comments(src, true)
            .into_iter()
            .map(|f| (f.line, f.column, f.kind))
            .collect()
    }

    const FORM: Kind = Kind::ShellForm;
    const COMMENT: Kind = Kind::ShellComment;

    #[test]
    fn hash_at_word_start_is_a_comment() {
        assert_eq!(
            found("# full\necho a # tail\necho b;# after operator\n"),
            [(1, 1), (2, 8), (3, 8)]
        );
    }

    #[test]
    fn shebang_is_allowed_only_on_the_first_line_when_permitted() {
        assert!(found("#!/bin/sh\necho a\n").is_empty());
        assert_eq!(found("echo a\n#!/bin/sh\n"), [(2, 1)]);
        assert_eq!(comments("#!/bin/sh\n", false).len(), 1);
    }

    #[test]
    fn shebang_lines_carry_no_comments() {
        assert_eq!(found("#!/bin/sh # note\necho a\n"), [(1, 11)]);
        assert!(found("#!/usr/bin/env bash\necho a\n").is_empty());
    }

    #[test]
    fn quotes_and_expansions_hide_hashes() {
        let src = concat!(
            "echo '# a' \"# b\" $'# c \\' d'\n",
            "echo ${#name} $# ${var:-\"# e\"}\n",
            "echo a#b \\# $((16#ff))\n",
        );
        assert!(found(src).is_empty());
    }

    #[test]
    fn dollar_quotes_are_literal_inside_double_quotes() {
        assert_eq!(found("echo \"a $'\" # c\necho 'x'\n"), [(1, 13)]);
        assert!(found("echo $'a \\' # b'\n").is_empty());
    }

    #[test]
    fn command_substitution_uses_shell_rules() {
        assert!(found("echo \"$(printf '%s' a#b)\"\n").is_empty());
        assert_eq!(found("x=$(echo a\n# inner\n)\n"), [(2, 1)]);
    }

    #[test]
    fn substitutions_do_not_consume_outer_heredocs() {
        assert_eq!(
            found("cat <<END $(echo a\n# inner\n)\n# body\nEND\n"),
            [(2, 1)]
        );
        assert_eq!(
            kinds("cat <<A <(echo x\n) # real\nbody # data\nA\n"),
            [(1, 9, FORM), (2, 3, COMMENT)]
        );
        assert_eq!(
            kinds("diff <(echo a # c\n) >(cat)\n"),
            [(1, 6, FORM), (1, 15, COMMENT), (2, 3, FORM)]
        );
    }

    #[test]
    fn heredoc_bodies_are_not_code() {
        let src = concat!(
            "cat <<EOF\n# body\nEOF\n",
            "cat <<-'END'\n\t# body\n\tEND\n",
            "cat <<\"A\" <<B\n# one\nA\n# two\nB\n",
            "echo done # real\n",
        );
        assert_eq!(found(src), [(12, 11)]);
    }

    #[test]
    fn unquoted_heredoc_bodies_run_substitutions() {
        let src = concat!(
            "cat <<EOF\n",
            "text # not a comment\n",
            "$(echo a\n",
            "# inner\n",
            ")\n",
            "`echo b`\n",
            "EOF\n",
            "cat <<'RAW'\n",
            "$(echo c # raw\n",
            ")\n",
            "RAW\n",
        );
        assert_eq!(kinds(src), [(4, 1, COMMENT), (6, 1, FORM)]);
    }

    #[test]
    fn heredoc_delimiters_follow_quote_removal() {
        assert_eq!(found("cat <<\"E\\OF\"\nbody\nE\\OF\n# real\n"), [(4, 1)]);
        assert_eq!(kinds("cat <<$'EOF'\nEOF\n"), [(1, 7, FORM)]);
    }

    #[test]
    fn line_continuations_join_tokens_like_bash() {
        assert!(found("echo a\\\n#b\n").is_empty());
        assert_eq!(found("echo a \\\n#b\n"), [(2, 1)]);
        assert_eq!(found("cat <\\\n<EOF\nbody # x\nEOF\n# real\n"), [(5, 1)]);
        assert_eq!(found("x=$\\\n(echo a # c\n)\n"), [(2, 9)]);
        assert_eq!(found("cat <<EOF\nx\nEO\\\nF\n# real\n"), [(5, 1)]);
        assert_eq!(found("cat <<'EOF'\nEO\\\nF\nEOF\n# real\n"), [(5, 1)]);
    }

    #[test]
    fn arithmetic_shifts_are_not_heredocs() {
        assert_eq!(found("(( n = 1 << 2 ))\n# real\n"), [(2, 1)]);
        assert_eq!(found("echo $(( 1 << 2 )) # tail\n"), [(1, 20)]);
        assert_eq!(
            found("for (( i = 0; i << 1; i++ )); do :; done\n# real\n"),
            [(2, 1)]
        );
        assert_eq!(found("for((i=0;i<<1;i++)); do :; done\n# real\n"), [(2, 1)]);
        assert!(found("(( x = 2#101 ))\n").is_empty());
    }

    #[test]
    fn arithmetic_respects_quotes_and_substitutions() {
        assert_eq!(found("(( x = ' )) ' ))\n# real\n"), [(2, 1)]);
        assert_eq!(found("echo $(( \"1\" + 2 )) # c\n"), [(1, 21)]);
        assert_eq!(found("(( $(echo 1\n# inner\n) ))\n"), [(2, 1)]);
        assert_eq!(found("x=$(( $(echo 1\n# inner\n) + (2) ))\n"), [(2, 1)]);
    }

    #[test]
    fn arithmetic_commands_end_a_word() {
        assert_eq!(found("((1))# hidden\n"), [(1, 6)]);
        assert!(found("echo $((1))#x\n").is_empty());
    }

    #[test]
    fn conditional_groups_are_not_arithmetic_commands() {
        for src in [
            "[[ (( ! ( '' == a )#h\n)) ]] && echo ok",
            "[[ (( ! ( '' == a )\\\n#xh\n)) ]]",
            "[[ (( -e <(case a in a)#h\necho ok;; esac) )) ]]",
            "[\\\n[ (( ! ( '' == a )#h\n)) ]]",
            "[[ (( a == a ) )#h\n]]",
            "[[((a == a))]]",
            "x=$([[ (( a == a )) ]])",
            "[[ (( ! ( a == a )# <<EOF\n) )) ]] && echo ok # h\nEOF",
        ] {
            assert!(kinds(src).iter().any(|f| f.2 == FORM), "{src:?}");
        }
        assert_eq!(
            kinds("[[ (( a == a ))#h\n]]"),
            [(1, 4, FORM), (1, 16, COMMENT)]
        );
        assert_eq!(kinds("[[ ( a == a )#h\n]]"), [(1, 14, COMMENT)]);
        assert_eq!(kinds("[[ ( ( a == a ) )#h\n]]"), [(1, 18, COMMENT)]);
    }

    #[test]
    fn arithmetic_is_allowed_in_its_own_context() {
        for src in [
            "[[ $(( 1 )) -eq 1 ]]",
            "if (( 1 )); then :; fi",
            "(( x = 1 ))",
            "for (( i=0; i<1; i++ )); do :; done",
            "x=$(( 1 ))",
            "[[ $( (( 1 )) ) ]] && (( 1 ))",
            "[[ $( [[ a ]] ) && a ]] && (( 1 ))",
        ] {
            assert!(found(src).is_empty(), "{src:?}");
        }
    }

    #[test]
    fn ambiguous_double_parens_are_refused() {
        assert_eq!(kinds("((x) # c\n)\n"), [(1, 4, FORM), (1, 6, COMMENT)]);
        assert_eq!(kinds("y=$((echo a) )\n"), [(1, 12, FORM)]);
        assert!(found("(( (1) ))\nx=$(( (1)+(2) ))\n").is_empty());
    }

    #[test]
    fn parameter_expansions_end_at_the_first_brace() {
        assert_eq!(found("echo ${x:-{}\n# hidden\n"), [(2, 1)]);
        assert_eq!(found("echo ${x:-${y}}\n# real\n"), [(2, 1)]);
        assert_eq!(found("echo ${x:-'}'}\n# real\necho 'y'\n"), [(2, 1)]);
    }

    #[test]
    fn backticks_and_brace_commands_are_refused() {
        assert_eq!(kinds("echo `date`\n"), [(1, 6, FORM)]);
        assert_eq!(kinds("echo \"`date`\"\n"), [(1, 7, FORM)]);
        assert_eq!(kinds("echo ${x:-`date`}\n"), [(1, 11, FORM)]);
        assert_eq!(kinds("x=${ echo a; }\n"), [(1, 4, FORM)]);
        assert_eq!(kinds("x=${| echo a; }\n"), [(1, 4, FORM)]);
    }

    #[test]
    fn brackets_in_words_hold_no_blanks_or_operators() {
        assert_eq!(kinds("a[1<<2]=x\n"), [(1, 4, FORM)]);
        assert_eq!(kinds("a=([1 << 2]=x)\n"), [(1, 6, FORM)]);
        assert_eq!(kinds("a=([[1]=x)\n"), [(1, 10, FORM)]);
        assert!(found("[ -f x ] && [[ -n y ]] && ls [ab]* x[0-9] && a[i]=1\n").is_empty());
        assert!(found("declare -A m=([k]=v)\n").is_empty());
    }

    #[test]
    fn case_is_refused_inside_substitutions() {
        assert_eq!(kinds("x=$(case a in a) :;; esac)\n"), [(1, 5, FORM)]);
        assert_eq!(kinds("x=$(ca\\\nse a in a) :;; esac)\n"), [(1, 5, FORM)]);
        assert_eq!(kinds("x=$( (case a in (a) :;; esac) )\n"), [(1, 7, FORM)]);
        assert!(found("case a in a) :;; esac\n").is_empty());
    }

    #[test]
    fn forms_that_bash_3_reads_differently_are_refused() {
        assert_eq!(kinds("x=$(cat <<EOF\nbody\nEOF\n)\n"), [(1, 9, FORM)]);
        assert_eq!(kinds("x=$(echo a\\ #)\n)\n"), [(1, 13, FORM)]);
        assert_eq!(kinds("x=$(echo ${y:-)})\n"), [(1, 15, FORM)]);
        assert_eq!(kinds("x=$(echo ${y:- #})\n"), [(1, 16, FORM)]);
        assert_eq!(kinds("(( ${y:-)} + 1 ))\n"), [(1, 9, FORM)]);
        assert_eq!(kinds("( echo ${x:-$(echo })\n# hidden\n"), [(1, 20, FORM)]);
        assert_eq!(kinds("echo $[1 << 2]\n"), [(1, 7, FORM)]);
        assert_eq!(kinds("echo \"${x:-$'a'}\"\n"), [(1, 12, FORM)]);
        assert!(found("echo ${y:-)} \"$(echo \"${y:-)}\")\"\n").is_empty());
        assert_eq!(
            kinds("echo \"${x:-$(echo })}\" ${x:-$(echo a)}\n"),
            [(1, 19, FORM)]
        );
        assert_eq!(
            kinds("echo \"${x:-$(echo })\"\necho ok # hidden\necho \"}\"\n"),
            [(1, 19, FORM)]
        );
        assert!(found("echo \"${x:-$(echo \"}\")}\" ${x:-$(echo a)}\n").is_empty());
    }

    #[test]
    fn escaped_blanks_before_hash_in_grouped_code_are_refused() {
        for prefix in [
            "x=$(false && echo $(( 1",
            "x=$(false && (( 1",
            "cat <(false && echo $(( 1",
            "cat >(false && echo $(( 1",
        ] {
            for blank in [' ', '\t'] {
                let src =
                    format!("{prefix}\\{blank}# )) '\n)))\necho ok # HIDDEN\ncat <<E\n' )\nE\n");
                let hash = (1, prefix.len() + 3, FORM);
                if prefix.starts_with("cat ") {
                    assert_eq!(kinds(&src), [(1, 5, FORM), hash]);
                } else {
                    assert_eq!(kinds(&src), [hash]);
                }
            }
        }
        assert_eq!(kinds("x=$(echo ${y:-1\\ #})"), [(1, 18, FORM)]);
        assert_eq!(kinds("x=$(echo ${y:-1\\\t#})"), [(1, 18, FORM)]);
    }

    #[test]
    fn escaped_blanks_without_grouped_hash_are_allowed() {
        assert!(found("echo $(( 1\\ ))").is_empty());
        assert!(found("echo a\\ #").is_empty());
        assert!(found(r#"x=$(echo $(( '1\ #' + "1\ #" )))"#).is_empty());
        assert!(found(r#"x=$(echo "${y:-1\ #}")"#).is_empty());
    }

    #[test]
    fn heredoc_delimiters_end_only_at_shell_blanks() {
        assert_eq!(found("cat <<''\n'\n\necho ok # hidden )\n"), [(4, 9)]);
        assert_eq!(found("cat <<EOF\r\n# body\r\nEOF\r\n# real\n"), [(4, 1)]);
        assert_eq!(found("cat <<E\u{a0}F\nE\u{a0}F\n# real\n"), [(3, 1)]);
        assert!(found("echo a\r# not a comment\n").is_empty());
    }

    #[test]
    fn process_substitutions_are_rejected_at_the_operator() {
        for source in [
            "cat <(echo yes {0<,0<}&-#h; echo HIDDEN\necho end)",
            "cat <({ echo a,b; })",
            "tee >(cat)",
            r##"cat <(echo {#,a})"##,
            r##"cat <(echo {# ; echo HIDDEN,a})"##,
            r##"cat <(echo {a,# ; echo HIDDEN})"##,
            r##"cat <(echo {a,{# ; echo HIDDEN,b}})"##,
            r##"cat >(echo {# ; echo HIDDEN,a})"##,
            r##"cat <(echo {,}#x ; echo HIDDEN)"##,
            r##"cat <(echo {a ,b}#x ; echo HIDDEN)"##,
            r##"cat <(echo ${#HOME} {a,b})"##,
            r##"cat <(echo ${HOME}#x)"##,
            r##"cat <(echo {a,b}\#x ; echo SHOWN)"##,
            r##"cat <(echo "{#,a}" ; echo SHOWN)"##,
            "cat <(echo {a..c}#x)",
            "cat <(echo {a,b}#x ; echo SHOWN)",
            "cat <(echo {1..3}#x)",
        ] {
            assert_eq!(kinds(source), [(1, 5, FORM)], "{source}");
        }
        assert_eq!(
            kinds("echo $(cat <(echo {# ; echo HIDDEN,a}))"),
            [(1, 12, FORM)]
        );
        assert_eq!(
            kinds("diff <(echo a) <(echo a)"),
            [(1, 6, FORM), (1, 16, FORM)]
        );
        assert_eq!(
            kinds("while read -r l; do :; done < <(echo a)"),
            [(1, 31, FORM)]
        );
    }

    #[test]
    fn literal_hashes_and_comparisons_are_allowed() {
        assert!(found(r#"echo "<(x)""#).is_empty());
        assert!(found("echo $(( 1 < (2) ))").is_empty());
        assert!(found(r##"echo $(echo {# ; echo HIDDEN,a})"##).is_empty());
        assert!(found(r##"echo "$(echo {# ; echo HIDDEN,a})""##).is_empty());
        assert!(found(r##"x=$(echo {# ; echo HIDDEN,a}); echo "[$x]""##).is_empty());
        assert!(found(r"echo $(echo {#,a})").is_empty());
    }

    #[test]
    fn process_substitutions_inside_parameter_words_are_code() {
        assert_eq!(
            kinds("cat ${u:-<(echo ok # hidden\n)}\n"),
            [(1, 10, FORM), (1, 20, COMMENT)]
        );
        assert!(found("echo \"${u:-<(x # y)}\"\n").is_empty());
    }

    #[test]
    fn pattern_groups_and_reserved_bytes_are_refused() {
        assert_eq!(kinds("ls @(a<<b)\n# x\nb\n"), [(1, 5, FORM)]);
        assert_eq!(kinds("!(true)\n"), [(1, 2, FORM)]);
        assert!(found("! (true) && echo ok\n(( 2*(3) ))\n").is_empty());
        assert_eq!(kinds("echo a \0# hidden\n"), [(1, 8, FORM)]);
        assert_eq!(
            kinds("x=$(echo $\u{1}'\\'' )\necho ok # hidden\n' )\n"),
            [(1, 11, FORM)]
        );
        assert_eq!(kinds("echo a\u{7f}b\n"), [(1, 7, FORM)]);
    }

    #[test]
    fn tab_stripped_heredocs_compare_the_whole_line_first() {
        assert_eq!(found("cat <<-'\tX'\n\tX\necho ok # hidden )\n"), [(3, 9)]);
        assert_eq!(found("cat <<-EOF\n\t\tEOF\n# real\n"), [(3, 1)]);
        assert_eq!(kinds("cat <<-'\tX'\n\t\tX\n"), [(1, 5, FORM)]);
    }

    #[test]
    fn regex_words_hold_no_groups_alternation_or_redirections() {
        assert_eq!(
            kinds("[[ a =~ (<<E) ]] || true\necho ok # hidden\nE\n"),
            [(1, 9, FORM)]
        );
        assert_eq!(kinds("[[ a =~ x|(<<E) ]]\nE\n"), [(1, 10, FORM)]);
        assert_eq!(kinds("[[ a =~ <(x) ]]\n"), [(1, 9, FORM)]);
        assert_eq!(kinds("echo =~ ok|cat\n"), [(1, 11, FORM)]);
        let plain = "re='^(a|b)$'\n[[ $x =~ $re ]] && [[ $x =~ ^[0-9]+$ ]] && [[ $x =~ \"(\" ]]\n";
        assert!(found(plain).is_empty());
    }

    #[test]
    fn heredoc_words_hold_no_substitutions_or_groups() {
        assert_eq!(
            kinds("cat << <(x)\nbody\n<(x)\n"),
            [(1, 8, FORM), (3, 1, FORM)]
        );
        assert_eq!(kinds("cat <<@(x)\nbody\n@\n"), [(1, 8, FORM)]);
        assert_eq!(kinds("cat <<x<(y)\nx\n"), [(1, 8, FORM)]);
        assert_eq!(kinds("cat <<\"$x\"\n$x\n"), [(1, 8, FORM)]);
        assert!(found("cat <<\"\\$x\" <<'$y'\n$x\n$y\n").is_empty());
    }

    #[test]
    fn unclosed_constructs_are_refused_where_they_open() {
        assert_eq!(kinds("echo ok\necho 'a\n"), [(2, 6, FORM)]);
        assert_eq!(kinds("echo \"a\n"), [(1, 6, FORM)]);
        assert_eq!(kinds("echo $'a\n"), [(1, 6, FORM)]);
        assert_eq!(kinds("x=$(echo a\n"), [(1, 3, FORM)]);
        assert_eq!(kinds("x=${a\n"), [(1, 3, FORM)]);
        assert_eq!(kinds("(( 1 +\n"), [(1, 1, FORM)]);
        assert_eq!(kinds("cat <(echo\n"), [(1, 5, FORM)]);
        assert_eq!(kinds("cat <<EOF\nbody\n"), [(1, 5, FORM)]);
        assert_eq!(kinds("cat <<EOF"), [(1, 5, FORM)]);
        assert_eq!(kinds("echo \"$(echo 'a\n"), [(1, 14, FORM)]);
        assert_eq!(kinds("a[1<<2]=x\n"), [(1, 4, FORM)]);
    }

    #[test]
    fn single_quotes_inside_double_quoted_braces_are_refused() {
        assert_eq!(
            kinds("echo \"${u:-'}\"\necho ok # real\n"),
            [(1, 12, FORM), (2, 9, COMMENT)]
        );
        assert!(found("echo \"${u:-\"'\"}\" ${u:-'}'}\n").is_empty());
    }

    #[test]
    fn closing_dashes_are_words_of_their_own() {
        assert_eq!(found("echo ok <&-# hi )\n"), [(1, 12)]);
        assert_eq!(found("echo ok 3>&-# hi )\n"), [(1, 13)]);
        assert_eq!(found("exec 4>& \t-# hi )\n"), [(1, 12)]);
        assert_eq!(found("echo ok >&\\\n-# hi )\n"), [(2, 2)]);
        assert_eq!(
            kinds("echo a |&>&-# hi )\n"),
            [(1, 8, FORM), (1, 13, COMMENT)]
        );
        assert_eq!(kinds("x=$(echo ok <&-# c )\n)\n"), [(1, 16, COMMENT)]);
        assert!(found("echo a&-#b\necho ok 2>&3-#x &>-#y >|-#y <>-#y >>-#y >&--#y\n").is_empty());
    }

    #[test]
    fn operators_missing_from_bash_3_are_refused() {
        assert_eq!(kinds("echo a &>>(cat)\n"), [(1, 8, FORM)]);
        assert_eq!(
            kinds("E() { :; }\necho a &>>(cat <<E\n)\n# hidden\nE\n"),
            [(2, 8, FORM)]
        );
        assert_eq!(kinds("echo a ;&>/dev/null\n"), [(1, 8, FORM)]);
        assert_eq!(kinds("x |&>>(cat)\n"), [(1, 3, FORM)]);
        assert_eq!(kinds("case a in a) : ;;& b) ;; esac\n"), [(1, 16, FORM)]);
        assert!(
            found("echo a 2>&1 | cat >>/dev/null && : &>/dev/null || :\ncase a in a) :;; esac\n")
                .is_empty()
        );
    }

    #[test]
    fn doubled_dollars_are_one_parameter() {
        assert_eq!(
            kinds("echo $$'a\\' # hidden ' )\n"),
            [(1, 8, FORM), (1, 13, COMMENT)]
        );
        assert_eq!(kinds("x=$(echo $$'a')\n"), [(1, 12, FORM)]);
        assert_eq!(
            kinds("echo \"$$(date)\" \"$${x}\"\n"),
            [(1, 9, FORM), (1, 20, FORM)]
        );
        assert!(found("echo $$ \"$$\" $$$'x' ${$} $(( $$ + 1 ))\n").is_empty());
    }

    #[test]
    fn here_strings_are_not_heredocs() {
        assert_eq!(found("cat <<< word\n# real\n"), [(2, 1)]);
    }

    #[test]
    fn deep_nesting_is_bounded_and_reported() {
        let only =
            |src: &str| -> Vec<Kind> { comments(src, false).into_iter().map(|f| f.kind).collect() };
        let deep = only(&("$(".repeat(100_000) + "\n# tail\n"));
        assert!(deep.contains(&Kind::NestingLimit) && deep.len() <= 2);
        let quoted = "echo \"".to_string() + &"$(echo \"".repeat(65) + "x # hidden";
        assert!(only(&quoted).contains(&Kind::NestingLimit));
        assert_eq!(only(&"${".repeat(100_000)), [Kind::NestingLimit]);
        let process = only(&"<(".repeat(100_000));
        assert_eq!(
            process
                .iter()
                .filter(|&&kind| kind == Kind::NestingLimit)
                .count(),
            1
        );
        assert_eq!(process.len(), 100_001);
        assert_eq!(only(&"$((".repeat(100_000)), [Kind::NestingLimit]);
        assert!(only(&"$x ".repeat(100)).is_empty());
    }

    #[test]
    fn shebangs_name_the_shell() {
        assert!(has_shell_shebang("#!/bin/sh\n"));
        assert!(has_shell_shebang("#!/usr/bin/env bash\n"));
        assert!(has_shell_shebang("#!/usr/bin/env -S zsh -e\n"));
        assert!(!has_shell_shebang("#!/usr/bin/env python3\n"));
        assert!(has_shell_shebang("#!/usr/bin/env -S X=y /bin/bash"));
        assert!(!has_shell_shebang("echo\n"));
    }
}
