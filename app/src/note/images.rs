use super::Store;
use kestrel_sys::apple::picture::{Failure, Picture, thumbnail};
use kestrel_vault::{Error, Vault};
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    rc::Rc,
    sync::mpsc::{Receiver, Sender, TryRecvError, channel},
    thread,
};

const WIDTHS: [u32; 3] = [180, 360, 720];
const MAX_BYTES: usize = 64 << 20;
const MAX_SIZES: usize = 20_000;
const MAX_PENDING: usize = 32;
const EXTENSIONS: [&str; 9] = [
    "bmp", "gif", "heic", "jpeg", "jpg", "png", "svg", "tiff", "webp",
];
const READ: &str = "읽을 수 없습니다";
const LARGE: &str = "20 MB를 넘습니다";
const MISSING: &str = "없는 그림입니다";

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Key {
    from: String,
    target: String,
    wiki: bool,
}

#[derive(Debug, Clone, PartialEq)]
struct Wanted {
    key: Key,
    width: u32,
    round: u64,
}

type Loaded = Result<Picture, &'static str>;
type Size = Result<(u32, u32), &'static str>;

struct Cache {
    worker: Option<(Sender<Wanted>, Receiver<Loaded>)>,
    pending: VecDeque<Wanted>,
    round: u64,
    sizes: HashMap<Key, (u64, Size)>,
    recent: VecDeque<(Wanted, Rc<Picture>)>,
}

#[derive(Clone)]
pub(crate) struct Images(Rc<RefCell<Cache>>);

#[derive(Clone)]
pub(crate) struct Image {
    key: Key,
    images: Images,
}

impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.key.fmt(f)
    }
}

impl PartialEq for Image {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key && Rc::ptr_eq(&self.images.0, &other.images.0)
    }
}

pub(crate) fn is_picture(name: &str) -> bool {
    let extension = name.rsplit_once('.').map(|(_, extension)| extension);
    extension.is_some_and(|one| EXTENSIONS.contains(&one.to_ascii_lowercase().as_str()))
}

fn decode(bytes: &[u8], width: u32) -> Loaded {
    thumbnail(bytes, f64::from(width)).map_err(|error| match error {
        Failure::Format => "PNG나 JPEG가 아닙니다",
        Failure::Dimensions => "가로나 세로가 10,000px을 넘습니다",
        Failure::Bytes => LARGE,
        Failure::Read => READ,
    })
}

fn demo(wanted: &Wanted) -> Loaded {
    match wanted.key.target.as_str() {
        "steps.png" => decode(include_bytes!("demo/steps.png"), wanted.width),
        _ => Err(MISSING),
    }
}

fn work(vault: &Vault, asked: Receiver<Wanted>, tell: &Sender<Loaded>) {
    let mut listed = (0, Vec::new());
    for Wanted { key, width, round } in asked {
        if listed.0 != round {
            listed = (round, vault.pictures().unwrap_or_default());
        }
        let bytes = vault.picture(&listed.1, &key.from, &key.target, key.wiki);
        let loaded = match bytes {
            Ok(bytes) => decode(&bytes, width),
            Err(Error::Missing) => Err(MISSING),
            Err(Error::Limit(_)) => Err(LARGE),
            Err(_) => Err(READ),
        };
        if tell.send(loaded).is_err() {
            break;
        }
    }
}

impl Images {
    pub(super) fn new(store: &Store) -> kestrel_vault::Result<Self> {
        let start = |vault: &Vault| {
            let vault = vault.try_clone()?;
            let (ask, asked) = channel();
            let (tell, told) = channel();
            let worker = thread::Builder::new().name("pictures".into());
            let worker = worker.spawn(move || work(&vault, asked, &tell));
            worker.map_err(|_| Error::Limit("picture worker"))?;
            Ok((ask, told))
        };
        let worker = match store {
            Store::Folder(vault) => Some(start(vault)?),
            Store::Demo { .. } => None,
        };
        Ok(Self(Rc::new(RefCell::new(Cache {
            worker,
            pending: VecDeque::new(),
            round: 1,
            sizes: HashMap::new(),
            recent: VecDeque::new(),
        }))))
    }

    pub(super) fn is_busy(&self) -> bool {
        !self.0.borrow().pending.is_empty()
    }

    pub(super) fn refresh(&self) {
        self.0.borrow_mut().round += 1;
    }

    pub(super) fn poll(&self) -> Option<bool> {
        let mut cache = self.0.borrow_mut();
        let mut resized = None;
        while let Some((_, told)) = &cache.worker {
            let loaded = match told.try_recv() {
                Ok(loaded) => loaded,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => Err(READ),
            };
            let Some(wanted) = cache.pending.pop_front() else {
                break;
            };
            resized = Some(cache.insert(wanted, loaded) | resized.unwrap_or_default());
        }
        resized
    }

    pub(crate) fn image(&self, from: &str, target: &str, wiki: bool) -> Image {
        let from = if wiki { "" } else { from };
        Image {
            key: Key {
                from: from.to_owned(),
                target: target.to_owned(),
                wiki,
            },
            images: self.clone(),
        }
    }
}

impl Cache {
    fn ask(&mut self, key: &Key, width: f64) {
        let fits = |known: &&u32| f64::from(**known) >= width;
        let widest = WIDTHS.iter().find(fits).or(WIDTHS.last());
        let wanted = Wanted {
            key: key.clone(),
            width: widest.copied().unwrap_or_default(),
            round: self.round,
        };
        match &self.worker {
            None => {
                let loaded = demo(&wanted);
                self.insert(wanted, loaded);
            }
            Some((ask, _)) => {
                let asks = self.pending.len() < MAX_PENDING && !self.pending.contains(&wanted);
                if asks && ask.send(wanted.clone()).is_ok() {
                    self.pending.push_back(wanted);
                }
            }
        }
    }

    fn insert(&mut self, wanted: Wanted, loaded: Loaded) -> bool {
        if self.sizes.len() >= MAX_SIZES {
            let recent = &self.recent;
            let shown = |key: &Key| recent.iter().any(|(one, _)| one.key == *key);
            self.sizes.retain(|key, _| shown(key));
        }
        let size = loaded.as_ref().map(|one| (one.width, one.height));
        let size = size.map_err(|why| *why);
        let old = self.sizes.insert(wanted.key.clone(), (wanted.round, size));
        self.recent.retain(|(one, _)| one.key != wanted.key);
        if let Ok(picture) = loaded {
            let bytes = self.recent.iter().map(|(_, one)| one.bytes);
            let mut bytes = picture.bytes + bytes.sum::<usize>();
            while bytes > MAX_BYTES
                && let Some((_, old)) = self.recent.pop_front()
            {
                bytes -= old.bytes;
            }
            self.recent.push_back((wanted, Rc::new(picture)));
        }
        old.is_none_or(|(_, old)| old != size)
    }
}

impl Image {
    pub(crate) fn size(&self, width: f64) -> Option<Size> {
        let mut cache = self.images.0.borrow_mut();
        let known = cache.sizes.get(&self.key).copied();
        let old = known.is_some_and(|(round, size)| size.is_err() && round != cache.round);
        if old || known.is_none() && cache.worker.is_none() {
            cache.ask(&self.key, width);
        }
        cache.sizes.get(&self.key).map(|(_, size)| *size)
    }

    pub(crate) fn visible(&self, width: f64) -> Option<kestrel_ui::Picture> {
        let mut cache = self.images.0.borrow_mut();
        let at = cache.recent.iter().position(|(one, _)| one.key == self.key);
        let Some((wanted, picture)) = at.and_then(|at| cache.recent.remove(at)) else {
            cache.ask(&self.key, width);
            return None;
        };
        let widest = WIDTHS.last().is_some_and(|last| wanted.width == *last);
        let fits = widest || f64::from(wanted.width) >= width;
        let shown = kestrel_ui::Picture(picture.clone());
        let is_new = wanted.round == cache.round;
        cache.recent.push_back((wanted, picture));
        if !fits || !is_new {
            cache.ask(&self.key, width);
        }
        Some(shown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    const STEPS: &[u8] = include_bytes!("demo/steps.png");

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let name = format!("kestrel-images-{name}-{}", std::process::id());
            let path = std::env::temp_dir().join(name);
            std::fs::create_dir(&path).unwrap();
            Self(path.canonicalize().unwrap())
        }

        fn images(&self) -> Images {
            Images::new(&Store::Folder(Vault::open(&self.0).unwrap())).unwrap()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }

    fn arrive(images: &Images) -> bool {
        let clock = Instant::now();
        let mut resized = false;
        while images.is_busy() {
            resized |= images.poll().unwrap_or_default();
            assert!(clock.elapsed() < Duration::from_secs(20));
            thread::sleep(Duration::from_millis(1));
        }
        resized
    }

    #[test]
    fn least_recently_visible_goes_first() {
        let images = Images::new(&Store::demo()).unwrap();
        let [a, b, c] = ["a", "b", "c"].map(|name| images.image("", name, true));
        for image in [&a, &b, &c] {
            if image == &c {
                assert!(a.visible(100.0).is_some());
            }
            let wanted = Wanted {
                key: image.key.clone(),
                width: 180,
                round: 1,
            };
            let mut picture = decode(STEPS, 100).unwrap();
            picture.bytes = 32 << 20;
            images.0.borrow_mut().insert(wanted, Ok(picture));
        }
        assert!(a.visible(100.0).is_some() && c.visible(100.0).is_some());
        assert_eq!(b.size(100.0), Some(Ok((360, 92))));
        assert!(b.visible(100.0).is_none());
    }

    #[test]
    fn a_picture_stays_while_a_wider_one_is_read() {
        let folder = Folder::new("wider");
        std::fs::write(folder.0.join("steps.png"), STEPS).unwrap();
        let images = folder.images();
        let image = images.image("n.md", "steps.png", false);
        assert_eq!(image.size(100.0), None);
        assert!(image.visible(100.0).is_none() && arrive(&images));
        assert_eq!(image.size(100.0), Some(Ok((360, 92))));
        for (width, asks) in [(150.0, false), (181.0, true), (300.0, false)] {
            assert!(image.visible(width).is_some());
            assert_eq!(images.is_busy(), asks, "{width}");
            assert!(!arrive(&images));
        }
    }

    #[test]
    fn pictures_that_come_change_or_go_are_seen_on_the_next_round() {
        let folder = Folder::new("rounds");
        let images = folder.images();
        let images = &images;
        let image = images.image("n.md", "steps.png", true);
        let look = |size: Size, resized: bool| {
            if !matches!(image.size(100.0), Some(Err(_))) {
                image.visible(100.0);
            }
            assert_eq!(arrive(images), resized);
            assert_eq!(image.size(100.0), Some(size));
            assert!(!images.is_busy());
        };
        look(Err(MISSING), true);
        std::fs::create_dir(folder.0.join("첨부")).unwrap();
        let path = folder.0.join("첨부/steps.png");
        std::fs::write(&path, STEPS).unwrap();
        look(Err(MISSING), false);
        images.refresh();
        look(Ok((360, 92)), true);
        let other = kestrel_sys::apple::Bitmap::new(300, 200, 1).unwrap();
        std::fs::write(&path, other.png().unwrap()).unwrap();
        look(Ok((360, 92)), false);
        images.refresh();
        look(Ok((300, 200)), true);
        std::fs::remove_file(&path).unwrap();
        images.refresh();
        assert!(image.visible(1.0).is_some());
        look(Err(MISSING), true);
        assert!(image.visible(1.0).is_none());
    }

    #[test]
    fn names_of_pictures() {
        assert!(is_picture("가.PNG") && is_picture("a.b.jpeg"));
        assert!(!is_picture("png") && !is_picture("가.pdf") && !is_picture("가.md"));
    }
}
