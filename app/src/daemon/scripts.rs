use super::agent::{folders, is_program};
use super::store::{load, save};
use kestrel_base::{hex, id::Id, sha256::Sha256};
use kestrel_json::{Object, Value, parse};
use kestrel_proto::{
    MAX_SERVERS, Part, Refusal, Restart, Script, Watch, clean_name, is_health, is_variable,
    is_words,
};
use kestrel_sys::fs::Dir;
use std::fs::{File, symlink_metadata};
use std::io::Read;
use std::net::TcpListener;
use std::path::{Path, PathBuf};

const CONFIG: &str = "kestrel.json";
const FILE: &str = "scripts.json";
const TRUSTED: &str = "trusted";
const SETUP: &str = "준비";
const ARCHIVE: &str = "정리";
const SYSTEM: [&str; 2] = ["/usr/bin", "/bin"];
const MAX_CONFIG: u64 = 64 << 10;
const MAX_NAME: usize = 40;
const MAX_TRUSTED: usize = 1_000;
const PIECE: usize = 64 << 10;

pub(super) type Found = Option<(Vec<Script>, String)>;

struct Entry {
    part: Part,
    name: String,
    command: Vec<String>,
    watch: Watch,
}

fn only(object: &Object, keys: &[&str]) -> Option<()> {
    object
        .iter()
        .all(|(key, _)| keys.contains(&key))
        .then_some(())
}

fn words(value: &Value) -> Option<Vec<String>> {
    let words = value.as_array()?.iter();
    let words: Option<Vec<_>> = words.map(|one| one.as_str().map(str::to_owned)).collect();
    words.filter(|words| is_words(words))
}

fn server(value: &Value) -> Option<Entry> {
    only(
        value.as_object()?,
        &["name", "command", "port", "health", "restart"],
    )?;
    let given = |key: &str| match value.get(key) {
        None => Some(None),
        Some(value) => value.as_str().map(Some),
    };
    let name = clean_name(value.get("name")?.as_str()?)?;
    let variable = given("port")?;
    let health = given("health")?;
    let restart = given("restart")?.map_or(Some(Restart::Never), Restart::named)?;
    let sound = name.chars().count() <= MAX_NAME
        && ![SETUP, ARCHIVE].contains(&name)
        && variable.is_none_or(is_variable)
        && health.is_none_or(|path| is_health(path) && variable.is_some());
    sound.then_some(())?;
    Some(Entry {
        part: Part::Server,
        name: name.to_owned(),
        command: words(value.get("command")?)?,
        watch: Watch {
            variable: variable.map(str::to_owned),
            port: None,
            health: health.map(str::to_owned),
            restart,
        },
    })
}

fn entries(value: &Value) -> Option<Vec<Entry>> {
    only(value.as_object()?, &["setup", "archive", "servers"])?;
    let mut all = Vec::new();
    for (key, part, name) in [
        ("setup", Part::Setup, SETUP),
        ("archive", Part::Archive, ARCHIVE),
    ] {
        if let Some(command) = value.get(key) {
            all.push(Entry {
                part,
                name: name.to_owned(),
                command: words(command)?,
                watch: Watch::nothing(),
            });
        }
    }
    let servers = value.get("servers").map(Value::as_array);
    let servers = servers.map_or(Some(Default::default()), |all| all)?;
    for one in servers.iter() {
        let one = server(one)?;
        let is_new = all.iter().all(|old| old.name != one.name);
        all.push(is_new.then_some(one)?);
    }
    (servers.len() <= MAX_SERVERS).then_some(all)
}

fn locate(home: &Path, folder: &Path, name: &str) -> Result<PathBuf, Refusal> {
    let path = if name.contains('/') {
        let path: PathBuf = folder.join(name).components().collect();
        let real = path.canonicalize().map_err(|_| Refusal::Uninstalled)?;
        if !name.starts_with('/') && !real.starts_with(folder) {
            return Err(Refusal::Invalid);
        }
        path
    } else {
        let folders = folders(home).into_iter();
        let folders = folders.chain(SYSTEM.map(PathBuf::from));
        let mut all = folders.map(|folder| folder.join(name));
        all.find(|path| is_program(path))
            .ok_or(Refusal::Uninstalled)?
    };
    is_program(&path)
        .then_some(path)
        .ok_or(Refusal::Uninstalled)
}

fn print(path: &Path) -> Option<[u8; 32]> {
    let file = File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    let mut file = file.take(size);
    let (mut hash, mut piece) = (Sha256::new(), vec![0; PIECE]);
    loop {
        match file.read(&mut piece).ok()? {
            0 => return Some(hash.finish()),
            read => hash.update(piece.get(..read)?),
        }
    }
}

fn config(folder: &Path) -> Result<Option<Vec<u8>>, Refusal> {
    let dir = Dir::open(folder).map_err(|_| Refusal::Unusable)?;
    if symlink_metadata(folder.join(CONFIG)).is_err() {
        return Ok(None);
    }
    let file = dir.open_file(Path::new(CONFIG));
    let mut bytes = Vec::new();
    let read = file.map(|file| file.take(MAX_CONFIG + 1).read_to_end(&mut bytes));
    let whole = read.is_ok_and(|read| read.is_ok_and(|read| read as u64 <= MAX_CONFIG));
    whole.then_some(Some(bytes)).ok_or(Refusal::Invalid)
}

pub(super) fn read(home: &Path, folder: &Path) -> Result<Found, Refusal> {
    let folder = folder.canonicalize().map_err(|_| Refusal::Unusable)?;
    let Some(bytes) = config(&folder)? else {
        return Ok(None);
    };
    let value = parse(&bytes).map_err(|_| Refusal::Invalid)?;
    let entries = entries(&value).ok_or(Refusal::Invalid)?;
    let mut hash = Sha256::new();
    hash.update(&bytes);
    let mut all = Vec::new();
    for Entry {
        part,
        name,
        command,
        watch,
    } in entries
    {
        let (first, rest) = command.split_first().ok_or(Refusal::Invalid)?;
        let program = locate(home, &folder, first)?;
        let path = program.to_str().ok_or(Refusal::Invalid)?.to_owned();
        hash.update(format!("\0{path}\0").as_bytes());
        hash.update(&print(&program).ok_or(Refusal::Uninstalled)?);
        for word in rest {
            let file = folder.join(word).canonicalize().ok();
            let file = file.filter(|file| file.starts_with(&folder) && file.is_file());
            let print = file.and_then(|file| print(&file));
            hash.update(&[u8::from(print.is_some())]);
            hash.update(&print.unwrap_or_default());
        }
        all.push(Script {
            part,
            name,
            program: path,
            command,
            watch,
        });
    }
    Ok(Some((all, hex::encode(&hash.finish()))))
}

pub(super) fn free_port(taken: &[u16]) -> Option<u16> {
    let mut tries = (0..8).filter_map(|_| {
        let listener = TcpListener::bind(("127.0.0.1", 0)).ok()?;
        Some(listener.local_addr().ok()?.port())
    });
    tries.find(|port| !taken.contains(port))
}

pub(super) struct Trusts {
    dir: Dir,
    all: Option<Vec<(Id, String)>>,
}

fn known(saved: &Value) -> Option<Vec<(Id, String)>> {
    let all = saved.get(TRUSTED)?.as_array()?;
    let all = all.iter().map(|one| {
        let project = Id::parse(one.get("project")?.as_str()?).ok()?;
        Some((project, one.get("digest")?.as_str()?.to_owned()))
    });
    all.collect()
}

impl Trusts {
    pub(super) fn open(dir: Dir) -> Self {
        let all = load(&dir, FILE).and_then(|saved| match saved {
            None => Some(Vec::new()),
            Some(saved) => known(&saved),
        });
        Self { dir, all }
    }

    pub(super) fn has(&self, project: Id, digest: &str) -> bool {
        let mut all = self.all.iter().flatten();
        all.any(|(one, known)| *one == project && known == digest)
    }

    pub(super) fn add(&mut self, project: Id, digest: &str) -> Result<(), Refusal> {
        let mut next = self.all.clone().ok_or(Refusal::Unsaved)?;
        next.retain(|(one, known)| *one != project || known != digest);
        let extra = (next.len() + 1).saturating_sub(MAX_TRUSTED);
        next.drain(..extra);
        next.push((project, digest.to_owned()));
        let saved = next.iter().map(|(project, digest)| {
            let mut one = Object::new();
            one.insert("project".into(), Value::String(project.to_string()));
            one.insert("digest".into(), Value::String(digest.clone()));
            Value::Object(one)
        });
        let saved = Value::Array(saved.collect());
        save(&self.dir, FILE, [(TRUSTED, saved)]).ok_or(Refusal::Unsaved)?;
        self.all = Some(next);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_entries(text: &str) -> Option<Vec<(Part, String)>> {
        let entries = entries(&parse(text.as_bytes()).unwrap())?;
        Some(
            entries
                .into_iter()
                .map(|one| (one.part, one.name))
                .collect(),
        )
    }

    #[test]
    fn which_file_was_read_is_part_of_what_is_trusted() {
        let folder = std::env::temp_dir().join(format!("kestrel-scripts-{}", Id::new().unwrap()));
        std::fs::create_dir(&folder).unwrap();
        let write = |name: &str, text: &str| std::fs::write(folder.join(name), text).unwrap();
        write(CONFIG, r#"{"setup":["true","a","b"]}"#);
        let digest = || read(&folder, &folder).unwrap().unwrap().1;
        let none = digest();
        write("a", "글");
        let first = digest();
        std::fs::rename(folder.join("a"), folder.join("b")).unwrap();
        let second = digest();
        assert!(none != first && none != second && first != second);
        std::fs::rename(folder.join("b"), folder.join("a")).unwrap();
        assert_eq!(digest(), first);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn only_words_and_known_members_are_taken() {
        let whole = r#"{"setup":["./a b","--c d"],"archive":["x"],"servers":[{"name":"웹","command":["npm","run"],"port":"PORT","health":"/","restart":"always"},{"name":"b","command":["x"]}]}"#;
        let found = read_entries(whole).unwrap();
        let names: Vec<_> = found.iter().map(|(_, name)| &**name).collect();
        assert_eq!(names, [SETUP, ARCHIVE, "웹", "b"]);
        assert_eq!(read_entries("{}"), Some(Vec::new()));
        for (from, to) in [
            (r#"["./a b","--c d"]"#, r#""./a b""#),
            (r#"["x"]"#, "[]"),
            (r#"["x"]"#, r#"["x",1]"#),
            (r#"["x"]"#, r#"["x\u0000"]"#),
            (r#""archive""#, r#""cleanup""#),
            (r#""port":"PORT""#, r#""port":"PATH""#),
            (r#""port":"PORT""#, r#""port":"DYLD_INSERT_LIBRARIES""#),
            (r#""port":"PORT","#, ""),
            (r#""health":"/""#, r#""health":"http://a/""#),
            (r#""restart":"always""#, r#""restart":"sometimes""#),
            (r#""name":"b""#, r#""name":"웹""#),
            (r#""name":"b""#, r#""name":"준비""#),
            (r#""name":"b""#, r#""name":"""#),
            (r#""name":"b""#, r#""name":"b","cwd":"/""#),
        ] {
            let spoiled = whole.replacen(from, to, 1);
            assert_ne!(spoiled, whole, "{from}");
            assert_eq!(read_entries(&spoiled), None, "{to}");
        }
        let one = r#"{"name":"N","command":["x"]}"#;
        let many = |count: usize| {
            let all: Vec<_> = (0..count)
                .map(|n| one.replace('N', &n.to_string()))
                .collect();
            format!(r#"{{"servers":[{}]}}"#, all.join(","))
        };
        assert!(read_entries(&many(MAX_SERVERS)).is_some());
        assert_eq!(read_entries(&many(MAX_SERVERS + 1)), None);
    }
}
