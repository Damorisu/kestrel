use crate::files;
use crate::out;
use crate::report::{self, Outcome};
use std::fmt::Arguments;
use std::path::Path;

const SHOWN_BYTES: usize = 4;
const PRIVATE_KEY_BEGIN: &[u8] = b"-----BEGIN ";
const PRIVATE_KEY_NAMES: &[&[u8]] = &[b"PRIVATE KEY", b"PRIVATE KEY BLOCK"];
const ARMOR: &[u8] = b"-----";
const JWT_START: &[u8] = b"eyJ";
const JWT_PARTS: usize = 3;
const JWT_PART_MIN: usize = 10;
const HOME_ROOTS: &[&[u8]] = &[b"users/", b"home/"];
const SHARED_HOMES: &[&[u8]] = &[b"shared", b"runner", b"user", b"me", b"example"];
const MACHINE_ROOT: &[u8] = b"var/folders/";
const MACHINE_DIR_LEN: usize = 2;
const ALLOWED_LOCALS: &[&[u8]] = &[b"noreply", b"no-reply"];
const GITHUB_SSH: (&[u8], &[u8]) = (b"git", b"github.com");
const ALLOWED_DOMAINS: &[&[u8]] = &[
    b"example.com",
    b"example.org",
    b"example.net",
    b"users.noreply.github.com",
];
const ALLOWED_SUFFIXES: &[&[u8]] = &[
    b".example.com",
    b".example.org",
    b".example.net",
    b".example",
    b".invalid",
    b".test",
    b".localhost",
];

struct Prefixed {
    kind: &'static str,
    prefix: &'static [u8],
    body: fn(u8) -> bool,
    min: usize,
}

const PREFIXED: &[Prefixed] = &[
    token("github-token", b"ghp_", alphanumeric, 36),
    token("github-token", b"gho_", alphanumeric, 36),
    token("github-token", b"ghu_", alphanumeric, 36),
    token("github-token", b"ghs_", alphanumeric, 36),
    token("github-token", b"ghr_", alphanumeric, 36),
    token("github-token", b"github_pat_", word, 22),
    token("aws-key", b"AKIA", upper_or_digit, 16),
    token("aws-key", b"ASIA", upper_or_digit, 16),
    token("api-key", b"sk-ant-", url_safe, 20),
    token("api-key", b"sk-proj-", url_safe, 20),
    token("api-key", b"sk-", alphanumeric, 32),
    token("api-key", b"AIza", url_safe, 35),
    token("api-key", b"xoxb-", slack, 10),
    token("api-key", b"xoxp-", slack, 10),
    token("api-key", b"xoxa-", slack, 10),
    token("api-key", b"xoxr-", slack, 10),
    token("api-key", b"xoxs-", slack, 10),
];

const fn token(
    kind: &'static str,
    prefix: &'static [u8],
    body: fn(u8) -> bool,
    min: usize,
) -> Prefixed {
    Prefixed {
        kind,
        prefix,
        body,
        min,
    }
}

#[derive(Clone, Copy)]
struct Found {
    offset: usize,
    end: usize,
    kind: &'static str,
}

pub fn run(root: &Path) -> bool {
    report::print("scan-secrets", check(root, |line| out::line(line)))
}

fn check(root: &Path, mut emit: impl FnMut(Arguments)) -> Result<Outcome, String> {
    let root = root
        .canonicalize()
        .map_err(|error| format!("cannot resolve root: {error}"))?;
    let entries = files::list(&root).map_err(|error| format!("cannot list files: {error}"))?;
    let mut outcome = Outcome::default();
    for entry in entries.iter().filter(|entry| !entry.link) {
        let shown = out::path(&entry.path);
        let bytes = files::bytes(&root, &entry.path)
            .map_err(|error| format!("cannot read {shown}: {error}"))?;
        outcome.checked += 1;
        let mut position = Position::default();
        for found in scan(&bytes) {
            outcome.violations += 1;
            let (line, column) = position.advance(&bytes, found.offset);
            emit(format_args!(
                "{shown}:{line}:{column}: {}: {}",
                found.kind,
                masked(&bytes, &found)
            ));
        }
    }
    Ok(outcome)
}

#[derive(Default)]
struct Position {
    scanned: usize,
    line: usize,
    column: usize,
}

impl Position {
    fn advance(&mut self, bytes: &[u8], offset: usize) -> (usize, usize) {
        for byte in bytes.get(self.scanned..offset).unwrap_or_default() {
            if *byte == b'\n' {
                self.line += 1;
                self.column = 0;
            } else if !continues_character(*byte) {
                self.column += 1;
            }
        }
        self.scanned = self.scanned.max(offset);
        (self.line + 1, self.column + 1)
    }
}

fn continues_character(byte: u8) -> bool {
    byte & 0xC0 == 0x80
}

fn masked(bytes: &[u8], found: &Found) -> String {
    let end = found.end.min(found.offset + SHOWN_BYTES);
    let head = bytes.get(found.offset..end).unwrap_or_default();
    format!("{}…", String::from_utf8_lossy(head))
}

fn scan(bytes: &[u8]) -> Vec<Found> {
    let mut found = Vec::new();
    for rule in PREFIXED {
        prefixed(bytes, rule, &mut found);
    }
    private_keys(bytes, &mut found);
    jwts(bytes, &mut found);
    emails(bytes, &mut found);
    paths(bytes, &mut found);
    if !found.is_sorted_by_key(|item| item.offset) {
        let mut order = vec![usize::MAX; bytes.len()];
        for (index, item) in found.iter().enumerate() {
            if let Some(slot) = order.get_mut(item.offset) {
                *slot = (*slot).min(index);
            }
        }
        found = order
            .into_iter()
            .filter_map(|index| found.get(index).copied())
            .collect();
    }
    let mut kept: Vec<Found> = Vec::with_capacity(found.len());
    for candidate in found {
        if kept.last().is_none_or(|last| candidate.offset >= last.end) {
            kept.push(candidate);
        }
    }
    kept
}

fn alphanumeric(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
}

fn word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn upper_or_digit(byte: u8) -> bool {
    byte.is_ascii_uppercase() || byte.is_ascii_digit()
}

fn url_safe(byte: u8) -> bool {
    word(byte) || byte == b'-'
}

fn slack(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'-'
}

fn armor_label(byte: u8) -> bool {
    upper_or_digit(byte) || byte == b' '
}

fn email_local(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'%' | b'+' | b'-')
}

fn email_domain(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-')
}

fn path_name(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-')
}

fn occurrences<'a>(bytes: &'a [u8], needle: &'a [u8]) -> impl Iterator<Item = usize> + 'a {
    bytes
        .windows(needle.len().max(1))
        .enumerate()
        .filter(move |(_, window)| *window == needle)
        .map(|(at, _)| at)
}

fn run_of(bytes: &[u8], from: usize, allowed: fn(u8) -> bool) -> usize {
    bytes
        .get(from..)
        .unwrap_or_default()
        .iter()
        .take_while(|byte| allowed(**byte))
        .count()
}

fn starts_token(bytes: &[u8], at: usize) -> bool {
    at.checked_sub(1)
        .and_then(|before| bytes.get(before))
        .is_none_or(|byte| !url_safe(*byte))
}

fn starts_with_ignore_case(bytes: &[u8], prefix: &[u8]) -> bool {
    bytes
        .get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

fn prefixed(bytes: &[u8], rule: &Prefixed, found: &mut Vec<Found>) {
    for at in occurrences(bytes, rule.prefix).filter(|at| starts_token(bytes, *at)) {
        let body = run_of(bytes, at + rule.prefix.len(), rule.body);
        if body >= rule.min {
            found.push(Found {
                offset: at,
                end: at + rule.prefix.len() + body,
                kind: rule.kind,
            });
        }
    }
}

fn private_keys(bytes: &[u8], found: &mut Vec<Found>) {
    for at in occurrences(bytes, PRIVATE_KEY_BEGIN) {
        let start = at + PRIVATE_KEY_BEGIN.len();
        let end = start + run_of(bytes, start, armor_label);
        let label = bytes.get(start..end).unwrap_or_default();
        let closed = bytes.get(end..).is_some_and(|rest| rest.starts_with(ARMOR));
        if closed && PRIVATE_KEY_NAMES.iter().any(|name| label.ends_with(name)) {
            found.push(Found {
                offset: at,
                end: end + ARMOR.len(),
                kind: "private-key",
            });
        }
    }
}

fn jwts(bytes: &[u8], found: &mut Vec<Found>) {
    for at in occurrences(bytes, JWT_START) {
        if !starts_token(bytes, at) {
            continue;
        }
        let mut end = at;
        let mut parts = 0;
        while parts < JWT_PARTS {
            let part = run_of(bytes, end, url_safe);
            if part < JWT_PART_MIN {
                break;
            }
            end += part;
            parts += 1;
            if parts < JWT_PARTS {
                if bytes.get(end) != Some(&b'.') {
                    break;
                }
                end += 1;
            }
        }
        if parts == JWT_PARTS {
            found.push(Found {
                offset: at,
                end,
                kind: "jwt",
            });
        }
    }
}

fn emails(bytes: &[u8], found: &mut Vec<Found>) {
    for at in occurrences(bytes, b"@") {
        let before = bytes.get(..at).unwrap_or_default();
        let run = before
            .iter()
            .rev()
            .take_while(|byte| email_local(**byte))
            .count();
        let candidate = before.get(at - run..).unwrap_or_default();
        let Some(skip) = candidate.iter().position(u8::is_ascii_alphanumeric) else {
            continue;
        };
        let local = candidate.get(skip..).unwrap_or_default();
        let after = at + 1;
        let domain = bytes
            .get(after..after + run_of(bytes, after, email_domain))
            .unwrap_or_default();
        let kept = domain
            .iter()
            .rposition(u8::is_ascii_alphanumeric)
            .map_or(0, |last| last + 1);
        let domain = domain.get(..kept).unwrap_or_default();
        if valid_domain(domain) && !allowed_email(local, domain) {
            found.push(Found {
                offset: at - local.len(),
                end: after + domain.len(),
                kind: "email",
            });
        }
    }
}

fn valid_domain(domain: &[u8]) -> bool {
    let labels: Vec<&[u8]> = domain.split(|byte| *byte == b'.').collect();
    labels.len() >= 2
        && labels.iter().all(|label| !label.is_empty())
        && labels
            .last()
            .is_some_and(|top| top.len() >= 2 && top.iter().all(u8::is_ascii_alphabetic))
}

fn allowed_email(local: &[u8], domain: &[u8]) -> bool {
    let local = local.to_ascii_lowercase();
    let domain = domain.to_ascii_lowercase();
    (local.as_slice(), domain.as_slice()) == GITHUB_SSH
        || ALLOWED_LOCALS.contains(&local.as_slice())
        || ALLOWED_DOMAINS.contains(&domain.as_slice())
        || ALLOWED_SUFFIXES
            .iter()
            .any(|suffix| domain.ends_with(suffix))
}

fn paths(bytes: &[u8], found: &mut Vec<Found>) {
    for at in occurrences(bytes, b"/") {
        let rest = bytes.get(at + 1..).unwrap_or_default();
        for root in HOME_ROOTS {
            if !starts_with_ignore_case(rest, root) {
                continue;
            }
            let from = at + 1 + root.len();
            let name = bytes
                .get(from..from + run_of(bytes, from, path_name))
                .unwrap_or_default();
            let shared = SHARED_HOMES.contains(&name.to_ascii_lowercase().as_slice());
            if !name.is_empty() && !shared {
                found.push(Found {
                    offset: at,
                    end: from + name.len(),
                    kind: "home-path",
                });
            }
        }
        if starts_with_ignore_case(rest, MACHINE_ROOT) {
            let from = at + 1 + MACHINE_ROOT.len();
            let dir = run_of(bytes, from, path_name);
            if dir == MACHINE_DIR_LEN && bytes.get(from + dir) == Some(&b'/') {
                found.push(Found {
                    offset: at,
                    end: from + dir + 1,
                    kind: "machine-path",
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{check, masked, scan};
    use std::fs;
    use std::os::unix::fs::symlink;

    fn found(text: &str) -> Vec<(&'static str, String)> {
        let bytes = text.as_bytes();
        scan(bytes)
            .into_iter()
            .map(|found| (found.kind, masked(bytes, &found)))
            .collect()
    }

    fn kinds(text: &str) -> Vec<&'static str> {
        scan(text.as_bytes())
            .into_iter()
            .map(|found| found.kind)
            .collect()
    }

    #[test]
    fn github_tokens() {
        for prefix in ["p_", "o_", "u_", "s_", "r_"] {
            let token = ["gh", prefix, &"a1".repeat(18)].concat();
            assert_eq!(kinds(&format!("x = \"{token}\"")), ["github-token"]);
            assert!(kinds(&token[..token.len() - 1]).is_empty());
            assert!(kinds(&format!("my{token}")).is_empty());
        }
        let pat = ["github", "_pat_", &"A_9".repeat(8)].concat();
        assert_eq!(kinds(&pat), ["github-token"]);
        assert!(kinds(&pat[..30]).is_empty());
    }

    #[test]
    fn cloud_and_api_keys() {
        let aws = ["AK", "IA", "ABCDEFGHIJKLMNOP"].concat();
        assert_eq!(
            found(&format!("key={aws}")),
            [("aws-key", "AKIA…".to_string())]
        );
        assert_eq!(
            kinds(&["AS", "IA", "0123456789ABCDEF"].concat()),
            ["aws-key"]
        );
        assert!(kinds(&aws[..aws.len() - 1]).is_empty());
        assert!(kinds(&aws.to_ascii_lowercase()).is_empty());
        assert!(kinds(&format!("X{aws}")).is_empty());
        let keys = [
            ["sk", "-ant-", &"a-_9".repeat(5)].concat(),
            ["sk", "-proj-", &"a-_9".repeat(5)].concat(),
            ["sk", "-", &"aB34".repeat(8)].concat(),
            ["AI", "za", &"Ab_-9".repeat(7)].concat(),
            ["xo", "xb-", "12345-abcd"].concat(),
            ["xo", "xp-", "1234567890"].concat(),
            ["xo", "xa-", "1234567890"].concat(),
            ["xo", "xr-", "1234567890"].concat(),
            ["xo", "xs-", "1234567890"].concat(),
        ];
        for key in &keys {
            assert_eq!(kinds(key), ["api-key"], "{key}");
            assert!(kinds(&key[..key.len() - 1]).is_empty(), "{key}");
        }
        assert!(kinds(&["ri", "sk-", &"a".repeat(40)].concat()).is_empty());
        assert!(kinds(&["sk", "-", &"a".repeat(20), "-", &"b".repeat(20)].concat()).is_empty());
    }

    #[test]
    fn private_key_headers() {
        for label in ["", "RSA ", "OPENSSH ", "EC ", "ENCRYPTED "] {
            let header = ["-----BEGIN", " ", label, "PRIVATE KEY", "-----"].concat();
            assert_eq!(kinds(&format!("{header}\nAAAA")), ["private-key"]);
        }
        let pgp = ["-----BEGIN", " PGP PRIVATE KEY BLOCK", "-----"].concat();
        assert_eq!(found(&pgp), [("private-key", "----…".to_string())]);
        for other in [
            ["-----BEGIN", " PUBLIC KEY", "-----"].concat(),
            ["-----BEGIN", " CERTIFICATE", "-----"].concat(),
            ["-----BEGIN", " `x` PRIVATE KEY", "-----"].concat(),
            ["-----BEGIN", " RSA PRIVATE KEY"].concat(),
        ] {
            assert!(kinds(&other).is_empty(), "{other}");
        }
    }

    #[test]
    fn json_web_tokens() {
        let jwt = [
            "ey",
            "JhbGciOiJIUzI1NiJ9",
            ".",
            "ey",
            "JzdWIiOiIxMjM0In0",
            ".",
            "abcdefghij_-",
        ]
        .concat();
        assert_eq!(kinds(&format!("Bearer {jwt}")), ["jwt"]);
        assert!(kinds(&jwt[..jwt.len() - 3]).is_empty());
        assert!(kinds(&format!("x{jwt}")).is_empty());
        assert!(kinds(&["ey", "Jabcdefghij", ".", "abc"].concat()).is_empty());
    }

    #[test]
    fn email_addresses() {
        let email = ["alice.b+x", "@", "corp.io"].concat();
        assert_eq!(
            found(&format!("<{email}>")),
            [("email", "alic…".to_string())]
        );
        assert_eq!(
            kinds(&["Bob", "@", "Mail.Example.co.kr."].concat()),
            ["email"]
        );
        for allowed in [
            "noreply@corp.io",
            "No-Reply@corp.io",
            "a@example.com",
            "a@mail.example.org",
            "a@example.net",
            "a@host.example",
            "a@x.invalid",
            "a@x.test",
            "a@x.localhost",
            "1+name@users.noreply.github.com",
            "git@github.com:o/r.git",
        ] {
            assert!(kinds(allowed).is_empty(), "{allowed}");
        }
        for (local, domain) in [
            ("a.git", "github.com"),
            ("git", "github.com.io"),
            ("git", "a.github.com"),
            ("name", "github.com"),
        ] {
            assert_eq!(kinds(&[local, "@", domain].concat()), ["email"]);
        }
        for not_email in [
            "a@b", "x @ y.io", "a@b.c1", "@user", "$@", "a@.io", "a@b..io",
        ] {
            assert!(kinds(not_email).is_empty(), "{not_email}");
        }
    }

    #[test]
    fn home_and_machine_paths() {
        let home = ["/Us", "ers/alice/projects"].concat();
        assert_eq!(found(&home), [("home-path", "/Use…".to_string())]);
        assert_eq!(kinds(&["cd /ho", "me/bob"].concat()), ["home-path"]);
        assert_eq!(kinds(&["/us", "ers/Alice"].concat()), ["home-path"]);
        for allowed in [
            "/Users/Shared/x",
            "/Users/runner/work",
            "/home/user/",
            "/home/me",
            "/Users/example/",
            "/Users/<name>/",
            "/Users/$USER/x",
            "/Users/",
        ] {
            assert!(kinds(allowed).is_empty(), "{allowed}");
        }
        let machine = ["/private/var/fol", "ders/zz/abc/T/"].concat();
        assert_eq!(found(&machine), [("machine-path", "/var…".to_string())]);
        assert_eq!(kinds(&["/var/fol", "ders/a_/"].concat()), ["machine-path"]);
        for allowed in ["/var/folders/", "/var/folders/abc/", "/var/folders/<x>/"] {
            assert!(kinds(allowed).is_empty(), "{allowed}");
        }
    }

    #[test]
    fn token_boundaries() {
        for token in [
            ["ghp_", &"a".repeat(36)].concat(),
            ["github_pat_", &"_".repeat(22)].concat(),
            ["ASIA", &"1".repeat(16)].concat(),
            ["sk-", &"a".repeat(32)].concat(),
            ["eyJ", "1234567", ".1234567890", ".abcdefghij"].concat(),
        ] {
            for before in ["", " ", ".", "+"] {
                assert_eq!(kinds(&format!("{before}{token}")).len(), 1);
            }
            for before in ["a", "Z", "9", "_", "-"] {
                assert!(kinds(&format!("{before}{token}")).is_empty());
            }
        }
    }

    #[test]
    fn overlapping_values_are_reported_once() {
        let nested = ["/Us", "ers/ho", "me/alice"].concat();
        assert_eq!(found(&nested), [("home-path", "/Use…".to_string())]);
        let header = ["-----BEGIN", " PRIVATE KEY", "-----"].concat();
        let chained = format!("{header}{}", &header[5..]);
        assert_eq!(kinds(&chained), ["private-key"]);
        let aws = ["AK", "IA", "ABCDEFGHIJKLMNOP"].concat();
        assert_eq!(kinds(&format!("{aws}@corp.io")), ["aws-key"]);
        assert_eq!(kinds(&format!("{nested} {nested}")).len(), 2);
        assert_eq!(
            kinds(&format!("{nested} {aws}@corp.io{header}")),
            ["home-path", "aws-key", "private-key"]
        );
        assert_eq!(
            kinds(&format!("{header}{header}")),
            ["private-key", "private-key"]
        );
    }

    #[test]
    fn repeated_prefixes_are_scanned_once() {
        for (piece, kind) in [
            ("github_pat_", "github-token"),
            ("sk-ant-", "api-key"),
            ("AKIA", "aws-key"),
            ("xoxb-", "api-key"),
        ] {
            let text = piece.repeat(20_000);
            assert_eq!(kinds(&format!(" {text}")), [kind], "{piece}");
        }
        let jwt = ["ey", "J", &"a".repeat(10), "."].concat().repeat(20_000);
        assert_eq!(kinds(&jwt).len(), 6_666);
    }

    #[test]
    fn positions_count_lines_and_characters() {
        let root = std::env::temp_dir().join(format!("xtask-secrets-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir(&root).unwrap();
        fs::create_dir_all(root.join("x/target")).unwrap();
        let aws = ["AK", "IA", "ABCDEFGHIJKLMNOP"].concat();
        let mut binary = vec![0xff, 0xfe, b'\n', b' ', b' '];
        binary.extend_from_slice(aws.as_bytes());
        fs::write(root.join("x/target/blob.bin"), &binary).unwrap();
        fs::write(
            root.join("notes.md"),
            format!("ok\n한 {aws} {aws}\n{}", ["/ho", "me/bob"].concat()),
        )
        .unwrap();
        symlink(root.join("notes.md"), root.join("linked.md")).unwrap();
        symlink(root.join("x/target"), root.join("linked-dir")).unwrap();
        for dir in [".git", "target", ".runs", ".shots"] {
            fs::create_dir(root.join(dir)).unwrap();
            fs::write(root.join(dir).join("ignored"), &binary).unwrap();
        }
        fs::write(root.join(".DS_Store"), &binary).unwrap();
        let mut lines = Vec::new();
        let outcome = check(&root, |line| lines.push(line.to_string())).unwrap();
        assert_eq!((outcome.checked, outcome.violations), (2, 4));
        assert_eq!(
            lines,
            [
                "notes.md:2:3: aws-key: AKIA…",
                "notes.md:2:24: aws-key: AKIA…",
                "notes.md:3:1: home-path: /hom…",
                "x/target/blob.bin:2:3: aws-key: AKIA…",
            ]
        );
        let mut exact = vec![0x80; 1024 * 1024 - aws.len()];
        exact.extend_from_slice(aws.as_bytes());
        fs::write(root.join("big.txt"), exact).unwrap();
        lines.clear();
        let outcome = check(&root, |line| lines.push(line.to_string())).unwrap();
        assert_eq!((outcome.checked, outcome.violations), (3, 5));
        assert_eq!(lines[0], "big.txt:1:1: aws-key: AKIA…");
        fs::write(root.join("big.txt"), vec![b'a'; 1024 * 1024 + 1]).unwrap();
        assert!(check(&root, |_| {}).is_err());
        fs::remove_dir_all(&root).unwrap();
    }
}
