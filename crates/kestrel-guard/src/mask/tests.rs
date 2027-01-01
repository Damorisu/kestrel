use super::*;
use kestrel_agent::Screen;
use kestrel_base::speed::is_within;
use std::time::Duration;

const BODY: [&str; 2] = [
    "MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSj7VhT2/pZ+kQx9LrN4sYe8WcU",
    "b3Jk5Tz+Q1uHn8/RfXa6MvLe2GdWs9PyKc4oBi7ZtE0xVqN+jSg5DhFr3AmUw8Yl",
];
const ENDS: &str = concat!("-----END ", "PRIVATE KEY-----");

fn shows_a_key(text: &str) -> bool {
    let mut parts = BODY.iter().flat_map(|line| line.as_bytes().windows(12));
    parts.any(|part| text.contains(std::str::from_utf8(part).unwrap()))
}

#[test]
fn a_key_inside_a_command_is_hidden_but_the_command_stays() {
    let key = private_key("MIIEvQIBADANBg");
    let inline = key.replace('\n', " ");
    for (command, shown) in [
        (
            format!("cat > k <<E\n{key}\nE\nls"),
            "cat > k <<E\n•••\nE\nls",
        ),
        (format!("echo '{key}' > k"), "echo '•••' > k"),
        (format!("echo '{inline}' > k; ls"), "echo '•••' > k; ls"),
        (format!("a {inline} b {inline} c"), "a ••• b ••• c"),
        (format!("ls; echo MIIabc {ENDS} b"), "••• b"),
        (
            format!("echo '{key}'; A_KEY=ab ls"),
            "echo '•••'; A_KEY=••• ls",
        ),
        (format!("echo ghp_abcdef{key} b"), "echo ••• b"),
        (
            format!("printf '{}'", key.replacen("GIN", "G\\\nIN", 1)),
            "printf '•••'",
        ),
        (
            format!("printf '{}'", key.replacen("GIN", "G''IN", 1)),
            "printf '•••'",
        ),
    ] {
        assert_eq!(mask_command(&command), shown);
        assert_eq!(mask(&command), shown);
    }
}

#[test]
fn secrets_are_hidden_wherever_a_command_puts_them() {
    let long = "aB3".repeat(14);
    for (command, shown) in [
        ("GITHUB_TOKEN=abc cargo test", "GITHUB_TOKEN=••• cargo test"),
        ("export API_KEY='a b' ; ls", "export API_KEY=••• ; ls"),
        ("export API_KEY='a b';ls", "export API_KEY=•••;ls"),
        ("A_TOKEN=a\\ b\\' run c", "A_TOKEN=••• run c"),
        ("A_TOKEN=\"a \\\" b\" run", "A_TOKEN=••• run"),
        ("A_TOKEN='a\\' run", "A_TOKEN=••• run"),
        ("tool --password hunter2 -v", "tool --password ••• -v"),
        ("tool --password=hunter2 -v", "tool --password=••• -v"),
        ("tool --password basic", "tool --password •••"),
        ("tool --api-key 'a b' -v", "tool --api-key ••• -v"),
        ("tool -key abc -v", "tool -key ••• -v"),
        ("tool --db.key abc -v", "tool --db.key ••• -v"),
        ("tool -storepass abc -v", "tool -storepass ••• -v"),
        ("tool -passin 'pass:a b' x", "tool -passin 'pass:•••' x"),
        ("tool --token --password abc", "tool --token ••• •••"),
        ("tool --token basic abc -v", "tool --token •••"),
        ("tool --password a; ls", "tool --password •••; ls"),
        ("tool --password; ls", "tool --password; ls"),
        ("tool --password <(cat a)", "tool --password •••"),
        ("tool --max-tokens 12abc x", "tool --max-tokens 12abc x"),
        (
            "curl -H \"Authorization: Bearer abc.def\" x",
            "curl -H \"Authorization: •••\" x",
        ),
        (
            "curl -H 'Authorization:token' abc x",
            "curl -H 'Authorization:•••",
        ),
        (
            "curl -H Authorization: token abc",
            "curl -H Authorization: •••",
        ),
        (
            "curl -d '{\"password\":\"abc\"}' x",
            "curl -d '{\"password\":•••' x",
        ),
        (
            "curl -d \"{\\\"password\\\":\\\"abc\\\"}\" x",
            "curl -d \"{\\\"password\\\":•••\" x",
        ),
        ("DB_PASS=abc run", "DB_PASS=••• run"),
        ("password = a b | tee c", "password = •••"),
        ("API key: a b && c", "API key: •••"),
        ("TOKEN=;ls", "TOKEN=•••"),
        ("TOKEN: ; ls", "TOKEN: •••"),
        ("TOKEN= abc x", "TOKEN= •••"),
        ("TOKEN=\"\" abc x", "TOKEN=•••"),
        ("echo 'password:' abc x", "echo 'password:•••"),
        ("TOKENS=(ab cd) x; ls", "TOKENS=•••"),
        ("TOKENS[0]='a b' run", "TOKENS[0]=••• run"),
        ("TOKEN=basic ./run", "TOKEN=•••"),
        ("TOKEN=:: ./run", "TOKEN=•••"),
        ("TOKEN==abc ./run", "TOKEN=••• ./run"),
        ("ToKeN=abc ./run", "ToKeN=••• ./run"),
        ("API2_KEY_ID=abc ./run", "API2_KEY_ID=••• ./run"),
        ("password := a b; ls", "password :•••"),
        ("[ \"$PASSWORD\" == \"a b\" ] && ls", "[ \"$PASSWORD\" =•••"),
        ("tool --password === x", "tool --password •••"),
        ("curl -u me:abc,token=xyz x", "curl -u me:••• x"),
        (
            "sh -c 'tool --password a token=b' x",
            "sh -c 'tool --password •••' x",
        ),
        (
            "sh -c 'tool token=b --password a' x",
            "sh -c 'tool token=•••' x",
        ),
        ("X=\"$(curl -u me:abc y)\" z", "X=\"$(curl -u me:•••"),
        ("X=\"$(A_KEY=\"a b\" y)\" z", "X=\"$(A_KEY=•••"),
        ("X=\"$(run \"A_KEY=a b\" y)\" z", "X=\"$(run \"A_KEY=•••"),
        ("X=\"\\$(\" A_KEY=\"a b\" z", "X=\"\\$(\" A_KEY=•••"),
        ("X=$'it\\'s' A_KEY=$'a\\' b' z", "X=$'it\\'s' A_KEY=•••"),
        ("it's A_KEY='a b' z", "it's A_KEY=•••"),
        ("A_KEY='a\nb' run\nls", "A_KEY=•••"),
        ("A_KEY=$'a\nb' run\nls", "A_KEY=•••"),
        ("A_KEY=x$'a\\'\nb' run\nls", "A_KEY=•••"),
        ("A_KEY=\"$(x \"a\nb\")\" run", "A_KEY=•••"),
        ("password: a \"b\nc\" d\nls", "password: •••"),
        ("# password: a \"b;c\" d; ls", "# password: •••"),
        ("# password: 'a\nls b' c", "# password:•••"),
        ("\"password\": a b; ls", "\"password\": •••"),
        ("'password:' a b", "'password:•••"),
        ("A_KEY=\"$(x \"a b\" c)\" run", "A_KEY=•••"),
        ("X=\"$(A_KEY=a y\nw)\" z", "X=\"$(A_KEY=•••"),
        ("X=\"$(w\nA_KEY=a y)\" z", "X=\"$(w\nA_KEY=•••"),
        (
            "x \"Password for $(id -un): a b\" c",
            "x \"Password for $(id -un): •••",
        ),
        ("--password \"$(x \"a b\" c)\" run", "--password •••"),
        ("A_KEY=a\"$(x 'a b' c)\" run", "A_KEY=•••"),
        ("TOKENS=(a \"b\nc\" d)", "TOKENS=•••"),
        ("run \"A_KEY=a\nb\" c", "run \"A_KEY=•••"),
        ("tool --password \"a\nb\" run\nls", "tool --password •••"),
        ("tool --password \\\n  abc run", "tool --password   ••• run"),
        ("password: a \\\n b\nls", "password: •••\nls"),
        ("A_KEY=ab\\\ncd run", "A_KEY=••• run"),
        ("curl -u me:ab\\\n:cd x", "curl -u me:••• x"),
        ("x\\\n--password ab", "x\\\n--password ab"),
        (
            "cat <<'E' > f\nit's\nA_KEY=\"a\nb\" x\nE\nB_KEY='a\nb' run",
            "cat <<'E' > f\nit's\nA_KEY=•••",
        ),
        (
            "cat <<-A <<B\nit's\n\tA\n\"\nB\nA_KEY='a\nb' run",
            "cat <<-A <<B\nit's\n\tA\n\"\nB\nA_KEY=•••",
        ),
        (
            "echo \"a\nb\" && A_KEY=\"a b\" run",
            "echo \"a\nb\" && A_KEY=•••",
        ),
        (
            "echo \"a\nb\" && run \"A_KEY=a b\" c",
            "echo \"a\nb\" && run \"A_KEY=•••",
        ),
        (
            "echo \"a\nb\" && curl -u \"me:a b\" c",
            "echo \"a\nb\" && curl -u \"me:•••",
        ),
        (
            "cat <<E\nit's\nE\ncurl -u 'me:a b' c",
            "cat <<E\nit's\nE\ncurl -u 'me:•••",
        ),
        ("sh -c 'A_KEY=abc\n./run'", "sh -c 'A_KEY=•••"),
        (
            "python -c \"u = 'token=' + t\nprint(u)\"",
            "python -c \"u = 'token=•••",
        ),
        ("run 'token=a b,_key=c' x", "run 'token=•••' x"),
        (
            "echo 'X: Bearer abcdefghijkl' # 끝",
            "echo 'X: Bearer •••' # 끝",
        ),
        ("echo Bearer abc x", "echo Bearer ••• x"),
        (
            "echo 'Password for me: a b' x",
            "echo 'Password for me: •••' x",
        ),
        (
            "sh -c \"tool --password abc 'x y'\" z",
            "sh -c \"tool --password •••\" z",
        ),
        (
            "fetch https://a:b@one/,https://c:d@two/",
            "fetch https://•••@one/,https://•••@two/",
        ),
        ("curl -u me:abc https://a.b", "curl -u me:••• https://a.b"),
        ("curl -su 'me:a b' x", "curl -su 'me:•••' x"),
        ("curl --user me:abc x", "curl --user me:••• x"),
        ("curl --proxy-user me:abc x", "curl --proxy-user me:••• x"),
        ("curl --user=me:abc x", "curl --user=me:••• x"),
        ("curl --proxy-user=me:abc", "curl --proxy-user=me:•••"),
        ("curl -U me:abc x", "curl -U me:••• x"),
        ("curl -ume:abc x", "curl -ume:••• x"),
        ("curl -Ume:abc x", "curl -Ume:••• x"),
        (
            "run --password-stdin -u me:abc",
            "run --password-stdin ••• me:•••",
        ),
        (
            "psql 'postgres://me:a b@host/c' x",
            "psql 'postgres://•••@host/c' x",
        ),
        (
            "python -c \"d['password'] = 'a b'\" x",
            "python -c \"d['password'] = •••\" x",
        ),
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
        (&format!("echo {}", split_token()), "echo •••"),
    ] {
        assert_eq!(mask(command), shown);
    }
}

#[test]
fn command_boundaries() {
    for (command, shown) in [
        (
            "TOKEN=\"$(printf \"%s\" abc)\nhunter2\" ./deploy",
            "TOKEN=•••",
        ),
        ("tool --to\\\nken hunter2", "tool --token •••"),
        ("TOKEN=b'a'sic ./deploy", "TOKEN=•••"),
        ("TOKEN=abc ./deploy", "TOKEN=••• ./deploy"),
        ("TOKEN=:: ./deploy", "TOKEN=•••"),
        (
            "TOKEN=abc ./deploy https://a.b",
            "TOKEN=••• ./deploy https://a.b",
        ),
        ("sh -c 'TOKEN=\"앞\n뒤\"'", "sh -c 'TOKEN=•••"),
        (
            "cat <<E\nit's\nE\nTOKEN=a run",
            "cat <<E\nit's\nE\nTOKEN=•••",
        ),
        ("TOKEN=${X:-a b} run", "TOKEN=•••"),
        ("TOKEN=${X} run", "TOKEN=••• run"),
        ("a\\\\\nTOKEN=x run", "a\\\\\nTOKEN=•••"),
        ("a\\\nb", "a\\\nb"),
        ("--password < file run", "--password < •••"),
        ("echo '$(x)'\nBearer x run", "echo '$(x)'\nBearer •••"),
        (
            "echo '$(x)'\necho ghp_0123456789abcdef\npass:abc run",
            "echo '$(x)'\necho •••\npass:•••",
        ),
        (
            "echo $(x)\nhttps://me:a@host/ run",
            "echo $(x)\nhttps://•••",
        ),
        ("curl -u \"a b:ab\" \"$(url)\"", "curl -u \"a b:•••"),
        ("curl -u \"$(id -un):ab\" x", "curl -u \"$(id -un):•••"),
        ("curl '--user=a b:ab' \"$(x)\"", "curl '--user=a b:•••"),
        ("curl \"--us\"'er=a 'b:ab $(x)", "curl \"--us\"'er=a 'b:•••"),
        ("run TOKEN=\u{3000}", "run TOKEN=•••"),
        ("run 'TO'KEN=' '", "run 'TO'KEN=•••"),
        ("run 'TO'KEN='  ' x", "run 'TO'KEN=•••"),
        ("run 'TOKEN= ' x", "run 'TOKEN=•••"),
        ("run $(x) 'TOKEN= ' x", "run $(x) 'TOKEN=•••"),
        ("run $(x) TOKEN: ab", "run $(x) TOKEN: •••"),
        ("run $(x) --token 'ab'", "run $(x) --token •••"),
        ("curl -u me': ' x", "curl -u me':••• x"),
        ("curl \"https://'@host\"", "curl \"https://•••@host\""),
        ("curl \"https://'@host\" $(x)", "curl \"https://•••"),
        ("curl https://@host $(x)", "curl https://@host $(x)"),
        ("echo TOKEN=\\: ab run", "echo TOKEN=•••"),
        ("tool --db.key \\: ab run", "tool --db.key •••"),
        ("run $(x) a\"pw\"=ab", "run $(x) a\"pw\"=•••"),
        ("run a\"pw\"=ab x", "run a\"pw\"=••• x"),
        ("sh -c 'tool --token::ab'", "sh -c 'tool --token:•••'"),
        (
            "sh -c 'tool --token[0]::ab' x",
            "sh -c 'tool --token[0]:•••' x",
        ),
        (
            "echo 'tool --password::Basic' ab",
            "echo 'tool --password:•••",
        ),
        ("run $(x) --token::ab", "run $(x) --token:•••"),
        ("tool --token {fd}>log ab", "tool --token •••"),
        ("tool --token &>|log ab", "tool --token &>|•••"),
        ("tool --token 2&>log ab", "tool --token •••"),
        ("curl -u 2&>>log me:ab", "curl -u 2&>>log me:•••"),
        ("tool --token >&|log ab", "tool --token >&|•••"),
        ("tool --token >>&|log ab", "tool --token >>&|•••"),
        ("curl -u &>|log me:ab", "curl -u &>|log me:•••"),
        ("tool --token &|ls ab", "tool --token &|ls ab"),
        ("tool --token > ;ls ab", "tool --token > ;ls ab"),
        ("cd api && key=ab make", "cd api && key=ab make"),
        ("cat api|key=ab make", "cat api|key=ab make"),
        (
            "cd some/folder; x y TOKEN=ab z",
            "cd some/folder; x y TOKEN=••• z",
        ),
        ("cd a; tool to'ken:':ab z", "cd a; tool to'ken:••• z"),
        (
            "case x in api) key=ab make;; esac",
            "case x in api) key=ab make;; esac",
        ),
        ("unset TOKEN; : ab", "unset TOKEN; : ab"),
        ("make api key=ab x", "make api key=••• x"),
        ("cd api &>log key=ab x", "cd api &>log key=ab x"),
        ("[ $TOKEN = ab ] && x", "[ $TOKEN = •••"),
        ("noglob tool token(a)=ab x", "noglob tool token(a)=•••"),
        ("noglob tool --token (ab) x", "noglob tool --token •••"),
        ("noglob tool --token a(b) x", "noglob tool --token •••"),
        ("noglob tool TOKEN=a(b) x", "noglob tool TOKEN=•••"),
        ("noglob tool --token a<1-9>b x", "noglob tool --token •••"),
        ("noglob tool --token a<->b x", "noglob tool --token •••"),
        ("tool --token a<1-9 x", "tool --token •••<1-9 x"),
        ("tool --token a<>log x", "tool --token •••<>log x"),
        ("tool --token <(a) x", "tool --token •••"),
        ("tool \"<(a)\" --token b x", "tool \"<(a)\" --token ••• x"),
        ("tool --token $[1 + 1]b x", "tool --token •••"),
        ("noglob curl -u (me:ab) x", "noglob curl -u (me:•••"),
        ("noglob curl -u me:a(b) x", "noglob curl -u me:•••"),
        ("noglob curl -u (me:ab) $(x)", "noglob curl -u (me:•••"),
        ("ls *(.) && tool a(b) x", "ls *(.) && tool a(b) x"),
        ("tool \"--db|key\" ab x", "tool \"--db|key\" ab x"),
        ("tool \"--token|\" ab x", "tool \"--token|\" ab x"),
        ("tool '--db\\key' ab x", "tool '--db\\key' ab x"),
        ("tool --db'\\'key ab x", "tool --db'\\'key ab x"),
        ("tool --db\\\\key ab x", "tool --db\\\\key ab x"),
        ("tool --db\\.key ab x", "tool --db\\.key ••• x"),
        ("tool --db\u{3000}key ab x", "tool --db\u{3000}key ab x"),
        ("tool '--pass\\word' ab x", "tool '--pass\\word' ••• x"),
        ("tool \"--token|\"=ab x", "tool \"--token|\"=••• x"),
        ("(tool --token ab) && x", "(tool --token •••) && x"),
        ("x; (tool --token ab)", "x; (tool --token •••)"),
        ("x \\; (tool --token ab) y", "x \\; (tool --token •••"),
        (
            "case x in --token) shift;; esac",
            "case x in --token) shift;; esac",
        ),
        ("tool --token |&ls ab", "tool --token |&ls ab"),
        ("tool --token & >log ls", "tool --token & >log ls"),
        ("tool -u {fd}>log me:ab x", "tool -u {fd}>log me:•••"),
        ("tool --token {a,b} x", "tool --token ••• x"),
        ("tool {--token,ab} x", "tool {--token,ab} x"),
        ("tool --token {a>log x", "tool --token •••>log x"),
        ("tool --token a}>log x", "tool --token •••>log x"),
        (
            "echo pas\"sword for me:/\"/ab x",
            "echo pas\"sword for me:••• x",
        ),
        (
            "x \"c pas\"sword' for me:':ab y",
            "x \"c pas\"sword' for me:••• y",
        ),
        ("tool --token a>log x", "tool --token •••>log x"),
        ("echo Password for me: ab", "echo Password for me: ab"),
        (
            "echo 'Password for me: ab' x",
            "echo 'Password for me: •••' x",
        ),
        (
            "echo Pass\"word for me\":/\\'/ab x",
            "echo Pass\"word for me\":••• x",
        ),
        ("echo x:\\:\\//me:ab@host", "echo x:\\:\\//•••@host"),
        ("echo to\"ken:\":ab x", "echo to\"ken:••• x"),
        ("run 'tool --tokens 12' x", "run 'tool --tokens •••' x"),
        ("a\\\nb TOKEN=", "a\\\nb TOKEN="),
        ("a\\\nb $(x) TOKEN=", "a\\\nb $(x) TOKEN="),
        ("echo 'token=a Password for me:' ab run", "echo 'token=•••"),
        ("echo 'token=a --password Basic' ab run", "echo 'token=•••"),
        ("echo 'token=a 비밀번호: b' run", "echo 'token=•••' run"),
        (
            "echo 'Password for me:' ab run",
            "echo 'Password for me:•••",
        ),
        (
            "echo 'Password for me: Basic' ab run",
            "echo 'Password for me:•••",
        ),
        (
            "echo --token; 2>/dev/null ls",
            "echo --token; 2>/dev/null ls",
        ),
        ("echo --token; >log ls", "echo --token; >log ls"),
        ("curl -u; 2>log echo a:b", "curl -u; 2>log echo a:b"),
        ("curl -u \"me:   \nab\" host", "curl -u \"me:•••"),
        ("tool --password <&3 ab", "tool --password <&•••"),
        ("run $(x) TOKEN=\u{3000}", "run $(x) TOKEN=•••"),
        (
            "curl --user=\"$(id -un):ab\" x",
            "curl --user=\"$(id -un):•••",
        ),
        (
            "curl --us\"er\" \"a b:ab\" $(url)",
            "curl --us\"er\" \"a b:•••",
        ),
        (
            "curl -u \"$(id)\" --password ab c:d",
            "curl -u \"$(id)\" --password •••",
        ),
        ("tool --password>log ab $(id)", "tool --password•••"),
        ("tool --password>log ab", "tool --password>•••"),
        ("curl -u >log me:ab x", "curl -u >log me:•••"),
        ("curl -u 2>/dev/null me:ab x", "curl -u 2>/dev/null me:•••"),
        ("curl -u 2>log me:ab $(x)", "curl -u 2>log me:•••"),
        ("curl -u >log me:ab $(x)", "curl -u >log me:•••"),
        ("$(x) -u a;b:c", "$(x) -u a;b:c"),
        ("x -u >a b; y -u >c d:e f", "x -u >a b; y -u >c d:•••"),
        ("tool --password 2>&1 ab x", "tool --password •••"),
        ("tool --password &>log ab x", "tool --password &>•••"),
        ("tool --password >| log ab x", "tool --password >| •••"),
        ("tool --password 12 >log x", "tool --password ••• >log x"),
        ("tool --tokens 2>log ab", "tool --tokens •••"),
        ("tool --tokens 1.2만 x", "tool --tokens ••• x"),
        (
            "tool --password-tokens 12 x",
            "tool --password-tokens ••• x",
        ),
        (
            "tool --max-tokens \"4096\" $(x)",
            "tool --max-tokens \"4096\" $(x)",
        ),
        (
            "tool \"--max-tokens\" 4096 $(x)",
            "tool \"--max-tokens\" 4096 $(x)",
        ),
        ("tool --tokens>log ab $(x)", "tool --tokens•••"),
        ("tool --db.tokens ab $(x)", "tool --db.tokens •••"),
        ("tool --db.tokens=12 $(x)", "tool --db.tokens=•••"),
        ("tool --db.tokens=12 x", "tool --db.tokens=••• x"),
        ("tool --db.key=ab x", "tool --db.key=••• x"),
        ("echo --token::Kind", "echo --token:•••"),
        ("echo token::Kind", "echo token::Kind"),
        ("MAX_TOKENS=4096>out", "MAX_TOKENS=4096>out"),
        (
            "maxTokens=12 maxOutputTokens=9",
            "maxTokens=12 maxOutputTokens=9",
        ),
        ("max_password_tokens=12 x", "max_password_tokens=••• x"),
        ("tool --tokens 0<in ab $(x)", "tool --tokens •••"),
        ("tool --db.key=\"a b\" x", "tool --db.key=••• x"),
        ("tool \"--db.key=a b\" x", "tool \"--db.key=•••\" x"),
        ("tool --db.key= ab x", "tool --db.key= •••"),
        ("tool --db.key=ab $(x)", "tool --db.key=•••"),
        ("tool --db.k\"ey\"=ab x", "tool --db.k\"ey\"=••• x"),
        (
            "curl --us\"er\"=\"a b:ab\" $(url)",
            "curl --us\"er\"=\"a b:•••",
        ),
        (
            "curl -u \"$(id)\" --db.key ab c:d",
            "curl -u \"$(id)\" --db.key •••",
        ),
        ("PASSWORD=ab TOKENS=12 x", "PASSWORD=••• TOKENS=••• x"),
        ("TOKENS=12 x", "TOKENS=••• x"),
        ("TOKENS=12 $(x)", "TOKENS=•••"),
        ("run 'a TOKENS=12 b' c", "run 'a TOKENS=•••' c"),
        ("curl -u 'me:   ' host", "curl -u 'me:•••' host"),
        ("curl -u \"me:\"\\\" host", "curl -u \"me:••• host"),
        ("curl -\\u me:\\\" host", "curl -\\u me:••• host"),
        ("TOKEN=\u{3000}ab host", "TOKEN=••• host"),
        ("TOKEN=\u{3000} host", "TOKEN=••• host"),
        ("TOKEN='   ' host", "TOKEN=•••"),
        ("TO\"KEN\"='$' host", "TO\"KEN\"=•••"),
        ("tool --token \"123\">log echo", "tool --token •••>log echo"),
        (
            "psql \"https://me:a\\\"@host\" x",
            "psql \"https://•••@host\" x",
        ),
        ("a 비밀번호(토큰:12) x", "a 비밀번호(토큰:•••"),
        ("curl -4u me:ab x", "curl -4u me:••• x"),
        ("curl -#u me:ab $(x)", "curl -#u me:•••"),
        ("curl -u &>log me:ab $(x)", "curl -u &>log me:•••"),
        ("tool --tokens 12 > log ab", "tool --tokens ••• > log ab"),
        ("x=$(y) tool --password\nls", "x=$(y) tool --password\nls"),
        ("run ${API_KEY-ab} x", "run ${API_KEY•••"),
        ("run ${API_KEY+ab} x", "run ${API_KEY•••"),
        ("run ${API_KEY?ab} x", "run ${API_KEY•••"),
        ("run ${API_KEY/a/b} x", "run ${API_KEY•••"),
        ("run ${비밀번호-ab} x", "run ${비밀번호•••"),
        ("run ${API_KEY} ${HOME-ab}", "run ${API_KEY} ${HOME-ab}"),
        ("TOKEN=ab\u{3000}cd run", "TOKEN=••• run"),
        ("echo a\u{7f}\u{85}b", "echo a␡\u{fffd}b"),
        (
            "docker run -u 1000 -v \"$(pwd)\":/a b:c",
            "docker run -u 1000 -v \"$(pwd)\":/a b:c",
        ),
        ("a -v `pwd`:/a $(pwd): b", "a -v `pwd`:/a $(pwd): b"),
        (
            "tool --max-tokens 4096 \"$(a)\" --tokens ab c",
            "tool --max-tokens 4096 \"$(a)\" --tokens •••",
        ),
        ("a $(x) (pwd): b", "a $(x) (pwd): •••"),
        ("sort -u > \"$(date).txt\"", "sort -u > \"$(date).txt\""),
        (
            "ls | sort -u 2>/dev/null > out.txt",
            "ls | sort -u 2>/dev/null > out.txt",
        ),
    ] {
        assert_eq!(mask_command(command), shown, "{command}");
    }
}

#[test]
fn quotes_never_break_up_a_name_or_a_value() {
    for (command, shown) in [
        ("curl -u $'me:abc' x", "curl -u $'me:•••"),
        ("curl -u'me':abc x", "curl -u'me':••• x"),
        (
            "curl --user=\"me:abc\" \"$(cat url)\"",
            "curl --user=\"me:•••",
        ),
        ("curl --us'er' 'me':a\"b c\" x", "curl --us'er' 'me':••• x"),
        (
            "psql \"https://me:ab\"'cd@host/a' x",
            "psql \"https://•••@host/a' x",
        ),
        ("psql ht\"tps://me:\"ab@host x", "psql ht\"tps://•••@host x"),
        ("keytool -storepass=abc x", "keytool -storepass=••• x"),
        ("tool --to\"ken\"=abc x", "tool --to\"ken\"=••• x"),
        ("tool --to'ken' abc x", "tool --to'ken' ••• x"),
        ("tool --to\\ken 'a b' x", "tool --to\\ken ••• x"),
        ("TOK\"EN\"=a'b c' run", "TOK\"EN\"=••• run"),
        (
            "openssl -passin p'a'ss:abc x",
            "openssl -passin p'a'ss:••• x",
        ),
        ("curl -H Bea'rer 'abcdefgh1234 x", "curl -H Bea'rer '••• x"),
        (
            "curl -d '{\"pass'word'\":\"a b\"}' x",
            "curl -d '{\"pass'word'\":••• x",
        ),
        (
            "curl -d '{\"PGPAS''SWORD\":\":abc\"}' x",
            "curl -d '{\"PGPAS''SWORD\":••• x",
        ),
        ("echo gh\"p_01234567\"89abcdef x", "echo ••• x"),
        ("echo a'b' \"c d\" $'e' \\f", "echo a'b' \"c d\" $'e' \\f"),
        (
            "cargo test 'auth::to'ken\"::tests\"",
            "cargo test 'auth::to'ken\"::tests\"",
        ),
    ] {
        assert_eq!(mask_command(command), shown, "{command}");
    }
}

#[test]
fn quotes_leave_and_places_stay() {
    let (bare, places) = unquoted("$x\"가\"$'나'\\n$");
    assert_eq!(bare, "$x가나n$");
    assert_eq!(places, [0, 1, 3, 4, 5, 9, 10, 11, 14, 15]);
    assert_eq!(unquoted("a:':'b'::'c").0, "a::b::c");
}

#[test]
fn a_line_that_expands_has_no_words() {
    for line in [
        "a $(b)",
        "a <(b)",
        "a >(b)",
        "a `b`",
        "a $'b'",
        "a $\"b\"",
        "a ${}",
        "a ${b:-c}",
        "a \\",
    ] {
        assert!(words(line).is_none(), "{line}");
    }
    assert_eq!(words("a ${b} c").map(|words| words.len()), Some(3));
}

#[test]
fn only_long_or_known_runs_look_secret() {
    for (run, secret) in [
        ("ghp_0123456", false),
        ("ghp_01234567", true),
        (&"Aa1".repeat(13), false),
        (&"Aa1b".repeat(10), true),
    ] {
        assert_eq!(is_secret(run), secret, "{run}");
    }
}

#[test]
fn written_names() {
    for (line, shown) in [
        ("apiKey=ab", "apiKey=•••"),
        ("dbPASS=ab", "dbPASS=•••"),
        ("TOKEN2_VALUE=ab", "TOKEN2_VALUE=•••"),
        ("sort_key=ab", "sort_key=•••"),
        ("**비밀번호** 확인: ab", "**비밀번호** 확인: •••"),
        ("max_tokens: 4096", "max_tokens: 4096"),
        ("토큰: 1.2만", "토큰: 1.2만"),
        ("TOKEN[][prod]=hunter2", "TOKEN[][prod]=•••"),
        ("Password for tokens: 123456", "Password for tokens: •••"),
        ("TOKEN２= hunter2", "TOKEN２= •••"),
        ("ＰＡＳＳＷＯＲＤ：ab", "ＰＡＳＳＷＯＲＤ：•••"),
        ("TOKEN٣=ab", "TOKEN٣=•••"),
        ("비밀번호(토큰): 123456", "비밀번호(토큰): •••"),
        ("비밀번호[a](토큰): 123456", "비밀번호[a](토큰): •••"),
        ("토큰(입력(tokens)): 12", "토큰(입력(tokens)): 12"),
        ("config(token(prod)): ab", "config(token(prod)): •••"),
        ("API 키【운영】: ab", "API 키【운영】: •••"),
        (
            "비밀번호 『운영 〈서울〉』: ab",
            "비밀번호 『운영 〈서울〉』: •••",
        ),
        ("tokens(password(prod)): 12", "tokens(password(prod)): •••"),
        ("비밀번호토큰: 12", "비밀번호토큰: •••"),
        ("비밀번호(토큰: 12)", "비밀번호(토큰: •••"),
        ("비밀번호(토큰) 입력: ab", "비밀번호(토큰) 입력: •••"),
        ("secret(tokens): 12", "secret(tokens): •••"),
        ("\"max_tokens\": \"ab\", a", "\"max_tokens\": \"ab\", a"),
        ("토큰: \"12\"", "토큰: •••"),
        ("tool -storepass=ab x", "tool -storepass=•••"),
        ("tool --token::ab x", "tool --token:•••"),
        ("--token[0]::ab", "--token[0]:•••"),
        ("\"--token\"::ab", "\"--token\":•••"),
        ("a(--token)::ab", "a(--token):•••"),
        ("token(--key)::ab", "token(--key):•••"),
        ("--token(secret)::ab", "--token(secret):•••"),
        ("password=ab\t \nab", "password=•••\t \nab"),
        ("token[0]::ab", "token[0]::ab"),
        ("--tokens 12 token=ab", "--tokens 12 token=•••"),
        ("토큰: \"12' ab", "토큰: •••"),
        ("password uses tokens: 12", "password uses tokens: •••"),
        ("`pwd=ab`", "`pwd=•••"),
        ("$(pwd=ab) $(pwd): b", "$(pwd=•••"),
        (
            "\u{1107}\u{1175}\u{1106}\u{1175}\u{11af}\u{1107}\u{1165}\u{11ab}\u{1112}\u{1169}: ab",
            "\u{1107}\u{1175}\u{1106}\u{1175}\u{11af}\u{1107}\u{1165}\u{11ab}\u{1112}\u{1169}: •••",
        ),
        ("password_tokens: 12", "password_tokens: •••"),
        ("비밀번호 확인=//ab", "비밀번호 확인=•••"),
        ("토큰２: 4096", "토큰２: 4096"),
        ("max_tokens_: 4096", "max_tokens_: 4096"),
        ("－－ｓｔｏｒｅｐａｓｓ ab", "－－ｓｔｏｒｅｐａｓｓ •••"),
        ("Bearer abcdefghijkl… 줄임 …", "Bearer •••… 줄임 …"),
        ("－－ｔｏｋｅｎ ab", "－－ｔｏｋｅｎ •••"),
    ] {
        assert_eq!(mask_text(line), shown);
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
        "git commit -m 'feat(auth): 로그인을 더한다'",
        "docker run -v \"$PWD\":/src -v $PWD:/a b",
        "echo '- run: a' '- token' c",
        "tool --max-tokens 4096 --max_tokens=4,096 x",
        "tokendex --once: a",
        "sh -c 'tool --max-tokens 12 x' password for me: a",
        "sh -c 'curl -u me:ab'",
        "sh -c 'tool --db.key=ab'",
        "echo ab | login",
        "login <<< ab",
        "grep -rn 'token' src | sort -u",
    ] {
        assert_eq!(mask(command), command);
    }
}

fn split_token() -> String {
    format!("github_pat_{}_abcdefghijklmnopqrst", "Aa1".repeat(14))
}

fn private_key(body: &str) -> String {
    let [begins, ends] = ["BEGIN", "END"].map(|edge| format!("-----{edge} PRIVATE KEY-----"));
    format!("{begins}\n{body}\n{ends}")
}

fn check_cuts(text: &str) {
    let whole = mask_text(text);
    for n in 0..=text.len() {
        let part = mask_text(kestrel_agent::prefix(text, n));
        check_secrets(text, &whole, &part, n);
        if !text.contains(KEY_BEGINS) && !text.contains(KEY_ENDS) {
            check_start(&whole, &part, n);
        }
    }
}

fn check_secrets(text: &str, whole: &str, part: &str, n: usize) {
    for word in [
        "uvwx5678yzab",
        "correcthorse",
        "secretOne",
        "abcd1234efgh",
        "9f8e7d6c5b4a",
        "hunter2hunter2",
        "abc.def.ghi-jkl",
        "dXNlcjpwYXNz",
        "ghp_0123456789abcdef",
        "me:abc",
        "aB3aB3aB3aB3",
        "me:a,b;c",
        "abcdefghijklmnopqrst",
        "correct horse",
        "horse battery",
        "c:d",
        "aB,cd;efgh",
        "theme=dark",
        "MIIabc",
    ] {
        if text.contains(word) && !whole.contains(word) {
            assert!(!part.contains(word), "{n} {word} {text:?} {part:?}");
        }
    }
    assert!(!shows_a_key(part), "{n} {text:?} {part:?}");
}

fn check_start(whole: &str, part: &str, n: usize) {
    assert!(whole.starts_with(part.trim_end()), "{n} {whole:?} {part:?}");
}

#[test]
fn only_visible_whitespace_separates_words() {
    for gap in [
        "\u{b}",
        "\u{c}",
        "\u{85}",
        "\u{1b}]title with spaces\u{7}",
        "\u{1b}[ 1m",
    ] {
        let text = format!("앞 https://me:abc{gap}@host 끝");
        assert_eq!(mask_text(&text), "앞 https://•••@host 끝");
        check_cuts(&text);
    }
}

#[test]
fn random_writing_masks_the_same_at_every_cut() {
    let joined = "Bearerghp_0123456789abcdef\u{2003}";
    assert_eq!(mask_text(joined), "•••\u{2003}");
    check_cuts(joined);
    let fragments = [
        concat!("-----BEGIN ", "PRIVATE KEY-----"),
        BODY[0],
        BODY[1],
        ENDS,
        "https://",
        "@",
        ":",
        ",",
        ";",
        "=",
        "\"",
        "'",
        "Bearer",
        "Authorization:",
        "password",
        "API_TOKEN",
        "ghp_0123456789abcdef",
        "aB3aB3aB3aB3aB3aB3aB3aB3aB3aB3aB3aB3aB3aB3",
        "한글",
        " ",
        " ",
        "\n",
        "\t",
        "\u{2003}",
    ];
    let mut rng = kestrel_base::rng::Rng::from_seed(713);
    for _ in 0..256 {
        let text: String = (0..14)
            .filter_map(|_| rng.pick(&fragments))
            .copied()
            .collect();
        check_cuts(&text);
    }
}

#[test]
fn nothing_after_a_secret_name_is_shown() {
    let befores = [
        "",
        "",
        " ",
        "\"",
        "'",
        "`",
        "{",
        "\\\"",
        "x='",
        "**",
        "> ",
        "key=1,",
        "글 ",
        "a::",
        "+",
        "password: '",
        "Cookie: ",
        "token=",
        "tokens: 12, ",
        "수(",
        "- ",
    ];
    let names = [
        "password",
        "API_KEY",
        "API-KEY",
        "apiKey",
        "APIKey",
        "DB_PASS",
        "x-api-key",
        "_auth",
        "Cookie",
        "비밀번호",
        "API 키",
        "API key",
        "pass phrase",
        "토큰",
        "DB암호",
        "authToken",
        "token_2",
        "TOKEN2_VALUE",
        "SSHKey",
        "signingKey",
        "dbPwd",
        "pw",
        "Set-Cookie",
        "ToKeN",
        "API2_KEY_ID",
        "config[\"password\"]",
    ];
    let told = [
        "password for me",
        "새 비밀번호는 [a](b) c",
        "**Password** for me",
        "비밀 번호 확인",
        "비밀번호(6자) 입력",
    ];
    let joins = [
        "",
        "",
        " ",
        "\"",
        "`",
        "\\\"",
        "\"]",
        "**",
        "?",
        " +",
        " !",
        "\t",
        ")",
        "')} ",
        " <",
        ",",
        "(a, b 2)",
        " (운영) ",
        "[0]",
        " (a (b [c]) d)",
        " {a: b}",
        "（운영）",
    ];
    let signs = [
        "=", "==", ":=", "=>", " = ", ":", ": ", " := ", ":\t", "::=", ":: ", "＝", "： ", "=~ ",
    ];
    let values = [
        "\"",
        "\"\"",
        "'",
        "''",
        "`",
        "\\\"",
        "\"\"\"",
        "=",
        "::",
        "***1",
        "a",
        "String123",
        "hunter2",
        "correct",
        " ",
        " = ",
        ": ",
        ";",
        "; ",
        ",",
        "(",
        ")",
        "<",
        ">",
        "{",
        "}",
        "[",
        "]",
        "|",
        "\\",
        "None",
        "basic ",
        "x1",
        "키",
        "•••",
        "**",
        "/",
        "@",
        "-",
        "\t",
    ];
    let mut rng = kestrel_base::rng::Rng::from_seed(829);
    for _ in 0..60_000 {
        let is_told = rng.chance(1, 5);
        let mut pick = |from: &[&'static str]| *rng.pick(from).unwrap();
        let name = pick(if is_told { &told } else { &names });
        let head = [pick(&befores), pick(&befores), name, pick(&joins)].concat();
        let start = [&*head, pick(&signs)].concat();
        let line = (0..5).fold(start, |line, _| line + pick(&values));
        let after = line.strip_prefix(&*head).unwrap();
        let after = after.trim_start().strip_prefix(is_sign).unwrap();
        let hidden = after.trim_start().len();
        if hidden == 0 || is_told && after.starts_with("//") {
            continue;
        }
        let masked = mask_text(&line);
        let shown = masked.trim_end().strip_suffix(HIDDEN).unwrap_or(&line);
        let left = line.strip_prefix(shown).map(str::len);
        assert!(left >= Some(hidden), "{line} → {masked}");
    }
}

#[test]
fn a_value_in_a_command_is_hidden_with_its_whole_word() {
    let names = [
        "password",
        "API_KEY",
        "x-api-key",
        "비밀번호",
        "authToken",
        "Cookie",
    ];
    let values = [
        "'correct horse'",
        "\"correct horse\"",
        "\"correct 'x' horse\"",
        "\"correct \\\" horse\"",
        "correct\\ horse",
        "'correct'\" horse\"",
        "\"\"correct\"\"horse",
        "correct:horse=x",
        "'correct;horse|x'",
    ];
    let wholes = [
        "'{\"N\":\"correct horse\"}'",
        "\"N: correct horse\"",
        "N=\"correct horse\"",
    ];
    let ends = ["", " | tee 끝", "; echo 끝", " && echo 끝"];
    for name in names {
        for end in ends {
            let check = |command: String, split: bool| {
                let command = format!("echo 앞 {command}{end}");
                let shown = mask_command(&command);
                assert!(
                    !shown.contains("correct") && !shown.contains("horse"),
                    "{shown}"
                );
                assert!(
                    shown.starts_with("echo 앞 ")
                        && shown.ends_with(if split { HIDDEN } else { end }),
                    "{shown}"
                );
            };
            for value in values {
                for sign in ["=", ":", " = ", ": ", " : ", "= "] {
                    check(format!("{name}{sign}{value}"), sign.ends_with(' '));
                }
                check(format!("--{name} {value}"), false);
                check(format!("--{name}={value} -v"), false);
            }
            for whole in wholes {
                check(whole.replace('N', name), false);
            }
        }
    }
}

#[test]
fn uncertainty_lasts_to_the_end() {
    let command = "echo 'a\nb' && curl -u 'me:a b' c\nB";
    let shown = "echo 'a\nb' && curl -u 'me:•••";
    for before in [
        "",
        "x=it\\'s\n",
        "x='a\\'\n",
        "x=$'a\\'b'\n",
        "x=\"a\\\"b'\"\n",
        "x=\"a(b\"\n",
        "x=\"$(echo \")'\")\"\n",
        "(echo a; echo \"$(b)\")\n",
        "x=1 # it's\n",
        "x=\"$(y # )'\n)\" && ",
        "x=\"$(y # )\nz '\"')\" && ",
        "x='a\n# b' \"$(c \"d\ne\")\" && ",
        "x=a#\"b\nc\"\n",
        "x='a\n# b'\n",
        "x=\"$((1<<2))\n2\" && ",
        "x=\"$(cat <<E\nit's\nE\n)\" && ",
        "x=$((1<<2))\n",
        "x <<< it\n",
        "cat <<'E' > f\nit's\nE\n",
        "cat << \"E\"\nit's\nE\n",
        "cat <<-A\nit's\n\tA\n",
        "cat <<A <<B\nit's\nA\n\"\nB\n",
        "cat <<A\n\"\nA\ncat <<B\n",
    ] {
        assert_eq!(
            mask_command(&format!("{before}{command}")),
            format!("{before}{shown}")
        );
    }
}

#[test]
fn no_rule_shows_what_another_hides() {
    let plain = [
        "Zq7aB",
        "Zq7:Zq7",
        "=Zq7",
        "Zq7,x=Zq7",
        "\"\"Zq7",
        "Zq7\\ Zq7",
    ];
    let spaced = [
        "'Zq7 Zq7'",
        "\"Zq7 \\\" Zq7\"",
        "$'Zq7\\' Zq7'",
        "\"Zq7\nZq7\"",
    ];
    let bare = [
        "--password V",
        "--password=V",
        "-key V",
        "token=V",
        "TOKENS[0]=V",
        "API-KEY=V",
        "-u me:V",
        "-ume:V",
        "--user=me:V",
        "Bearer V",
        "--token basic V",
        "password: V;",
        "password = x V;",
        "password := V;",
        "TOKENS=(x V);",
        "'Cookie:' V",
        "sh -c 'TOKEN=\"Zq7\nZq7\"'",
        "cat <<E\nit's\nE\nX=$(echo TOKEN=V)",
        "TOKEN=\"$(printf \"%s\" V)\nZq7\"",
        "X=\"$(run --password V)\"",
        "X=\"$(curl -u me:V x)\"",
        "https://me:Zq7@host/",
    ];
    let inner = [
        "--password Zq7",
        "token=Zq7",
        "Cookie: Zq7",
        "Password for me: Zq7",
        "{\\\"api_key\\\": \\\"Zq7\\\"}",
        "https://me:Zq7@host/",
        "API 키 [a](b): Zq7",
    ];
    let firsts = [
        "",
        "",
        "echo \"a\nb\" && ",
        "echo 'a\n b' | ",
        "cat <<E\nit's\nE\n",
        "x \\\n ",
    ];
    let mut rng = kestrel_base::rng::Rng::from_seed(907);
    for _ in 0..40_000 {
        let mut pick = |from: &[&'static str]| *rng.pick(from).unwrap();
        let mut line = pick(&firsts).to_owned();
        for _ in 0..4 {
            let is_plain = pick(&["", "a"]).is_empty();
            let value = pick(if is_plain { &plain } else { &spaced });
            line += &match pick(&["bare", "bare", "user", "inner"]) {
                "bare" => pick(&bare).replace('V', value),
                "user" => format!("-u 'me:Zq7{}{}'", pick(&[" ", ",", ":", ""]), pick(&inner)),
                _ => format!(
                    "\"{}{}{}\"",
                    pick(&inner),
                    pick(&[" ", ",", "; ", "="]),
                    pick(&inner)
                ),
            };
            line += pick(&[" ", " ", " x ", "; ", " | ", " && ", "\n"]);
        }
        let shown = mask_command(&line);
        assert!(!shown.contains("Zq7"), "{line} → {shown}");
    }
}

fn writing_cases(mut check: impl FnMut(&str, &str)) {
    let long = "aB3".repeat(14);
    let [first, last] = BODY;
    let key = &format!("앞\n{}\n뒤", private_key(&BODY.join("\n")));
    let inline = private_key("MIIabc").replace('\n', "\\n");
    let begins = ENDS.replace("END", "BEGIN");
    for (text, shown) in [
        ("DB_PASSWORD=correcthorse", "DB_PASSWORD=•••"),
        ("+export API_TOKEN='secretOne b c'", "+export API_TOKEN=•••"),
        ("  \"api_key\": \"abcd1234efgh\",", "  \"api_key\": •••"),
        ("client_secret: 9f8e7d6c5b4a", "client_secret: •••"),
        ("password: correct horse battery", "password: •••"),
        ("password=\"\"hunter2hunter2\"\"", "password=•••"),
        ("password: String123 = \"hunter2hunter2\"", "password: •••"),
        ("Cookie: \"first\"; sid=hunter2hunter2", "Cookie: •••"),
        ("API-KEY=ab", "API-KEY=•••"),
        ("(db.password=aB,cd;efgh) x", "(db.password=•••"),
        ("\"password\" => 'correct horse',", "\"password\" =•••"),
        (
            "environ[\"API_KEY\"] = \"a b\"",
            "environ[\"API_KEY\"] = •••",
        ),
        (
            "\"{\\\"password\\\": \\\"correct horse\\\"}\"",
            "\"{\\\"password\\\": •••",
        ),
        ("user=me password=ab x=1", "user=me password=•••"),
        ("a: b: secret=ab", "a: b: secret=•••"),
        ("**Password:** hunter2hunter2", "**Password:•••"),
        (
            "비밀번호(password): 'a b' 입니다",
            "비밀번호(password): •••",
        ),
        ("비밀번호： ab", "비밀번호： •••"),
        ("비밀번호 값: ab", "비밀번호 값: •••"),
        ("새 비번 안내: ab", "새 비번 안내: •••"),
        ("password for me: a token: b", "password for me: •••"),
        ("API 키 (운영, 2번): ab", "API 키 (운영, 2번): •••"),
        (
            "Your password at https://a.b/c is: ab",
            "Your password at https://a.b/c is: •••",
        ),
        (
            "the password is generated for root@localhost: ab",
            "the password is generated for root@localhost: •••",
        ),
        (
            "+ tool --max-tokens 12 --password ab x",
            "+ tool --max-tokens 12 --password •••",
        ),
        ("`tool --api-key  ab`를 썼다", "`tool --api-key  •••"),
        ("토큰＝ab ", "토큰＝••• "),
        ("API 키 = ab", "API 키 = •••"),
        ("pass code: ab", "pass code: •••"),
        ("환경변수API_KEY=abc", "환경변수API_KEY=•••"),
        ("token_2 = ab", "token_2 = •••"),
        ("a_key_2 = ab", "a_key_2 = •••"),
        ("auth_token: 123456", "auth_token: •••"),
        ("userPw: ab", "userPw: •••"),
        ("pwd=ab DB_PWD=ab", "pwd=•••"),
        ("DB_PWD=ab", "DB_PWD=•••"),
        ("_auth=dXNlcjpwYXNz", "_auth=•••"),
        ("a_key=ab", "a_key=•••"),
        ("dbPass=ab", "dbPass=•••"),
        (
            "< set-cookie: a=b; theme=dark; Path=/ ",
            "< set-cookie: ••• ",
        ),
        (
            "Authorization: Bearer abc.def.ghi-jkl",
            "Authorization: •••",
        ),
        ("tokens: 12, password=ab", "tokens: 12, password=•••"),
        ("토큰: 12ab", "토큰: •••"),
        ("secret_tokens: 12.", "secret_tokens: 12."),
        ("token_secret: 12", "token_secret: •••"),
        ("token :: ab", "token :•••"),
        ("PASSWORD=::", "PASSWORD=•••"),
        ("tool --password ===", "tool --password •••"),
        ("tool --password : ", "tool --password ••• "),
        ("tokens=***123", "tokens=•••"),
        ("tokens == 12", "tokens =•••"),
        ("ToKeN=ab", "ToKeN=•••"),
        ("API2_KEY_ID=ab", "API2_KEY_ID=•••"),
        ("API2 key 3: ab", "API2 key 3: ab"),
        ("API2 key3: ab", "API2 key3: •••"),
        ("API 키(운영(서울)): ab", "API 키(운영(서울)): •••"),
        ("API 키 [운영] {2}: ab", "API 키 [운영] {2}: •••"),
        ("API 키（운영）: ab", "API 키（운영）: •••"),
        ("secrets[0][1] = ab", "secrets[0][1] = •••"),
        ("token((a)) = ab", "token((a)) = •••"),
        ("password <= ab", "password <= •••"),
        ("**Password** for me: ab", "**Password** for me: •••"),
        ("비밀 번호 확인: ab", "비밀 번호 확인: •••"),
        ("비밀번호(6자) 입력: ab", "비밀번호(6자) 입력: •••"),
        ("token::\"ab\" password::7a", "token:•••"),
        (&format!("앞 {first}/_ghp_abcdefghijklmnop 끝"), "앞 ••• 끝"),
        ("Bearer  uvwx5678yzab 끝", "Bearer  ••• 끝"),
        (
            "a['b'][Bearer uvwx5678yzab x;basic uvwx5678yzab",
            "a['b'][Bearer ••• x;basic •••",
        ),
        ("--bearer uvwx5678yzab", "--bearer •••"),
        ("--basic uvwx5678yzab", "--basic •••"),
        ("--oauth2-bearer=ab", "--oauth2-bearer=•••"),
        ("Bearer 한글한글", "Bearer 한글한글"),
        ("보냄 ghp_0123456789abcdef 끝", "보냄 ••• 끝"),
        ("xgithub_pat_123456789 xAKIA01234567", "••• •••"),
        ("https://me:abc@example.com/a", "https://•••@example.com/a"),
        ("https://me:a@b@host/", "https://•••@host/"),
        (&format!("a {long}\nb"), "a •••\nb"),
        ("앞 https://me:a,b;c@host 끝", "앞 https://•••@host 끝"),
        (
            "https://a:b@one/,https://c:d@two/ 끝",
            "https://•••@one/,https://•••@two/ 끝",
        ),
        (&format!("앞 {} 끝", split_token()), "앞 ••• 끝"),
        (
            &format!("앞\n{}\n뒤", private_key("MIIabc\ndef")),
            "앞\n•••\n뒤",
        ),
        (key, "앞\n•••\n뒤"),
        (&format!("앞\r{first}\r{last}\r{ENDS}\r뒤"), "앞\n•••\n뒤"),
        (&format!("id: {first} {ENDS} 뒤"), "••• 뒤"),
        (&format!("+ {first}\n12:{last}="), "+ •••\n12:•••="),
        (&format!("{{\"a\":\"{inline}\"}}"), "{\"a\":\"•••\"}"),
        (&format!("-{}", private_key("-MIIabc")), "-•••"),
        (
            &format!("{}\n앞: 1\npassword: ab\n뒤", private_key("MIIabc")),
            "•••\n앞: 1\npassword: •••\n뒤",
        ),
        (
            &format!("a ghp_abcdef{} b", private_key("MIIabc")),
            "a ••• b",
        ),
        (&format!("a {inline} b {ENDS} c"), "a ••• c"),
        (&format!("a {begins} b {inline} c"), "a ••• c"),
    ] {
        check(text, shown);
    }
}

#[test]
fn secrets_are_hidden_wherever_writing_puts_them() {
    writing_cases(|text, shown| {
        assert_eq!(mask_text(text), shown);
        check_cuts(text);
    });
}

#[test]
fn screen_masks_the_same_at_every_cut() {
    use kestrel_proto::MAX_WRITING;
    let mark = SHORTENED;
    writing_cases(|text, _| {
        for start in std::iter::once(0).chain(text.match_indices('\n').map(|(at, _)| at + 1)) {
            let (before, rest) = text.split_at(start);
            let (line, after) = rest.split_at(rest.find('\n').unwrap_or(rest.len()));
            for at in 0..=line.len() {
                let pad = "!".repeat(MAX_WRITING - mark.len() - at - 1);
                let input = format!("{before}{pad} {line} {}{after}", "y".repeat(80));
                let mut screen = Screen::default();
                for chunk in input.as_bytes().chunks(8192) {
                    screen.put(chunk);
                }
                let output = screen.rest();
                let masked = mask_text(&output);
                check_secrets(text, &mask_text(&input), &masked, at);
                if !text.contains(KEY_BEGINS) && !text.contains(KEY_ENDS) {
                    let part = masked
                        .strip_prefix(&format!("{}{pad} ", mask_text(before)))
                        .unwrap();
                    let part = part.strip_suffix(&*mask_text(after)).unwrap();
                    check_start(&mask_text(line), part.strip_suffix(mark).unwrap(), at);
                }
            }
        }
    });
}

#[test]
fn agy_masks_secrets_at_the_answer_limit() {
    use kestrel_agent::{Acp, Adapter, Heard, Verdict};
    use kestrel_proto::Act;
    writing_cases(|text, _| {
        let whole = mask_text(text);
        for at in 0..=text.len() {
            let mut acp = Acp::new(7, None);
            acp.say("해", 0);
            let pad = " ".repeat((1 << 20) - "\n… 줄임 …".len() - at - 1);
            let input = format!("{pad}\n{text}\n{}", "x".repeat(80));
            let message = format!(
                r#"{{"method":"session/update","params":{{"update":{{"sessionUpdate":"agent_message_chunk","content":{{"text":{input:?}}}}}}}}}"#
            );
            let mut hear = |line: &str| {
                let value = kestrel_json::parse(line.as_bytes()).unwrap();
                acp.hear(&value, 1, &|_| Verdict::Pass).unwrap()
            };
            assert!(hear(&message).is_empty());
            let heard = hear(r#"{"id":5,"result":{"stopReason":"end_turn"}}"#);
            let Heard::Act(Act::Said(part)) = &heard[0] else {
                panic!()
            };
            check_secrets(text, &whole, &mask_text(part), at);
        }
    });
}

#[test]
fn a_known_token_is_hidden_whatever_surrounds_it() {
    let token = split_token();
    let fragments = [
        BODY[0],
        "https://",
        "@",
        "/",
        "=",
        ":",
        "\"",
        "\\",
        "-",
        "_",
        "+",
        "password",
        "Aa1Aa1Aa1Aa1",
        "한글",
    ];
    let mut rng = kestrel_base::rng::Rng::from_seed(41);
    for _ in 0..4_000 {
        let mut side = || -> String {
            let few = (0..4).filter_map(|_| rng.pick(&fragments));
            few.copied().collect()
        };
        let text = format!("앞 {}{token}{} 뒤", side(), side());
        for shown in [mask_text(&text), mask_command(&text)] {
            assert!(!shown.contains("abcdefghijklmnopqrst"), "{text} {shown}");
            assert!(!shown.contains(&"Aa1".repeat(13)), "{text} {shown}");
            assert!(shown.starts_with("앞 "), "{text} {shown}");
        }
    }
}

fn check_speed(piece: &str, line: &str) {
    let since = std::time::Instant::now();
    mask_text(line);
    for end in ["", "'."] {
        mask_command(&[line, end].concat());
    }
    let limit = Duration::from_secs(3);
    let name = format!("masking {piece:?}");
    assert!(is_within(&name, since.elapsed(), limit));
}

#[test]
fn a_long_line_is_masked_in_one_pass() {
    let size = 1 << 20;
    for piece in [
        "=", ":", "= ", "\"", "\\", "token:", "token=", "token=(", "token: ", "://", "@", "a=\"b",
        "Aa1/", "bearer ", "://a@",
    ] {
        check_speed(piece, &piece.repeat(size / piece.len()));
    }
    for (piece, end) in [
        ("cookie:", " "),
        ("'cookie:", " "),
        ("token=ab,", ")"),
        ("token=\"a", "\\"),
        ("token=", "\""),
        ("a://", "@"),
        ("a", " "),
        ("a", "("),
        ("$(-u \"", " "),
        ("$(-u ", "\""),
        ("$(-u;", " "),
        ("-u >a ", " "),
    ] {
        let half = size / 2;
        let line = piece.repeat(half / piece.len()) + &end.repeat(half);
        check_speed(piece, &line);
    }
    let many = size / 8;
    let nested = ["a", "(", ")=1 "].map(|piece| piece.repeat(many));
    check_speed(
        "nested",
        &[&*nested[0], "tokens", &nested[1], &nested[2]].concat(),
    );
    for (piece, end) in [
        ("<<a ", "\na"),
        ("A_KEY='", "\nA_KEY='"),
        ("A_KEY=\"", "\nA_KEY='\\\""),
        ("$(\"", "\nx \\\n"),
    ] {
        let half = size / 2;
        let lines = piece.repeat(half / piece.len()) + &end.repeat(half / end.len());
        check_speed(piece, &lines);
    }
}

#[test]
fn a_key_goes_on_into_the_next_writing() {
    let [begins, ends] = ["BEGIN", "END"].map(|edge| format!("-----{edge} PRIVATE KEY-----"));
    let shown = |pieces: &[&str]| -> Vec<String> {
        let mut within = false;
        let shown = pieces.iter().map(|piece| mask_next(piece, &mut within));
        shown.collect()
    };
    assert_eq!(
        shown(&[&begins, "MIIabc", "", &ends, "MIIabc"]),
        ["•••", "•••", "", "•••", "MIIabc"]
    );
    assert_eq!(
        shown(&[
            &format!("앞\n{begins}\nMII"),
            &format!("abc\n\ndef\n{ends}\n뒤")
        ]),
        ["앞\n•••", "•••\n뒤"]
    );
    assert_eq!(
        shown(&[&begins, "MIIabc\n이어서 합니다\nMIIabc", "MIIabc"]),
        ["•••", "•••\n이어서 합니다\nMIIabc", "MIIabc"]
    );
    assert_eq!(
        shown(&[&begins, &format!("{ends}\n{begins}"), "MIIabc", "글"]),
        ["•••", "•••\n•••", "•••", "글"]
    );
    let notes = "Proc-Type: 4,ENCRYPTED\nDEK-Info: AES-256-CBC,0123";
    assert_eq!(
        shown(&[&begins, &format!("{notes}\n\nMIIabc"), "def", &ends, "글"]),
        ["•••", "•••", "•••", "•••", "글"]
    );
    assert_eq!(
        shown(&[&begins, "Version: 1\n\nMIIabc\n글: 1", "MIIabc"]),
        ["•••", "•••\n글: 1", "MIIabc"]
    );
    assert_eq!(
        shown(&[&begins, &format!("Comment: a{ends} 뒤\n글"), "MIIabc"]),
        ["•••", "••• 뒤\n글", "MIIabc"]
    );
    assert_eq!(
        shown(&[&begins, &format!("Hash: a{begins}\nabc"), "def", "글"]),
        ["•••", "Hash: a•••", "•••", "글"]
    );
    for (next, left) in [
        ("abc\n\n글 a", "•••\n글 a"),
        ("abc\n \n글 a", "•••\n글 a"),
        ("\n\n글 a", "•••\n글 a"),
        ("\n글 a", "\n글 a"),
        ("\n", "•••"),
    ] {
        assert_eq!(shown(&[&begins, next]), ["•••", left], "{next:?}");
    }
    for line in ["TOKEN=abc", "Comment: password=abc"] {
        assert_eq!(
            shown(&[&begins, &format!("{line}\n{ends} xyz\n글")]),
            ["•••", "•••\n글"]
        );
        assert_eq!(
            shown(&[&begins, &format!("{line}\nMII\nTOKEN=a b")]),
            ["•••", "•••\nTOKEN=•••"]
        );
    }
    assert_eq!(shown(&["MIIabc", "글"]), ["MIIabc", "글"]);
    let cut = format!("MIIabc{SHORTENED}");
    assert_eq!(
        shown(&[&begins, &cut, SHORTENED, "def==", "글"]),
        ["•••", "•••", "•••", "•••", "글"]
    );
    assert_eq!(mask_text(&format!("앞\n{cut}\n{ends}")), "앞\n•••");
    let other = "MIIabc\n-----END PUBLIC KEY-----\n글";
    let kept = "•••\n-----END PUBLIC KEY-----\n글";
    assert_eq!(shown(&[&begins, other, "MIIabc"]), ["•••", kept, "MIIabc"]);
}

#[test]
fn a_key_in_pieces_is_hidden_piece_by_piece() {
    let key = private_key("MIIabc\ndef");
    let (begins, rest) = key.split_at(key.find("abc").unwrap());
    let mut within = false;
    assert_eq!(mask_lines(&format!("앞\n{begins}"), &mut within), "앞\n•••");
    assert_eq!(mask_lines("9f8e", &mut within), "");
    assert!(within);
    assert_eq!(mask_lines(&format!("{rest}\n뒤"), &mut within), "뒤");
    assert!(!within);
    within = true;
    let joined = format!("{rest} {}", private_key(""));
    let (ends, _) = joined.rsplit_once("\n").unwrap();
    assert_eq!(mask_lines(ends, &mut within), " •••");
    assert!(within);
    let tail = format!("가 나\nabc+/\n{rest}\n뒤");
    assert_eq!(mask_text(&tail), "가 나\n•••\n뒤");
}

#[test]
fn a_key_line_is_hidden_in_any_piece() {
    let [first, last] = BODY;
    let words = "word".repeat(30);
    for text in [
        private_key(&BODY.join("\n")),
        format!("{first}\n{last}\n{ENDS}"),
        format!("  \"key\": \"{first}\\n{last}\\n{ENDS}\","),
        format!("{words}{first}/{words}\n-{last}==\n"),
    ] {
        for (at, _) in text.match_indices('\n').chain([(text.len() - 1, "")]) {
            let (left, right) = text.split_at(at + 1);
            let (mut screen, mut within) = (Screen::default(), false);
            for part in [left, right] {
                screen.put(part.as_bytes());
                let shown = mask_lines(&screen.take(), &mut within);
                assert!(!shows_a_key(&shown), "{at} {shown}");
            }
            let shown = mask_lines(&screen.rest(), &mut within);
            assert!(!shows_a_key(&shown), "{at} {shown}");
        }
    }
}

#[test]
fn almost_every_line_of_a_key_is_hidden_by_itself() {
    let letters: Vec<_> = ('a'..='z').chain('A'..='Z').chain('0'..='9').collect();
    let letters: Vec<_> = letters.into_iter().chain(['+', '/']).collect();
    let mut rng = kestrel_base::rng::Rng::from_seed(29);
    let mut line = || -> String { (0..64).filter_map(|_| rng.pick(&letters)).collect() };
    let shown = (0..20_000).filter(|_| mask_text(&line()) != HIDDEN);
    assert!(shown.count() < 3);
}

#[test]
fn ordinary_writing_and_code_are_kept() {
    for text in [
        "MAX_TOKENS=4096",
        "total_tokens: 1234567890",
        "tokens: 12345.678",
        "토큰: 12,345개",
        "**토큰:** 1.2만",
        "Tokens: 27.5k sent, 3 received",
        "tool --tokens 4096 a",
        "{\"max_tokens\":4096}",
        "use crate::token::TokenDigest;",
        "TOKEN::Kind::Word, tokens::{A, B}, token::*, token::<T>, 토큰::종류",
        "tokenizer = load(a), tokendex: 시험 92개",
        "token은 a: b",
        "tokens: 12 = a + b",
        "API: 키: ab",
        "password is ab",
        "password -> ab",
        "비밀번호는 ab입니다",
        "set(\"password\", \"ab\")",
        "[\"--password\", \"ab\"]",
        "config set token ab",
        "password.value: ab",
        "password/prod: ab",
        "토큰은: ab",
        "token::abc",
        "password rules live in auth::Rule",
        "feat(auth): 로그인을 더한다",
        "PASS: 시험 12개, pass: 12, key: value",
        "monkey=correcthorsebattery",
        "암호화: aes256gcm",
        "Primary key: id1234567",
        "[키: abcd1234](키)",
        "API 키 값: ab, 토큰(a) b: c, secret 값: ab",
        "`--password`, `--token` 선택",
        "-----BEGIN PUBLIC KEY-----\nMIIBIjAN\n-----END PUBLIC KEY-----",
        "비밀번호는 ab다. password (ab) `ab`",
        "src/password.rs:12:5: error: a = b",
        "test auth::password::tests::hash: ok",
        "fn is_password(text: &str) -> bool {",
        "토큰(입력): 1,234, tokens[0]: 12",
        "password",
        "password:",
        "password = ",
        "API, 키 하나: ab",
        "https://@host/a",
        "key: value\n\n\t들여쓰기  두 칸 ",
        "\n앞이 빈 글",
        "https://@host/a, token=\u{3000}",
        "commit 0123456789abcdef0123456789abcdef01234567",
        "tree 4b825dc642cb6eb9a060e54bf8d69288fbee4904",
        "Bearer of news",
        "task-0123456789abcdef longwordghp_123",
        "12:30 https://example.com/a?b=c",
        "| a | b |\n|---|---|",
        "/홈/me/Projects/MyApp2/Sources/ViewModels/HomeViewModel.swift",
        "com/example/app/service/impl/UserAccountServiceImplTest2.java",
        "Library/Frameworks/HTTPKit/Sources/URLSession/JSONCoder2",
        ".git/objects/01/23456789abcdef0123456789abcdef01234567",
        "Library/Caches/AppStore/Logs/20261224101530123456789",
    ] {
        assert_eq!(mask_text(text), text);
    }
}

#[test]
fn code_that_names_a_secret_loses_the_rest_of_its_line() {
    for (code, shown) in [
        ("let token = parse(input)?;", "let token = •••"),
        ("fn mask(token: &str) -> String {", "fn mask(token: •••"),
        ("password=None", "password=•••"),
        ("the password: required", "the password: •••"),
        ("token::", "token:•••"),
        (
            "fn is_password(text: &str) -> bool { a: b }",
            "fn is_password(text: &str) -> bool { a: •••",
        ),
    ] {
        assert_eq!(mask_text(code), shown);
    }
}

#[test]
fn output_loses_its_colours_and_a_command_loses_nothing() {
    let coloured =
        "\u{1b}[1;32mok\u{1b}[0m \u{1b}]8;;http://a\u{7}글\u{1b}]8;;\u{1b}\\\r\n반\r온\u{7}";
    assert_eq!(mask_text(coloured), "ok 글\n반\n온␇");
    assert_eq!(mask_text("끝\u{1b}["), "끝");
    let command = "echo \u{1b}[2J\nTOKEN=abc make\r";
    assert_eq!(mask_command(command), "echo ␛[2J\nTOKEN=••• make␍");
}

#[test]
#[ignore]
fn fuzz_mask() {
    let key = private_key("abc");
    let seeds: [&[u8]; 4] = [
        "export A_TOKEN='x' \u{1b}[31m가\u{1b}]0;b\u{7}".as_bytes(),
        key.as_bytes(),
        b"Authorization: Bearer abcdefghijklmnop, \"api_key\": \"a1b2c3d4e5\"",
        b"https://me:pw@h/?token=a1b2c3d4 sk-ant-0123456789",
    ];
    kestrel_base::fuzz::run("mask", &seeds, |bytes| {
        let text = String::from_utf8_lossy(bytes);
        for masked in [mask_text(&text), mask_command(&text)] {
            let control = |c: char| c < ' ' && !matches!(c, '\n' | '\t');
            assert!(!masked.contains(control));
        }
        Ok(())
    })
    .unwrap();
}

#[test]
fn a_masked_command_never_outgrows_its_limit() {
    let many = "TOKEN=a ".repeat(MAX_COMMAND / 8);
    let last = format!("echo {:a<1$} --token x", "", MAX_COMMAND - 15);
    assert_eq!(last.len(), MAX_COMMAND);
    for command in [many, last] {
        let shown = mask(&command);
        assert!(shown.len() <= MAX_COMMAND && !shown.contains("=a"));
        assert!(shown.ends_with(HIDDEN));
        assert_eq!(kestrel_proto::clean_command(&shown), Some(shown.as_str()));
    }
}
