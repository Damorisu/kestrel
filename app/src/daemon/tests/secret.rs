use super::*;
use crate::daemon::{git::Git, secret::judge};
use kestrel_agent::{Look, Verdict};
use kestrel_proto::{Deed, Provider};

const FILES: [&str; 16] = [
    ".env",
    ".env.example",
    ".hidden/a.txt",
    "README.md",
    "app/Cargo.toml",
    "app/main.rs",
    "certs/README.md",
    "certs/server.pem",
    "config/.npmrc",
    "config/app.toml",
    "node_modules/x/.npmrc",
    "plain/a.txt",
    "plain/b.txt",
    "plain/deep/c.txt",
    "plain/package.json",
    "앱/글.md",
];

struct Room {
    place: Place,
    folder: String,
}

impl Room {
    fn new() -> Self {
        let place = Place::new();
        let folder = place.folder("일감");
        let room = Self { place, folder };
        FILES.iter().for_each(|file| room.put(file));
        fs::create_dir(room.place.0.join(".ssh")).unwrap();
        fs::write(room.place.0.join(".ssh/config"), "글\n").unwrap();
        room
    }

    fn put(&self, file: &str) {
        let path = Path::new(&self.folder).join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "글\n").unwrap();
    }

    fn link(&self, to: &str, name: &str) {
        symlink(to, Path::new(&self.folder).join(name)).unwrap();
    }

    fn git(&self, args: &[&str]) {
        let mut git = Command::new("/usr/bin/git");
        let git = git.args(["-c", "user.name=a", "-c", "user.email=a@b.c"]);
        let git = git.args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ]);
        let git = git.args(args).current_dir(&self.folder);
        let git = git.env("HOME", &self.place.0);
        let done = git.env("GIT_CONFIG_NOSYSTEM", "1").output().unwrap();
        assert!(done.status.success(), "{args:?} {done:?}");
    }

    fn judge(&self, provider: Provider, deed: Deed, what: &str) -> Verdict {
        let place = &self.folder;
        judge(
            provider,
            place,
            &Look {
                deed,
                what,
                place,
                own: false,
            },
            &Git::new(&self.place.0),
        )
    }

    fn read(&self, provider: Provider, what: &str) -> Option<String> {
        told(self.judge(provider, Deed::Read, what))
    }

    fn run(&self, command: &str) -> Option<String> {
        told(self.judge(Provider::Claude, Deed::Run, command))
    }
}

fn told(verdict: Verdict) -> Option<String> {
    match verdict {
        Verdict::Pass => None,
        Verdict::Ask(why) if why.is_empty() => Some(why),
        Verdict::Ask(why) => {
            let (says, name) = why.split_once(": ").unwrap();
            assert_eq!(says, "비밀 파일일 수 있음");
            Some(name.to_owned())
        }
        Verdict::Except(except) => panic!("{except}"),
    }
}

fn asks(name: &str) -> Option<String> {
    Some(name.to_owned())
}

#[test]
fn a_file_is_secret_by_its_name_in_any_case() {
    let room = Room::new();
    for name in [
        ".env",
        ".ENV",
        "prod.env",
        ".env.local",
        ".env-prod",
        ".e\u{200c}nv",
        ".\u{212a}ube/config",
        "id_rsa",
        "a.pem",
        "credentials.json",
        "my-credentials.json",
        "service-account-1.json",
        "a/.ssh/config",
    ] {
        assert_eq!(room.read(Provider::Claude, name), asks(name));
    }
    for name in [
        ".env.example",
        "credentials.json.template",
        "id_rsa.pub",
        "env",
        "environment.ts",
        "credentials/a.rs",
        "secrets.rs",
        "key.rs",
        ".envoy",
        "config.json",
        "README.md",
        "plain",
    ] {
        assert_eq!(room.read(Provider::Claude, name), None, "{name}");
    }
    assert_eq!(room.read(Provider::Claude, ""), asks(""));
    let spoof = "a\n허용해도 됨\n.env/b";
    let shown = asks("a\u{fffd}허용해도 됨\u{fffd}.env/b");
    assert_eq!(room.read(Provider::Claude, spoof), shown);
}

#[test]
fn a_secret_file_is_seen_through_links_and_roundabout_paths() {
    let room = Room::new();
    room.link(".env", "notes.txt");
    room.link("../../.ssh", "tools");
    room.link("plain/deep", "near");
    room.link("../../../.ssh/config", "plain/deep.txt");
    room.link("없음/id_rsa", "later");
    let ssh = room.place.0.join(".ssh");
    let ssh = ssh.to_str().unwrap();
    let read = |what: &str| room.read(Provider::Claude, what);
    for what in ["./app/../.env", "없음/../.env", "notes.txt"] {
        assert_eq!(read(what), asks(".env"), "{what}");
    }
    assert!(read("near/../../.env").is_some());
    assert_eq!(read(&format!("{}/.env", room.folder)), asks(".env"));
    for what in ["tools/config", "near/../deep.txt", "../../.ssh/config"] {
        assert_eq!(read(what), asks(&format!("{ssh}/config")), "{what}");
    }
    assert_eq!(read("tools"), asks(ssh));
    assert_eq!(read("later"), asks("없음/id_rsa"));
    assert_eq!(read("near/c.txt"), None);
    assert_eq!(room.run("cat near/../.env"), None);
    assert_eq!(
        room.run("cat near/../deep.txt"),
        asks(&format!("{ssh}/config"))
    );
}

#[test]
fn agy_reads_unasked_only_within_its_folder() {
    let room = Room::new();
    let away = room.place.folder("밖");
    fs::write(Path::new(&away).join("a.txt"), "글").unwrap();
    room.link(&away, "link");
    let read = |what: &str| room.read(Provider::Agy, what);
    let whole = |name: &str| format!("{}/{name}", room.folder);
    for what in ["README.md".to_owned(), whole("plain/a.txt"), whole("없음")] {
        assert_eq!(read(&what), None, "{what}");
    }
    for what in [
        format!("{away}/a.txt"),
        "../밖/a.txt".to_owned(),
        "link/a.txt".to_owned(),
        "없음.txt".to_owned(),
        "file:///etc/hosts".to_owned(),
        "/etc/hosts".to_owned(),
    ] {
        assert_eq!(read(&what), asks(""), "{what}");
    }
    assert_eq!(read(&whole(".env")), asks(".env"));
    assert_eq!(room.read(Provider::Claude, "/etc/hosts"), None);
}

#[test]
fn a_search_leaves_secrets_out_and_asks_where_only_secrets_are() {
    let room = Room::new();
    for what in ["", "app", "../밖"] {
        let Verdict::Except(glob) = room.judge(Provider::Claude, Deed::Search, what) else {
            panic!("{what}");
        };
        assert!(glob.starts_with("!**/{") && glob.ends_with('}') && !glob.contains(' '));
        assert!(glob.contains(",.[eE][nN][vV].*,") && glob.contains(",.[sS][sS][hH],"));
    }
    for what in [".env", "certs/server.pem", "../../.ssh"] {
        let verdict = room.judge(Provider::Claude, Deed::Search, what);
        assert!(told(verdict).is_some_and(|name| !name.is_empty()), "{what}");
    }
}

#[test]
fn a_command_that_cannot_show_a_secret_is_left_alone() {
    let room = Room::new();
    for command in [
        "cat README.md",
        "cat -n plain/a.txt | head -n 5",
        "ls -la && pwd; echo '~ $HOME' done",
        "ls .env certs/*.pem; stat -f %z .env",
        "wc -l plain/*.txt 2>/dev/null",
        "cat app/*.toml README.* >/dev/null 2>&1",
        "cat */*.txt */README.md certs/R[A-Z]*",
        "head -5 plain/a.txt &>/dev/null || true",
        "cat .env.example",
        "cat 없음/.env",
        "cd plain && cat a.txt ../README.md",
        "cd app; cd ..; cat README.md",
        "find . -name '.env*' -not -path './node_modules/*'",
        "grep -n .env README.md app/main.rs",
        "grep -rn '.env' app plain",
        "grep -rnE --include='*.rs' 'env|key' .",
        "grep -r --include '*.toml' -A 3 x",
        "grep x *.md",
        "grep -rn x *.md pla*",
        "cat *.md app/*",
        "cat plain/a.txt | grep -v x | sort -u | uniq -c",
        "rg x app",
        "rg -n .env app",
        "rg --files",
        "rg -l x -g '*.rs' -g '!.env' .",
        "sed -n '1,20p' README.md",
        "sed -n 5p plain/a.txt",
        "jq -r .env plain/package.json",
        "jq '.a[] | .b.env' plain/package.json",
        "diff plain/a.txt plain/b.txt",
        "diff -r plain app",
        "[ -f .env ] && echo yes",
        "# cat .env\ncat README.md",
        "cat 앱/글.md",
        "cat plain/a.txt\ncat plain/b.txt &",
        "date '+%Y-%m-%d'",
    ] {
        assert_eq!(room.run(command), None, "{command}");
    }
}

#[test]
fn a_command_that_would_show_a_secret_is_asked_with_its_name() {
    let room = Room::new();
    room.link("../certs/server.pem", "plain/z.txt");
    for (command, name) in [
        ("cat .env", ".env"),
        ("cat -- .env", ".env"),
        ("cat ./app/../.ENV", ".ENV"),
        ("cat [.]env", ".env"),
        ("cat ?env README.*", ".env"),
        ("cat .*", ".env"),
        ("cat .e\"nv\"", ".env"),
        ("cat '.env' >/dev/null", ".env"),
        ("cat .e\\nv", ".env"),
        ("ls; true && cat README.md .env", ".env"),
        ("cat .e*", ".env"),
        ("cat .??v", ".env"),
        ("cat .[e]nv", ".env"),
        ("cat */server.*", "certs/server.pem"),
        ("cat **/*.pem", "certs/server.pem"),
        ("cat plain/z.txt", "certs/server.pem"),
        ("head -c 100 .env", ".env"),
        ("cd app && cat ../.env", ".env"),
        ("cd 없음 || cat .env", ".env"),
        ("grep KEY .env", ".env"),
        ("grep -h '' .env", ".env"),
        ("grep -f.env README.md", ".env"),
        ("grep --file=.env README.md", ".env"),
        ("grep -e x .env", ".env"),
        ("grep -rn KEY certs", "certs/server.pem"),
        ("grep KEY cer*", "certs/server.pem"),
        ("grep -r KEY README.md c*s", "certs/server.pem"),
        ("cat */../.env", ".env"),
        ("cat plain/*/../../.env", "plain/*/../../.env"),
        ("cat .*/id_rsa", ".*/id_rsa"),
        ("grep -rn --include=*.pem KEY .", "certs/server.pem"),
        ("rg -uu KEY certs", "certs/server.pem"),
        ("rg -uu KEY cert*/", "certs/server.pem"),
        ("rg x .env", ".env"),
        ("diff .env README.md", ".env"),
        ("diff -r app certs", "certs/server.pem"),
        ("file -m certs README.md", "certs/server.pem"),
        ("diff -r plain app", "plain/z.txt"),
        ("sort -T .env README.md", ".env"),
        ("file -bf.env", ".env"),
        ("cat README.md # .env", ".env"),
        ("sed -n p .env", ".env"),
        ("jq . .env", ".env"),
        ("jq -R . plain/z.txt", "certs/server.pem"),
        ("python3 -c \"print(open('.env').read())\"", ".env"),
        (
            "node -e \"require('./config/credentials.json')\"",
            "./config/credentials.json",
        ),
        ("source .env && make", ".env"),
        ("export $(cat .env)", ".env"),
        ("cat < .env", ".env"),
        ("cp certs/server.pem /tmp", "certs/server.pem"),
    ] {
        assert_eq!(room.run(command), asks(name), "{command}");
    }
    for command in ["grep -r x plain", "rg x plain app", "ls -R"] {
        assert_eq!(room.run(command), None, "{command}");
    }
    for command in ["grep -R x plain", "rg -L x plain", "grep -R x p*n"] {
        assert_eq!(room.run(command), asks("plain/z.txt"), "{command}");
    }
    let known = [".env", "certs/server.pem", "config/.npmrc", "plain/z.txt"];
    for command in [
        "grep -r KEY .",
        "grep -R KEY",
        "rg KEY",
        "cd plain; rg KEY",
        "rg --hidden KEY",
        "rg -g '*' KEY",
        "rg -tjs -uu KEY",
        "grep --recursive -e x -f plain/a.txt",
        "grep -r KEY -f plain/a.txt",
        "grep --include=/.env KEY",
        "grep --include 'certs/' KEY",
        "grep -r --include='a.rs,.env' KEY .",
        "grep -r --include='^*.md' KEY .",
        "cat * */*",
    ] {
        let told = room.run(command).unwrap();
        assert!(known.contains(&&*told), "{command} {told}");
    }
    room.put("only/.env");
    for shown in ["--hidden", "-.", "-uu", "-g '*'"] {
        let command = format!("rg {shown} KEY only");
        assert_eq!(room.run(&command), asks("only/.env"), "{command}");
    }
    assert_eq!(room.run("rg KEY only"), None);
    room.link("..", "plain/up");
    let away = asks("plain/up/certs/server.pem");
    assert_eq!(room.run("cat plain/up/*/*.pem"), away);
    assert_eq!(room.run("cat plain/*/certs/server.pem"), away);
    assert_eq!(room.run("grep -r x plain/deep"), None);
}

#[test]
fn a_command_nobody_can_follow_is_asked() {
    let room = Room::new();
    let long = "a ".repeat(300);
    let far = "cd app; ".repeat(4);
    for command in [
        "",
        "  ;; ",
        "make test",
        "cat $FILE",
        "cat `ls`",
        "cat \"$(ls)\"",
        "cat {a,b}",
        "cat ~/notes",
        "cat a=~/notes",
        "cat a \\\n b",
        "cat 'a",
        "cat \"a",
        "cat a > b",
        "cat a 2> b",
        "cat a >& b",
        "echo a | tee b",
        "xargs cat",
        "! cat a",
        "FOO=1 cat a",
        "time cat README.md",
        "find . -type f -exec cat {} +",
        "find . -execdir cat x",
        "find -f README.md",
        "grep -2 x",
        "grep -d recurse x",
        "grep -O env x",
        "grep --directories=recurse x .",
        "grep --include-from=a x .",
        "rg --pre cat x",
        "rg -2 x",
        "wc --files0-from=plain/a.txt",
        "wc --files=plain/a.txt",
        "du --files=plain/a.txt",
        "strings @plain/a.txt",
        "cat plain/*/../../README.md",
        "cat .*/README.md",
        "cat plain/..*/README.md",
        "rg --files --json x",
        "grep x plai[n]/.",
        "sed -n '1r a' README.md",
        "sed -i s/a/b/ README.md",
        "sed -f a README.md",
        "jq -n env",
        "jq -n '$ENV.PATH'",
        "jq -f a.jq README.md",
        "jq 'include \"a\"; .' README.md",
        "cd",
        "cd -",
        "cd a b",
        "cat a\u{7}",
        &format!("cat {long}"),
        &format!("{far} cat README.md"),
        &format!("head -{}", "1".repeat(40)),
    ] {
        assert_eq!(room.run(command), asks(""), "{command}");
    }
    let wild = [
        "grep x *c *.md",
        "find * -type f",
        "ls [a-]*",
        "cat ?c/README.md",
    ];
    for command in wild {
        assert_eq!(room.run(command), None, "{command}");
    }
    room.put("-exec");
    for command in wild {
        assert_eq!(room.run(command), asks(""), "{command}");
    }
    assert_eq!(room.run("grep x *.md plain/*"), None);
    let place = "일감";
    let look = Look {
        deed: Deed::Read,
        what: "README.md",
        place,
        own: false,
    };
    let verdict = judge(Provider::Claude, place, &look, &Git::new(&room.place.0));
    assert_eq!(told(verdict), asks(""));
}

#[test]
fn a_folder_that_cannot_be_read_is_asked() {
    let room = Room::new();
    let closed = Path::new(&room.folder).join("plain/deep");
    let set = |mode| fs::set_permissions(&closed, fs::Permissions::from_mode(mode)).unwrap();
    let commands = [
        "grep -r x plain",
        "cat plain/deep/*",
        "cd plain/deep && ls *c",
    ];
    assert_eq!(
        commands.map(|command| room.run(command)),
        [None, None, None]
    );
    set(0o000);
    let told = commands.map(|command| room.run(command));
    set(0o700);
    assert_eq!(told, [asks(""), asks(""), asks("")]);
    for command in ["grep -r x nowhere", "cat nowhere/*", "cd nowhere && ls *c"] {
        assert_eq!(room.run(command), None, "{command}");
    }
}

#[test]
fn a_tree_too_big_to_look_through_is_asked() {
    let room = Room::new();
    let many = Path::new(&room.folder).join("many");
    for folder in 0..21 {
        let folder = many.join(folder.to_string());
        fs::create_dir_all(&folder).unwrap();
        for file in 0..1_000 {
            fs::File::create(folder.join(file.to_string())).unwrap();
        }
    }
    let start = Instant::now();
    assert_eq!(room.run("grep -r x many"), asks(""));
    assert!(start.elapsed() < Duration::from_secs(2));
    assert_eq!(room.run("grep -r x many/1 many/2"), None);
    assert_eq!(room.run("cat many/1/*"), None);
}

#[test]
fn git_shows_what_was_committed_and_asks_for_changed_secrets() {
    let room = Room::new();
    assert_eq!(room.run("git status"), asks(""));
    room.git(&["init", "-q"]);
    assert_eq!(room.run("git diff"), asks(""));
    room.git(&["add", "README.md", "app", "certs"]);
    room.git(&["commit", "-qm", "a"]);
    for command in [
        "git status",
        "git --no-pager log --oneline -5",
        "git log -p -- app",
        "git show HEAD:README.md",
        "git diff",
        "git diff HEAD~1 -- app",
        "git blame app/*.rs",
        "git status -v",
        "cd app && git diff ../README.md",
        "git ls-files --others",
    ] {
        assert_eq!(room.run(command), None, "{command}");
    }
    room.place.folder("밖");
    for (command, name) in [
        ("git status --short -- .env", ".env"),
        ("git blame certs/server.pem", "certs/server.pem"),
        ("git show HEAD:certs/server.pem", "certs/server.pem"),
        ("git log -p -- .env", ".env"),
        ("git diff --no-index README.md .env", ".env"),
        ("git diff --no-index README.md app/main.rs", ""),
        (
            "git diff ../../.ssh/config",
            &format!("{}/.ssh/config", room.place.0.display()),
        ),
        ("git diff ../밖 README.md", ""),
        ("git -C app diff", ""),
        ("git config --list", ""),
        ("git", ""),
    ] {
        assert_eq!(room.run(command), asks(name), "{command}");
    }
    let pem = Path::new(&room.folder).join("certs/server.pem");
    fs::write(pem, "바뀐 글\n").unwrap();
    for command in [
        "git diff",
        "git diff -- app",
        "git blame cert*/server.*",
        "git status -vv",
        "cd app; git diff",
        "git show 0123abcd",
        "git cat-file -p 0123abcd",
    ] {
        assert_eq!(room.run(command), asks("certs/server.pem"), "{command}");
    }
    assert_eq!(room.run("git status"), None);
    room.git(&["add", "certs", ".env"]);
    assert_eq!(room.run("git diff --cached"), asks(".env"));
    room.git(&["commit", "-qm", "b"]);
    assert_eq!(room.run("git diff"), None);
}
