use super::agent::{folders, guides};
use super::git::WORKTREES;
use super::secret::{names, within};
use super::store::read;
use crate::state::ROOT;
use kestrel_agent::Fence;
use kestrel_base::id::Id;
use kestrel_sys::fs::Dir;
use std::fs::{DirBuilder, canonicalize, remove_dir_all};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

const GUIDE: &str = ".codex/AGENTS.md";
const GLOB: [char; 7] = ['\\', '*', '?', '[', ']', '{', '}'];
const CACHE: &str = "xcrun_db";
const PACKAGE: &str = "codex-package.json";
const MODULES: &str = "node_modules";
const TOOLS: [&str; 27] = [
    ".asdf",
    ".bun",
    ".cargo",
    ".config/git/attributes",
    ".config/git/config",
    ".config/git/ignore",
    ".deno",
    ".fnm",
    ".gitconfig",
    ".goenv",
    ".jenv",
    ".local/bin",
    ".local/pipx",
    ".local/share/fnm",
    ".local/share/mise",
    ".local/share/pnpm",
    ".local/share/uv",
    ".nvm",
    ".pyenv",
    ".rbenv",
    ".rustup",
    ".rvm",
    ".sdkman",
    ".swiftly",
    ".swiftpm",
    ".volta",
    "go",
];
const COMMON: [&str; 10] = [
    ".env",
    ".env.development",
    ".env.development.local",
    ".env.local",
    ".env.production",
    ".env.production.local",
    ".env.staging",
    ".env.test",
    ".env.test.local",
    "credentials.json",
];
const DATA: [&str; 2] = ["/opt/homebrew/var", "/usr/local/var"];

pub(super) struct Scratch(PathBuf);

impl Scratch {
    pub(super) fn new(id: Id, run: u64) -> Option<Self> {
        let own = canonicalize(std::env::temp_dir()).ok()?;
        let own = own.join(format!("kestrel-{id}-{run}"));
        let _ = remove_dir_all(&own);
        DirBuilder::new().mode(0o700).create(&own).ok()?;
        Some(Self(own))
    }

    pub(super) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = remove_dir_all(&self.0);
    }
}

fn plain(path: &Path) -> Option<String> {
    let path = path.to_str()?;
    (!path.contains(GLOB)).then(|| path.to_owned())
}

fn exact(path: &Path) -> Option<String> {
    let mut exact = String::new();
    for c in path.to_str()?.chars() {
        if GLOB.contains(&c) {
            exact.push('\\');
        }
        exact.push(c);
    }
    Some(exact)
}

fn shared(folder: &Path) -> Option<PathBuf> {
    let link = read(&Dir::open(folder).ok()?, ".git")?;
    let own = canonicalize(folder.join(link.strip_prefix("gitdir:")?.trim())).ok()?;
    let dir = Dir::open(&own).ok()?;
    let back = canonicalize(read(&dir, "gitdir")?.trim_end()).ok()?;
    let common = canonicalize(own.join(read(&dir, "commondir")?.trim_end())).ok()?;
    let ours = canonicalize(folder.join(".git")).ok()? == back;
    (ours && own.starts_with(common.join(WORKTREES))).then_some(common)
}

fn package(program: &Path) -> Option<PathBuf> {
    let real = canonicalize(program).ok()?;
    let above = || real.ancestors();
    let modules = above().filter(|folder| folder.ends_with(MODULES)).last();
    let mut near = above().skip(1).take(2);
    let whole = modules.or_else(|| near.find(|folder| folder.join(PACKAGE).is_file()));
    Some(whole.unwrap_or(&real).to_owned())
}

fn readable(home: &Path, folder: &Path, program: &Path, scratch: &Path) -> Vec<String> {
    let programs = folders(home).into_iter();
    let tools = TOOLS.map(|tool| home.join(tool)).into_iter();
    let cache = scratch.parent().map(|temporary| temporary.join(CACHE));
    let places = programs.chain(package(program)).chain(tools);
    let places = places.chain(cache).chain(shared(folder));
    let mut readable = Vec::new();
    for place in places {
        let real = canonicalize(&place).ok();
        let Some(real) = real.filter(|real| !home.starts_with(real)) else {
            continue;
        };
        for place in [&*place, &*real].into_iter().filter_map(plain) {
            if !readable.contains(&place) {
                readable.push(place);
            }
        }
    }
    readable
}

fn besides(kept: &str) -> impl Iterator<Item = String> {
    let others = kept.char_indices().flat_map(|(at, next)| {
        let start = kept.get(..at).unwrap_or_default();
        [start.to_owned(), format!("{start}[!{next}]*")]
    });
    let others = others.filter(|other| !other.is_empty());
    others.chain([format!("{kept}?*")])
}

fn closed(home: &Path, folder: &Path) -> Option<Vec<String>> {
    let own = exact(&home.join(ROOT))?;
    let data = DATA.map(str::to_owned).into_iter();
    let mut closed: Vec<_> = data.collect();
    for other in besides(WORKTREES) {
        closed.extend([format!("{own}/{other}"), format!("{own}/{other}/**")]);
    }
    closed.extend(exact(&home.join(".cargo/credentials")));
    let (wide, narrow): (Vec<_>, Vec<_>) = names().partition(|name| name.contains('*'));
    let found = within(folder);
    let found = found.and_then(|found| found.iter().map(|path| exact(path)).collect());
    let everywhere = |name: &&str| format!("/**/{name}");
    closed.extend(narrow.iter().chain(&COMMON).map(everywhere));
    closed.extend(found.unwrap_or_else(|| wide.iter().map(everywhere).collect::<Vec<_>>()));
    Some(closed)
}

pub(super) fn fence(home: &Path, folder: &Path, program: &Path, scratch: &Path) -> Option<Fence> {
    let home = canonicalize(home).ok()?;
    Some(Fence {
        scratch: plain(scratch)?,
        readable: readable(&home, folder, program, scratch),
        closed: closed(&home, folder)?,
        guides: guides(&home, folder, GUIDE).join("\n"),
    })
}
