use kestrel_proto::MAX_COMMAND;

pub(crate) const HIDDEN: &str = "•••";
const NAMES: [&str; 11] = [
    "TOKEN",
    "SECRET",
    "PASSW",
    "PASSPHRASE",
    "APIKEY",
    "API_KEY",
    "ACCESS_KEY",
    "PRIVATE_KEY",
    "CREDENTIAL",
    "AUTHORIZATION",
    "COOKIE",
];
const PREFIXES: [&str; 18] = [
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "github_pat_",
    "glpat-",
    "npm_",
    "hf_",
    "sk-",
    "AKIA",
    "ASIA",
    "AIza",
    "xoxa-",
    "xoxb-",
    "xoxp-",
    "xoxs-",
    "eyJ",
];
const SCHEMES: [&str; 3] = ["bearer", "basic", "token"];
const QUOTES: [char; 2] = ['"', '\''];
const SHORTEST: usize = 12;
const LONG: usize = 40;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Next {
    Plain,
    Secret,
    User,
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-')
}

fn names_a_secret(name: &str) -> bool {
    let name = name.to_uppercase().replace('-', "_");
    NAMES.iter().any(|one| name.contains(one)) || name.ends_with("_KEY")
}

fn is_scheme(word: &str) -> bool {
    SCHEMES.contains(&word.to_lowercase().as_str())
}

fn pieces(command: &str) -> Vec<(bool, String)> {
    let mut pieces: Vec<(bool, String)> = Vec::new();
    let (mut quote, mut escaped) = (None, false);
    for c in command.chars() {
        let ends = c.is_whitespace() || matches!(c, ';' | '|' | '&' | '(' | ')' | '<' | '>');
        let gap = ends && quote.is_none() && !escaped;
        match quote {
            _ if escaped => {}
            Some(open) if open == c => quote = None,
            None if QUOTES.contains(&c) => quote = Some(c),
            _ => {}
        }
        escaped = c == '\\' && !escaped && quote != Some('\'');
        match pieces.last_mut() {
            Some((same, piece)) if *same == gap => piece.push(c),
            _ => pieces.push((gap, c.to_string())),
        }
    }
    pieces
}

fn value(word: &str) -> Option<(&str, &str)> {
    word.match_indices(['=', ':']).find_map(|(at, sign)| {
        let (name, _) = word.split_at(at);
        let (named, value) = word.split_at(at + sign.len());
        let name = name.trim_end_matches([' ', '"', '\'']);
        let name = name.rsplit(|c| !is_word(c)).next()?;
        let secret = names_a_secret(name) && !value.starts_with("//");
        secret.then_some((named, value))
    })
}

fn is_secret(run: &str) -> bool {
    let known = PREFIXES.iter().any(|prefix| run.starts_with(prefix));
    let has = |kind: fn(&u8) -> bool| run.bytes().any(|byte| kind(&byte));
    let mixed =
        has(u8::is_ascii_uppercase) && has(u8::is_ascii_lowercase) && has(u8::is_ascii_digit);
    known && run.len() >= SHORTEST || mixed && run.len() >= LONG
}

fn conceal(word: &str) -> String {
    let parted = word.split_once("://").and_then(|(scheme, rest)| {
        let end = rest.find(['/', '?', '#', '"', '\'']);
        let (host, path) = rest.split_at(end.unwrap_or(rest.len()));
        let (_, host) = host.rsplit_once('@')?;
        Some(format!("{scheme}://{HIDDEN}@{host}{path}"))
    });
    let word = parted.as_deref().unwrap_or(word);
    let mut out = String::new();
    let mut run = String::new();
    for c in word.chars().map(Some).chain([None]) {
        if let Some(c) = c.filter(|c| is_word(*c)) {
            run.push(c);
            continue;
        }
        out.push_str(if is_secret(&run) { HIDDEN } else { &run });
        run.clear();
        out.extend(c);
    }
    out
}

fn word(piece: &str, next: Next) -> (String, Next) {
    let bare = piece.trim_matches(QUOTES);
    let as_it_is = |next| (piece.to_owned(), next);
    if next == Next::Secret {
        return if is_scheme(bare) {
            as_it_is(Next::Secret)
        } else {
            (HIDDEN.to_owned(), Next::Plain)
        };
    }
    if next == Next::User
        && let Some((user, _)) = piece.split_once(':')
    {
        return (format!("{user}:{HIDDEN}"), Next::Plain);
    }
    match value(piece) {
        Some((_, value)) if value.trim_matches(QUOTES).trim().is_empty() => {
            return as_it_is(Next::Secret);
        }
        Some((name, value)) => {
            let end = value.chars().last().filter(|c| QUOTES.contains(c));
            let end = end.map(String::from).unwrap_or_default();
            return (format!("{}{HIDDEN}{end}", conceal(name)), Next::Plain);
        }
        None => {}
    }
    match bare {
        "-u" | "--user" => as_it_is(Next::User),
        _ if bare.starts_with('-') && names_a_secret(bare) => as_it_is(Next::Secret),
        _ if bare.eq_ignore_ascii_case("bearer") => as_it_is(Next::Secret),
        _ => (conceal(piece), Next::Plain),
    }
}

pub(crate) fn mask(command: &str) -> String {
    let mut out = String::new();
    let mut next = Next::Plain;
    for (gap, piece) in pieces(command) {
        if gap {
            out.push_str(&piece);
            continue;
        }
        let (shown, then) = word(&piece, next);
        out.push_str(&shown);
        next = then;
    }
    out.truncate(out.floor_char_boundary(MAX_COMMAND));
    out.truncate(out.trim_end().len());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_hidden_wherever_a_command_puts_them() {
        let long = "aB3".repeat(14);
        for (command, shown) in [
            ("GITHUB_TOKEN=abc cargo test", "GITHUB_TOKEN=••• cargo test"),
            ("export API_KEY='a b' ; ls", "export API_KEY=•••' ; ls"),
            ("tool --password hunter2 -v", "tool --password ••• -v"),
            ("tool --password=hunter2 -v", "tool --password=••• -v"),
            (
                "curl -H \"Authorization: Bearer abc.def\" x",
                "curl -H \"Authorization:•••\" x",
            ),
            (
                "curl -H Authorization: token abc",
                "curl -H Authorization: token •••",
            ),
            (
                "curl -d '{\"password\":\"abc\"}' x",
                "curl -d '{\"password\":•••' x",
            ),
            ("curl -u me:abc https://a.b", "curl -u me:••• https://a.b"),
            (
                "git clone https://me:abc@example.com/a",
                "git clone https://•••@example.com/a",
            ),
            (
                "curl https://me:abc@example.com/?token=xyz",
                "curl https://•••@example.com/?token=•••",
            ),
            ("echo ghp_0123456789abcdef", "echo •••"),
            ("run sk-ant-0123456789", "run •••"),
            (&format!("echo {long}"), "echo •••"),
            (&format!("echo x:{long}|cat"), "echo x:•••|cat"),
        ] {
            assert_eq!(mask(command), shown);
        }
    }

    #[test]
    fn ordinary_commands_are_shown_as_they_are() {
        for command in [
            "cargo test --release -p kestrel -- --nocapture",
            "git show 0123456789abcdef0123456789abcdef01234567",
            "PATH=/usr/bin:/bin make -j8 && ./a.out > out.txt",
            "npm run build:prod",
            "ssh -p 22 me@example.com",
            "open https://example.com/a?b=c#d",
            "echo '가 나' \"$HOME\"",
            "docker run -p 8080:80 -u 1000 image:latest",
        ] {
            assert_eq!(mask(command), command);
        }
    }

    #[test]
    fn a_masked_command_never_outgrows_its_limit() {
        let many = "TOKEN=a ".repeat(MAX_COMMAND / 8);
        let shown = mask(&many);
        assert!(shown.len() <= MAX_COMMAND && !shown.contains("=a"));
        assert_eq!(kestrel_proto::clean_command(&shown), Some(shown.as_str()));
    }
}
