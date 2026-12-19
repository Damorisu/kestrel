pub struct Cursor<'a> {
    src: &'a str,
    offset: usize,
    pub line: usize,
    pub column: usize,
    pub joins_lines: bool,
}

impl<'a> Cursor<'a> {
    pub fn new(src: &'a str) -> Self {
        Cursor {
            src,
            offset: 0,
            line: 1,
            column: 1,
            joins_lines: false,
        }
    }

    pub fn rest(&self) -> &'a str {
        self.src.get(self.offset..).unwrap_or("")
    }

    fn visible(&self) -> impl Iterator<Item = char> + 'a {
        let joins = self.joins_lines;
        let mut chars = self.rest().chars();
        std::iter::from_fn(move || {
            loop {
                let c = chars.next()?;
                if joins && c == '\\' && chars.clone().next() == Some('\n') {
                    chars.next();
                    continue;
                }
                return Some(c);
            }
        })
    }

    pub fn peek(&self, ahead: usize) -> Option<char> {
        self.visible().nth(ahead)
    }

    pub fn peek_raw(&self) -> Option<char> {
        self.rest().chars().next()
    }

    pub fn skip_joins(&mut self) {
        while self.joins_lines && self.rest().starts_with("\\\n") {
            self.bump_raw();
            self.bump_raw();
        }
    }

    pub fn bump(&mut self) -> Option<char> {
        self.skip_joins();
        self.bump_raw()
    }

    pub fn bump_raw(&mut self) -> Option<char> {
        let c = self.peek_raw()?;
        self.offset += c.len_utf8();
        if c == '\n' {
            self.line += 1;
            self.column = 1;
        } else {
            self.column += 1;
        }
        Some(c)
    }

    pub fn bump_escaped(&mut self, close: char) -> bool {
        while let Some(c) = self.bump_raw() {
            if c == '\\' {
                self.bump_raw();
            } else if c == close {
                return true;
            }
        }
        false
    }

    pub fn bump_n(&mut self, count: usize) {
        for _ in 0..count {
            self.bump();
        }
    }

    pub fn bump_while(&mut self, keep: impl Fn(char) -> bool) {
        while self.peek(0).is_some_and(&keep) {
            self.bump();
        }
    }

    pub fn starts_with(&self, text: &str) -> bool {
        let mut visible = self.visible();
        text.chars().all(|c| visible.next() == Some(c))
    }

    pub fn offset(&self) -> usize {
        self.offset
    }

    pub fn slice(&self, start: usize, end: usize) -> &'a str {
        self.src.get(start..end).unwrap_or("")
    }

    pub fn take_line(&mut self, joined: bool) -> Option<String> {
        self.peek_raw()?;
        let mut line = String::new();
        while let Some(c) = self.bump_raw() {
            match c {
                '\n' => break,
                '\\' if joined => match self.bump_raw() {
                    Some('\n') => {}
                    Some(next) => {
                        line.push('\\');
                        line.push(next);
                    }
                    None => line.push('\\'),
                },
                _ => line.push(c),
            }
        }
        Some(line)
    }
}
